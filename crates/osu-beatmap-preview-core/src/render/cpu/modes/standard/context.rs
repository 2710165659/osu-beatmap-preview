//! 渲染上下文、难度、皮肤、连击信息、行时间和可见索引。

use crate::render::cpu::modes::standard::constants as standard_constants;

use crate::domain::errors::{PreviewError, Result};
use crate::domain::models::{Beatmap, BreakPeriod, HitObjects, StandardHitObject};
use crate::domain::mods::ModSettings;
use crate::domain::parser::round_half_even;
use crate::domain::shared::time_selection::{PreviewTimeSelection, TimeAxis};
use crate::render::canvas::Img;
use std::collections::HashMap;
use std::sync::{Arc, OnceLock, Weak};

use super::slider::SliderRenderData;

// ——— 辅助函数 ———

#[inline]
pub fn py_round(v: f64) -> i64 {
    round_half_even(v)
}

#[inline]
pub fn color_id(base: u64, color: [u8; 3]) -> u64 {
    base | (color[0] as u64) << 32 | (color[1] as u64) << 40 | (color[2] as u64) << 48
}

// ——— 数据结构 ———

#[derive(Clone, Copy)]
pub struct FrameLayout {
    pub playfield_left: f64,
    pub playfield_top: f64,
    pub scale: f64,
    pub frame_width: i64,
    pub frame_height: i64,
    /// 物件层缓冲内的内容框。视频物件层的帧就是最终画布，底色只填这块区域，
    /// 物件允许溢出到画布边缘；PNG/GIF 与实时链路的内容框等于整帧。
    pub content: crate::render::geometry::PixelRect,
}

impl FrameLayout {
    /// 布局倍率包含 playfield 的 0.8 适配；HUD 使用适配前的输出倍率。
    pub fn output_scale(&self) -> f64 {
        self.scale / super::constants::PLAYFIELD_VIEWPORT_RATIO
    }
}

#[derive(Clone, Copy)]
pub struct ComboInfo {
    pub color: [u8; 3],
    pub number: u32,
    skin_color_index: Option<usize>,
}

impl ComboInfo {
    /// 谱面自带 `[Colours]` 时保留 `self.color`，否则优先按皮肤连击色取色。
    pub fn color_for_skin(self, skin: Option<&crate::skin::Skin>) -> [u8; 3] {
        if let (Some(index), Some(skin)) = (self.skin_color_index, skin) {
            let colours = &skin.config.colours.combo_colours;
            if !colours.is_empty() {
                let rgba = colours[index % colours.len()];
                return [rgba[0], rgba[1], rgba[2]];
            }
        }
        self.color
    }
}

#[derive(Clone, Copy)]
pub struct RenderSettings {
    pub circle_diameter: i64,
    pub object_scale: f64,
    pub preempt_ms: i64,
    pub fade_in_ms: f64,
    pub hit_animations: bool,
    pub hit_lighting: bool,
    pub hidden: bool,
    pub hidden_only_approach: bool,
    pub traceable: bool,
}

pub struct CachedLayer {
    pub image: Img,
    pub offset: (i64, i64),
}

/// 跨线程共享的滑条主体图层缓存。
///
/// 滑条主体图层（2 倍超采样描边 + Lanczos 降采样）是单帧渲染里最贵的一步（实测约
/// 40ms），输入只有「滑条序号 + 路径几何 + 宽度 + 颜色 + traceable」，在同一
/// [`RenderContext`] 内是纯函数，可安全共享。按滑条序号建槽、`OnceLock` 惰性初始化：
/// 多线程同时请求同一条滑条时只有一个真正构建、其余等待复用（否则同一张谱面会被
/// 重复构建约「线程数」次）。不同上下文之间不共享，同一上下文的多帧全程复用。
pub struct SharedBodyLayers {
    slots: Box<[OnceLock<CachedLayer>]>,
    /// 完整计时曲线可能含几十万个点，必须跨线程共享，避免每个 worker 重算并持有副本。
    slider_data: Box<[OnceLock<Arc<SliderRenderData>>]>,
    cache_identity: Arc<()>,
}

impl SharedBodyLayers {
    pub fn new(hit_object_count: usize) -> Self {
        Self {
            slots: (0..hit_object_count)
                .map(|_| OnceLock::new())
                .collect::<Vec<_>>()
                .into_boxed_slice(),
            slider_data: (0..hit_object_count)
                .map(|_| OnceLock::new())
                .collect::<Vec<_>>()
                .into_boxed_slice(),
            cache_identity: Arc::new(()),
        }
    }

    /// 返回该滑条已缓存的图层；尚未构建时调用 `build` 并记住结果。
    /// `OnceLock::get_or_init` 可能被多个线程同时调用，因此闭包必须在锁内重新取得
    /// 所需数据，不能依赖调用方的可变借用。
    pub fn get_or_init(&self, index: usize, build: impl FnOnce() -> CachedLayer) -> &CachedLayer {
        self.slots[index].get_or_init(build)
    }

    pub fn slider_data(
        &self,
        index: usize,
        build: impl FnOnce() -> SliderRenderData,
    ) -> &Arc<SliderRenderData> {
        self.slider_data[index].get_or_init(|| Arc::new(build()))
    }
}

#[derive(Default)]
pub struct RenderCache {
    context_identity: Weak<()>,
    pub resized_alpha: HashMap<(u64, (u32, u32), u8), Img>,
    pub procedural: HashMap<(u64, [u8; 3]), Img>,
    pub slider_data: HashMap<usize, Arc<SliderRenderData>>,
    /// 已按 alpha 派生的滑条主体图层（本线程私有）；基础图层见 [`SharedBodyLayers`]。
    pub slider_body_alpha_layers: HashMap<(usize, u8), CachedLayer>,
    pub reverse_arrows: HashMap<(i64, [u8; 3]), Img>,
    /// 滑条球方向箭头：白色图标，按旋转角度（度，取整）缓存。
    pub ball_arrows: HashMap<i64, Img>,
    pub slider_tick_sprites: HashMap<(i64, [u8; 3]), Img>,
    /// 跟随点图标：按（像素高度，旋转角度）缓存，两者的取值都很少。
    pub follow_point_sprites: HashMap<(i64, i64), Img>,
}

impl RenderCache {
    /// 线程缓存可跨导出任务存活，但路径、尺寸、颜色和 alpha 变体只属于当前上下文。
    pub(super) fn prepare_for_context(&mut self, context: &RenderContext) {
        let identity = &context.body_layers.cache_identity;
        if self.context_identity.as_ptr() != Arc::as_ptr(identity) {
            // Weak 保留旧标识的分配，避免上下文销毁后地址复用造成错误命中。
            *self = Self {
                context_identity: Arc::downgrade(identity),
                ..Self::default()
            };
        }
    }
}

/// std 渲染使用的皮肤参数。
pub struct Skin {
    /// 0-9 数字位图（程序化生成，已裁剪到字形边界）。
    pub digit_crops: Vec<&'static Img>,
    /// combo 数字重叠量（来自 skin 配置 HIT_CIRCLE_OVERLAP）。
    pub hitcircle_overlap: i64,
    /// combo 颜色（谱面 [Colours] 优先，否则用 skin 配置的配色）。
    pub combo_colors: Vec<[u8; 3]>,
}

pub struct RenderContext {
    pub hit_objects: Vec<StandardHitObject>,
    pub combo_info: Vec<ComboInfo>,
    /// 整个谱面展开后的跟随点（世界坐标），见
    /// [`super::follow_points::build_follow_points`]。
    pub follow_points: Vec<super::follow_points::FollowPoint>,
    pub skin: Skin,
    pub settings: RenderSettings,
    pub style: crate::render::shared::standard::style::StandardRenderStyle,
    pub frame_layout: FrameLayout,
    pub frame_circle_diameter: i64,
    pub spinner_size: i64,
    pub spinner_od: f64,
    pub spinner_rate: f64,
    pub spun_out: bool,
    pub slider_follow_size: i64,
    pub slider_ball_size: i64,
    pub slider_tick_rate: f64,
    pub slider_multiplier: f64,
    /// 每个音符开始时生效的 (beat_length, slider_velocity) 缓存。
    pub slider_timings: Vec<(f64, f64)>,
    /// 跨线程共享的滑条主体图层缓存，见 [`SharedBodyLayers`]。
    pub body_layers: SharedBodyLayers,
    pub time_axis: TimeAxis,
    pub output_format: crate::render::geometry::OutputFormat,
    /// 等最终画布布局就绪后初始化，避免 MP4 居中偏移使自动光圈错位。
    pub flashlight: Option<super::visibility::StandardFlashlightCache>,
    /// 自动光标轨迹与精灵在最终布局确定后按需初始化，并跨导出线程共享。
    pub autoplay: Option<super::autoplay::AutoplayCache>,
    /// 外部加载的 osu! 皮肤，为 None 时保持默认程序化渲染。
    pub custom_skin: Option<Arc<crate::skin::Skin>>,
    pub show_cursor: bool,
    pub(super) cursor_particles: Option<super::autoplay::particles::Sources>,
}

impl RenderContext {
    pub(crate) fn cursor_scale(&self) -> f64 {
        let mut scale = self.frame_layout.scale * self.style.cursor_scale;
        if self.style.auto_cursor_size {
            // lazer 的光标使用 Mod 生效后的 CS，但不包含旧版判定半径的舍入补偿。
            let cs_scale = self.settings.object_scale as f32
                / super::constants::BROKEN_GAMEFIELD_ROUNDING_ALLOWANCE as f32;
            scale *= f64::from(1.8 * cs_scale);
        }
        scale
    }

    pub fn slider_body_widths(&self, legacy: bool) -> (f64, f64) {
        use super::constants::{ARGON_SLIDER_BORDER_PORTION, ARGON_SLIDER_WIDTH_RATIO};

        let diameter = self.frame_circle_diameter as f64;
        if legacy {
            // Legacy 的 128px 圈两侧各留 5px 阴影，可见边框每侧占 7px。
            (diameter * 118.0 / 128.0, diameter * 104.0 / 128.0)
        } else {
            let outer = diameter * ARGON_SLIDER_WIDTH_RATIO;
            (outer, outer * (1.0 - ARGON_SLIDER_BORDER_PORTION))
        }
    }

    pub fn with_skin(mut self, skin: Option<Arc<crate::skin::Skin>>) -> Self {
        self.custom_skin = skin;
        self
    }
}

pub struct RowTiming {
    pub start_time: i64,
    pub is_preview: bool,
    pub break_periods: Vec<BreakPeriod>,
}

// ——— 音符对象辅助函数 ———

pub fn standard_objects(beatmap: &Beatmap) -> Result<Vec<StandardHitObject>> {
    match &beatmap.hit_objects {
        HitObjects::Standard(v) if !v.is_empty() => Ok(v.clone()),
        HitObjects::Standard(_) => Err(PreviewError::render("standard beatmap has no hit objects")),
        _ => Err(PreviewError::render(
            "beatmap is not an osu!standard beatmap",
        )),
    }
}

pub fn apply_standard_object_mods(
    hit_objects: Vec<StandardHitObject>,
    mods: Option<&ModSettings>,
) -> Vec<StandardHitObject> {
    crate::domain::rulesets::standard::apply_object_mods(hit_objects, mods)
}

// ——— 难度 ———

struct EffectiveDifficulty {
    circle_size: f32,
    approach_rate: f32,
}

fn effective_difficulty(beatmap: &Beatmap, mods: Option<&ModSettings>) -> EffectiveDifficulty {
    let od = beatmap.difficulty.get_f64_or("OverallDifficulty", 5.0) as f32;
    let mut cs = beatmap.difficulty.get_f64_or("CircleSize", 5.0) as f32;
    let mut ar = beatmap
        .difficulty
        .get_f64("ApproachRate")
        .map(|value| value as f32)
        .unwrap_or(od);

    if let Some(m) = mods {
        if m.easy {
            cs *= 0.5;
            ar *= 0.5;
        }
        if m.hard_rock {
            cs = (cs * 1.3).min(10.0);
            ar = (ar * 1.4).min(10.0);
        }
        if m.has_da() {
            if let Some(v) = m.da_cs {
                cs = v as f32;
            }
            if let Some(v) = m.da_ar {
                ar = v as f32;
            }
        }
    }
    EffectiveDifficulty {
        circle_size: cs,
        approach_rate: ar,
    }
}

pub fn build_render_settings(beatmap: &Beatmap, mods: Option<&ModSettings>) -> RenderSettings {
    let difficulty = effective_difficulty(beatmap, mods);
    let difficulty_range = (difficulty.circle_size as f64 - 5.0) / 5.0;
    let scale = ((1.0 - 0.7_f32 as f64 * difficulty_range) as f32 / 2.0
        * crate::render::cpu::modes::standard::constants::BROKEN_GAMEFIELD_ROUNDING_ALLOWANCE
            as f32) as f64;
    let circle_radius = crate::render::cpu::modes::standard::constants::OBJECT_RADIUS * scale;
    let circle_diameter = py_round(circle_radius * 2.0).max(1);
    let preempt_ms = super::stacking::calculate_preempt(difficulty.approach_rate);
    let hidden = mods.map(|m| m.hidden).unwrap_or(false);
    let traceable = mods.map(|m| m.traceable).unwrap_or(false);
    let fade_in_ms = if hidden {
        preempt_ms as f64 * 0.4
    } else {
        400.0 * (preempt_ms as f64 / 450.0).min(1.0)
    };
    RenderSettings {
        circle_diameter,
        object_scale: scale,
        preempt_ms,
        fade_in_ms,
        hit_animations: false,
        hit_lighting: false,
        hidden,
        hidden_only_approach: false,
        traceable,
    }
}

/// 计算 playfield 在单帧中的位置与缩放，与游戏内 1080p（16:9）布局一致。
///
/// lazer 16:9 窗口（OsuPlayfieldAdjustmentContainer）：游戏空间 1365.33×768，容器取
/// 80% 后按 4:3 适配得 819.2×614.4（512×384 的 1.6 倍），居中并整体下移 8×scale。
/// 本帧 683×384 恰为游戏空间一半，因此缩放 0.8，留白与游戏内完全等比。
pub fn build_frame_layout(output_format: crate::render::geometry::OutputFormat) -> FrameLayout {
    let geometry = crate::render::geometry::standard_geometry(output_format);
    let scale = crate::render::cpu::modes::standard::constants::PLAYFIELD_VIEWPORT_RATIO
        * crate::render::geometry::output_scale(
            crate::render::geometry::GameMode::Standard,
            output_format,
        );
    FrameLayout {
        playfield_left: geometry.playfield.x as f64,
        playfield_top: geometry.playfield.y as f64,
        scale,
        frame_width: geometry.content.width,
        frame_height: geometry.content.height,
        content: geometry.content,
    }
}

/// MP4 物件层布局：帧尺寸 = 视频画布，内容框按 [`video_canvas`] 居中。
///
/// 物件层与最终画布同尺寸后，物件只会在视频边界被裁剪，不会再被内容框
/// 切掉一半；缩放与物件尺寸完全沿用内容框布局，因此分辨率与物件大小都不变。
pub fn build_video_frame_layout(
    output_format: crate::render::geometry::OutputFormat,
) -> FrameLayout {
    let layout = build_frame_layout(output_format);
    let geometry = crate::render::geometry::standard_geometry(output_format);
    let canvas = crate::render::geometry::video_canvas(geometry.content);
    FrameLayout {
        playfield_left: layout.playfield_left + canvas.origin_x as f64,
        playfield_top: layout.playfield_top + canvas.origin_y as f64,
        frame_width: canvas.width as i64,
        frame_height: canvas.height as i64,
        content: crate::render::geometry::PixelRect {
            x: canvas.origin_x,
            y: canvas.origin_y,
            width: layout.frame_width,
            height: layout.frame_height,
        },
        ..layout
    }
}

/// 计算每个物件的连击色与连击序号。
///
/// 与 lazer `IHasComboInformation.UpdateComboInformation` 一致：`ComboIndex` 与
/// `ComboIndexWithOffsets` 都从 0 起，新连击各 +1（后者再叠加 `ComboOffset`）。
/// 第一个物件（以及转盘之后的第一个）按「新连击」处理，所以第一个连击序号是 1、
/// 取第二个颜色；转盘即使带新连击标记也不开启新连击。
///
/// `colors_from_beatmap` 时按 lazer `LegacyBeatmapSkin` 用带 offset 的序号取色，
/// 否则按 `LegacySkin` / Argon 用不带 offset 的序号取色。
pub fn build_combo_info(
    hit_objects: &[StandardHitObject],
    combo_colors: &[[u8; 3]],
    colors_from_beatmap: bool,
) -> Vec<ComboInfo> {
    let mut combo_info = Vec::with_capacity(hit_objects.len());
    let mut combo_index: usize = 0;
    let mut index_with_offsets: usize = 0;
    let mut number: u32 = 0;
    let mut previous_was_spinner = false;

    for (index, hit_object) in hit_objects.iter().enumerate() {
        let is_spinner = hit_object.hit_type & 8 != 0;
        let starts_combo =
            !is_spinner && (hit_object.new_combo || index == 0 || previous_was_spinner);
        if starts_combo {
            combo_index += 1;
            index_with_offsets += hit_object.combo_offset.max(0) as usize + 1;
            number = 1;
        } else {
            number += 1;
        }
        let color_index = if colors_from_beatmap {
            index_with_offsets
        } else {
            combo_index
        };
        combo_info.push(ComboInfo {
            color: combo_colors[color_index % combo_colors.len()],
            number,
            skin_color_index: (!colors_from_beatmap).then_some(combo_index),
        });
        previous_was_spinner = is_spinner;
    }
    combo_info
}

/// 加载 std 皮肤：数字位图程序化生成，颜色与重叠量来自统一 skin 配置。
pub fn load_skin(beatmap: &Beatmap) -> Skin {
    let skin_config = &crate::config::current().skin;
    let digit_crops = (0..10).map(super::digits::digit_image).collect();
    // 谱面自带 [Colours] 时优先使用；否则用 skin 配色；都没有则回退 Argon 默认
    let combo_colors = if !beatmap.combo_colors.is_empty() {
        beatmap.combo_colors.clone()
    } else if !skin_config.COMBO_COLORS.is_empty() {
        skin_config.COMBO_COLORS.clone()
    } else {
        crate::render::cpu::modes::standard::constants::ARGON_COMBO_COLORS.to_vec()
    };
    Skin {
        digit_crops,
        hitcircle_overlap: skin_config.HIT_CIRCLE_OVERLAP,
        combo_colors,
    }
}

pub fn build_render_context(
    beatmap: &Beatmap,
    hit_objects: Vec<StandardHitObject>,
    mods: Option<&ModSettings>,
    time_axis: TimeAxis,
    output_format: crate::render::geometry::OutputFormat,
) -> RenderContext {
    build_context(beatmap, hit_objects, mods, time_axis, output_format, true)
}

fn build_context(
    beatmap: &Beatmap,
    mut hit_objects: Vec<StandardHitObject>,
    mods: Option<&ModSettings>,
    time_axis: TimeAxis,
    output_format: crate::render::geometry::OutputFormat,
    stack: bool,
) -> RenderContext {
    let skin = load_skin(beatmap);
    let mut settings = build_render_settings(beatmap, mods);
    let config = crate::config::current();
    let standard = &config.render.standard;
    (settings.hit_animations, settings.hit_lighting) = match output_format {
        crate::render::geometry::OutputFormat::Png => (
            standard.png.style.HIT_ANIMATIONS,
            standard.png.style.HIT_LIGHTING,
        ),
        crate::render::geometry::OutputFormat::Gif => (
            standard.gif.style.HIT_ANIMATIONS,
            standard.gif.style.HIT_LIGHTING,
        ),
        crate::render::geometry::OutputFormat::Mp4 => (
            standard.mp4.style.HIT_ANIMATIONS,
            standard.mp4.style.HIT_LIGHTING,
        ),
    };
    let style = crate::render::shared::standard::style::StandardRenderStyle::current(output_format);
    if stack {
        super::stacking::apply_stacking(
            &mut hit_objects,
            beatmap.format_version(),
            settings.preempt_ms as f32 * beatmap.stack_leniency() as f32,
        );
    }
    let frame_layout = build_frame_layout(output_format);
    let combo_info = build_combo_info(
        &hit_objects,
        &skin.combo_colors,
        !beatmap.combo_colors.is_empty(),
    );
    let frame_circle_diameter =
        py_round(settings.circle_diameter as f64 * frame_layout.scale).max(1);
    let slider_tick_rate = beatmap.difficulty.get_f64("SliderTickRate").unwrap_or(1.0);
    let slider_multiplier = beatmap
        .difficulty
        .get_f64("SliderMultiplier")
        .unwrap_or(1.4);
    let slider_timings = hit_objects
        .iter()
        .map(|hit_object| {
            if beatmap.timing_points.is_empty() {
                (500.0, 1.0)
            } else {
                crate::domain::parser::resolve_slider_timing(
                    hit_object.start_time,
                    &beatmap.timing_points,
                )
            }
        })
        .collect();
    // 滑条主体图层缓存按物件序号建槽，需要先记下数量：`hit_objects` 随后被移入上下文。
    let hit_objects_count = hit_objects.len();
    // 跟随点在世界坐标下只依赖堆叠后的物件位置与 preempt，与输出格式无关，
    // 因此在这里一次算好，PNG/GIF/MP4 与实时预览共用同一份。
    // 注意颜色不跟随连击色：lazer `ArgonFollowPoint` 用的是固定渐变。
    let follow_points = super::follow_points::build_follow_points(&hit_objects, &settings);
    let mut spinner_od = beatmap.difficulty.get_f64_or("OverallDifficulty", 5.0);
    if let Some(mods) = mods {
        if mods.easy {
            spinner_od *= 0.5;
        }
        if mods.hard_rock {
            spinner_od = (spinner_od * 1.4).min(10.0);
        }
        if let Some(od) = mods.da_od {
            spinner_od = od;
        }
    }
    RenderContext {
        style,
        spinner_od,
        spinner_rate: mods.map_or(1.0, |mods| mods.speed_multiplier),
        cursor_particles: style
            .show_cursor
            .then(|| super::autoplay::particles::Sources::new(beatmap, &hit_objects)),
        hit_objects,
        combo_info,
        follow_points,
        skin,
        settings,
        frame_layout,
        frame_circle_diameter,
        spinner_size: py_round(
            crate::render::cpu::modes::standard::constants::PLAYFIELD_WIDTH
                .min(crate::render::cpu::modes::standard::constants::PLAYFIELD_HEIGHT)
                * 0.95
                * frame_layout.scale,
        )
        .max(1),
        slider_follow_size: py_round(settings.circle_diameter as f64 * 2.4 * frame_layout.scale)
            .max(1),
        slider_ball_size: py_round(
            settings.circle_diameter as f64
                * crate::render::cpu::modes::standard::constants::ARGON_SLIDER_WIDTH_RATIO
                * frame_layout.scale,
        )
        .max(1),
        slider_tick_rate,
        slider_multiplier,
        slider_timings,
        body_layers: SharedBodyLayers::new(hit_objects_count),
        time_axis,
        output_format,
        flashlight: mods
            .is_some_and(|mods| mods.flashlight)
            .then(|| super::visibility::StandardFlashlightCache::new(&beatmap.break_periods)),
        spun_out: mods.is_some_and(|mods| mods.spun_out),
        autoplay: (style.show_cursor || mods.is_some_and(|mods| mods.flashlight))
            .then(super::autoplay::AutoplayCache::new),
        custom_skin: None,
        show_cursor: style.show_cursor,
    }
}

/// MP4 专用渲染上下文：物件层绘制在最终视频画布上（见 [`build_video_frame_layout`]）。
///
/// 除 `frame_layout` 之外的字段都由缩放倍率推导，而两套布局的 `scale` 相同，
/// 因此物件尺寸与内容框布局完全一致。
pub fn build_video_render_context(
    beatmap: &Beatmap,
    hit_objects: Vec<StandardHitObject>,
    mods: Option<&ModSettings>,
    time_axis: TimeAxis,
    output_format: crate::render::geometry::OutputFormat,
) -> RenderContext {
    let mut context = build_render_context(beatmap, hit_objects, mods, time_axis, output_format);
    context.frame_layout = build_video_frame_layout(output_format);
    context
}

/// 回放使用准备层的稳定对象顺序和堆叠结果；只在这里生成像素缓存。
#[cfg(feature = "replay")]
pub fn build_replay_context(
    beatmap: &Beatmap,
    prepared: &crate::replay::preparation::standard::PreparedStandard,
    time_axis: TimeAxis,
    output_format: crate::render::geometry::OutputFormat,
) -> RenderContext {
    let objects = prepared
        .objects
        .iter()
        .map(|object| {
            let mut source = object.source.clone();
            source.end_time = object.end.round_ties_even() as i64;
            source
        })
        .collect();
    let mut context = build_context(
        beatmap,
        objects,
        Some(&prepared.mods.settings),
        time_axis,
        output_format,
        false,
    );
    // 几何已翻转和堆叠，渲染只应用难度与可见性，禁止再次变换物件或光标。
    context.cursor_particles.get_or_insert_with(|| {
        super::autoplay::particles::Sources::new(beatmap, &context.hit_objects)
    });
    context.autoplay = None;
    context.flashlight = None;
    context.show_cursor = false;
    context.settings.hidden_only_approach = prepared.mods.hidden_only_approach;
    context.frame_layout = super::osr::replay_layout(output_format);
    context
}

// ——— 行时间 ———

pub fn choose_row_start_times(
    beatmap: &Beatmap,
    hit_objects: &[StandardHitObject],
    row_count: usize,
    images_per_row: usize,
    ms_per_row_duration: i64,
    selection: PreviewTimeSelection,
) -> Result<Vec<RowTiming>> {
    let row_duration = (images_per_row as i64 - 1) * ms_per_row_duration;
    let spans: Vec<(i64, i64)> = hit_objects
        .iter()
        .map(|o| (o.start_time, o.end_time))
        .collect();
    let chosen = selection.choose(beatmap, spans, row_count, row_duration)?;
    Ok(chosen
        .into_iter()
        .map(|t| RowTiming {
            start_time: t.start_time,
            is_preview: t.is_preview,
            break_periods: t.break_periods,
        })
        .collect())
}

// ——— 画布尺寸 ———

pub fn png_canvas_size() -> (i64, i64) {
    let standard_png_sizing = standard_constants::png::sizing();
    let config = &crate::config::current().render.standard.png;
    let geometry =
        crate::render::geometry::standard_geometry(crate::render::geometry::OutputFormat::Png);
    let unit_width = geometry.content.width
        + standard_png_sizing.INFO_MARGIN_LEFT
        + standard_png_sizing.INFO_MARGIN_RIGHT;
    let unit_height = geometry.content.height
        + standard_png_sizing.INFO_MARGIN_TOP
        + standard_png_sizing.INFO_MARGIN_BOTTOM;
    let width = standard_png_sizing.PAGE_MARGIN_LEFT
        + standard_png_sizing.PAGE_MARGIN_RIGHT
        + config.structure.IMAGES_PER_ROW as i64 * unit_width
        + (crate::config::current()
            .render
            .standard
            .png
            .structure
            .IMAGES_PER_ROW as i64
            - 1)
            * standard_png_sizing.COLUMN_GAP;
    let height = standard_png_sizing.PAGE_MARGIN_TOP
        + standard_png_sizing.PAGE_MARGIN_BOTTOM
        + config.structure.ROW_COUNT as i64 * unit_height
        + (crate::config::current()
            .render
            .standard
            .png
            .structure
            .ROW_COUNT as i64
            - 1)
            * standard_png_sizing.ROW_GAP;
    (width, height)
}

pub fn gif_canvas_size() -> (i64, i64) {
    let standard_gif_sizing = standard_constants::gif::sizing();
    let config = &crate::config::current().render.standard.gif;
    let geometry =
        crate::render::geometry::standard_geometry(crate::render::geometry::OutputFormat::Gif);
    let unit_width = geometry.content.width
        + standard_gif_sizing.INFO_MARGIN_LEFT
        + standard_gif_sizing.INFO_MARGIN_RIGHT;
    let info_bottom = if standard_constants::gif::style::SHOW_TIME_LABEL {
        standard_gif_sizing.INFO_MARGIN_BOTTOM
    } else {
        0
    };
    let unit_height = geometry.content.height + standard_gif_sizing.INFO_MARGIN_TOP + info_bottom;
    let width = standard_gif_sizing.PAGE_MARGIN_LEFT
        + standard_gif_sizing.PAGE_MARGIN_RIGHT
        + config.structure.IMAGES_PER_ROW as i64 * unit_width
        + (config.structure.IMAGES_PER_ROW as i64 - 1) * standard_gif_sizing.GRID_GAP;
    let height = standard_gif_sizing.PAGE_MARGIN_TOP
        + standard_gif_sizing.PAGE_MARGIN_BOTTOM
        + config.structure.ROW_COUNT as i64 * unit_height
        + (config.structure.ROW_COUNT as i64 - 1) * standard_gif_sizing.GRID_GAP;
    (width, height)
}

pub fn gif_frame_origin(segment_index: usize) -> (i64, i64) {
    let standard_gif_sizing = standard_constants::gif::sizing();
    let geometry =
        crate::render::geometry::standard_geometry(crate::render::geometry::OutputFormat::Gif);
    let row_index = (segment_index
        / crate::config::current()
            .render
            .standard
            .gif
            .structure
            .IMAGES_PER_ROW) as i64;
    let image_index = (segment_index
        % crate::config::current()
            .render
            .standard
            .gif
            .structure
            .IMAGES_PER_ROW) as i64;
    let unit_width = geometry.content.width
        + standard_gif_sizing.INFO_MARGIN_LEFT
        + standard_gif_sizing.INFO_MARGIN_RIGHT;
    let info_bottom = if standard_constants::gif::style::SHOW_TIME_LABEL {
        standard_gif_sizing.INFO_MARGIN_BOTTOM
    } else {
        0
    };
    let unit_height = geometry.content.height + standard_gif_sizing.INFO_MARGIN_TOP + info_bottom;
    let x = standard_gif_sizing.PAGE_MARGIN_LEFT
        + standard_gif_sizing.INFO_MARGIN_LEFT
        + image_index * (unit_width + standard_gif_sizing.GRID_GAP);
    let y = standard_gif_sizing.PAGE_MARGIN_TOP
        + standard_gif_sizing.INFO_MARGIN_TOP
        + row_index * (unit_height + standard_gif_sizing.GRID_GAP);
    (x, y)
}

// ——— 可见索引 ———

pub fn build_visible_indexes_by_snapshot(
    context: &RenderContext,
    snapshot_times: &[i64],
) -> Vec<Vec<usize>> {
    let index = VisibleIndexCache::for_skin(
        &context.hit_objects,
        &context.settings,
        context.custom_skin.as_deref(),
    );
    snapshot_times.iter().map(|&time| index.at(time)).collect()
}

/// 预先排序可见性边界，供实时渲染逐帧复用，避免每帧对整张谱面排序。
pub struct VisibleIndexCache {
    visibility: crate::render::shared::standard::visibility::ObjectVisibility,
}

impl VisibleIndexCache {
    pub fn new(hit_objects: &[StandardHitObject], settings: &RenderSettings) -> Self {
        Self::build(hit_objects, settings, settings.hit_lighting, |slider| {
            settings.max_head_lifetime(slider)
        })
    }

    fn for_skin(
        hit_objects: &[StandardHitObject],
        settings: &RenderSettings,
        skin: Option<&crate::skin::Skin>,
    ) -> Self {
        let lighting = settings.hit_lighting && skin.is_some_and(|s| s.standard.lighting.is_some());
        Self::build(hit_objects, settings, lighting, |slider| {
            settings.head_lifetime(slider, skin)
        })
    }

    fn build(
        hit_objects: &[StandardHitObject],
        settings: &RenderSettings,
        lighting: bool,
        lifetime: impl Fn(bool) -> i64,
    ) -> Self {
        let circle = lifetime(false);
        let slider = lifetime(true);
        let tail_duration = if lighting {
            crate::render::shared::standard::circle::LIGHTING_MS
        } else {
            0
        };
        Self {
            visibility: crate::render::shared::standard::visibility::ObjectVisibility::new(
                hit_objects.iter().enumerate().map(|(id, object)| {
                    (
                        object.start_time - settings.preempt_ms,
                        visible_end_time(
                            object,
                            if object.hit_type & 2 != 0 {
                                slider
                            } else {
                                circle
                            },
                        )
                        .max(object.end_time.saturating_add(tail_duration)),
                        id,
                    )
                }),
            ),
        }
    }

    pub fn at(&self, snapshot_time: i64) -> Vec<usize> {
        self.visibility.at(snapshot_time).collect()
    }
}

pub(crate) fn visible_end_time(hit_object: &StandardHitObject, head_duration: i64) -> i64 {
    if hit_object.hit_type & 8 != 0 {
        return hit_object.end_time + standard_constants::SPINNER_FADE_OUT_MS;
    }
    let head_end = hit_object.start_time.saturating_add(head_duration);
    if hit_object.hit_type & 2 != 0 {
        head_end.max(hit_object.end_time + standard_constants::SLIDER_FADE_OUT_MS)
    } else {
        head_end
    }
}

// ——— 坐标变换 ———

pub fn to_frame_point(x: f64, y: f64, frame_layout: &FrameLayout) -> (f64, f64) {
    (
        frame_layout.playfield_left + x * frame_layout.scale,
        frame_layout.playfield_top + y * frame_layout.scale,
    )
}

pub fn stack_offset(hit_object: &StandardHitObject, settings: &RenderSettings) -> f64 {
    (hit_object.stack_height as f32 * settings.object_scale as f32 * -6.4) as f64
}

pub fn stacked_position(hit_object: &StandardHitObject, settings: &RenderSettings) -> (f64, f64) {
    let offset = stack_offset(hit_object, settings);
    (hit_object.x as f64 + offset, hit_object.y as f64 + offset)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn beatmap_with_difficulty(circle_size: &str, approach_rate: &str) -> Beatmap {
        let mut difficulty = crate::domain::models::KvSection::default();
        difficulty.insert("CircleSize", circle_size.to_string());
        difficulty.insert("ApproachRate", approach_rate.to_string());
        Beatmap {
            metadata: Default::default(),
            difficulty,
            general: Default::default(),
            timing_points: Vec::new(),
            hit_objects: HitObjects::Standard(Vec::new()),
            break_periods: Vec::new(),
            background_filename: None,
            video: None,
            combo_colors: Vec::new(),
            beat_divisor: 0,
        }
    }

    fn circle(x: i32, y: i32, start_time: i64) -> StandardHitObject {
        StandardHitObject {
            x,
            y,
            start_time,
            end_time: start_time,
            hit_type: 1,
            ..Default::default()
        }
    }

    /// 三个可区分的连击色，用于观察取色索引。
    const COLORS: [[u8; 3]; 3] = [[10, 10, 10], [20, 20, 20], [30, 30, 30]];

    #[test]
    fn first_combo_starts_at_colour_index_one() {
        // 与 lazer 一致：谱面首个物件按新连击处理，序号从 0 自增到 1，
        // 因此第一个连击取的是第二个颜色（stable/lazer 里第一个连击色会被跳过）。
        let objects = vec![
            StandardHitObject {
                new_combo: true,
                ..circle(0, 0, 0)
            },
            circle(0, 0, 100),
        ];
        let info = build_combo_info(&objects, &COLORS, true);
        assert_eq!(info[0].color, COLORS[1]);
        assert_eq!((info[0].number, info[1].number), (1, 2));

        // 带 offset 的新连击会额外跳色：offset = 1 时索引再 +2。
        let objects = vec![
            StandardHitObject {
                new_combo: true,
                ..circle(0, 0, 0)
            },
            StandardHitObject {
                new_combo: true,
                combo_offset: 1,
                ..circle(0, 0, 100)
            },
        ];
        let info = build_combo_info(&objects, &COLORS, true);
        assert_eq!(info[0].color, COLORS[1]);
        assert_eq!(info[1].color, COLORS[0]);
    }

    #[test]
    fn skin_colours_ignore_combo_offsets() {
        // 谱面自带 [Colours] 时按 lazer `LegacyBeatmapSkin` 用带 offset 的序号，
        // 否则按皮肤用不带 offset 的序号。
        let objects = vec![
            StandardHitObject {
                new_combo: true,
                ..circle(0, 0, 0)
            },
            StandardHitObject {
                new_combo: true,
                combo_offset: 1,
                ..circle(0, 0, 100)
            },
        ];
        let from_skin = build_combo_info(&objects, &COLORS, false);
        assert_eq!(from_skin[0].color, COLORS[1]);
        assert_eq!(from_skin[1].color, COLORS[2]);
    }

    #[test]
    fn spinner_never_starts_a_combo_and_the_next_object_does() {
        let mut spinner = circle(0, 0, 100);
        spinner.hit_type = 8;
        spinner.new_combo = true;
        spinner.end_time = 500;
        let objects = vec![
            StandardHitObject {
                new_combo: true,
                ..circle(0, 0, 0)
            },
            spinner,
            circle(0, 0, 1000),
        ];
        let info = build_combo_info(&objects, &COLORS, true);
        // 转盘沿用当前连击（序号继续），紧随其后的物件一定开启新连击。
        assert_eq!((info[0].number, info[1].number, info[2].number), (1, 2, 1));
        assert_eq!(info[2].color, COLORS[2]);
    }

    #[test]
    fn coordinate_mods_flip_objects_before_stacking_and_offsetting() {
        let settings = RenderSettings {
            circle_diameter: 128,
            object_scale: 0.5,
            preempt_ms: 1200,
            fade_in_ms: 400.0,
            hit_animations: false,
            hit_lighting: false,
            hidden: false,
            hidden_only_approach: false,
            traceable: false,
        };
        for (code, expected) in [("HR", (100, 284)), ("MR", (412, 100))] {
            let mods = crate::domain::mods::parse_mods(&[code.into()]).unwrap();
            let mut objects = apply_standard_object_mods(
                vec![circle(100, 100, 1000), circle(100, 100, 1050)],
                Some(&mods),
            );
            super::super::stacking::apply_stacking(&mut objects, 14, 100.0);

            assert_eq!((objects[0].x, objects[0].y), expected, "{code}");
            assert_eq!(objects[0].stack_height, 1);
            let (x, y) = stacked_position(&objects[0], &settings);
            assert!((x - (expected.0 as f64 - 3.2)).abs() < 0.0001, "{code}");
            assert!((y - (expected.1 as f64 - 3.2)).abs() < 0.0001, "{code}");
        }
    }

    #[test]
    fn render_settings_use_game_precision_for_difficulty_values() {
        let beatmap = beatmap_with_difficulty("4", "9.3");
        let settings = build_render_settings(&beatmap, None);

        assert_eq!(settings.preempt_ms, 554);
        let expected_scale = ((1.0 - 0.7_f32 as f64 * ((4.0_f32 as f64 - 5.0) / 5.0)) as f32 / 2.0
            * crate::render::cpu::modes::standard::constants::BROKEN_GAMEFIELD_ROUNDING_ALLOWANCE
                as f32) as f64;
        assert_eq!(settings.object_scale, expected_scale);
    }

    #[test]
    fn difficulty_adjust_negative_ar_extends_preempt_time() {
        let beatmap = beatmap_with_difficulty("4", "5");
        let mods = ModSettings {
            da_ar: Some(-10.0),
            ..ModSettings::new()
        };
        let settings = build_render_settings(&beatmap, Some(&mods));

        // osu! 的 AR 曲线在 AR<0 时继续线性外推；AR=-10 对应 3000ms。
        assert_eq!(settings.preempt_ms, 3000);
    }

    #[test]
    fn video_layout_centers_content_box_without_resizing_objects() {
        for scale in [1.0_f64, 2.0] {
            let mut custom = crate::config::CoreConfig::default();
            custom.render.standard.mp4.SCALE = scale;
            crate::config::with_config(std::sync::Arc::new(custom), || {
                let content = build_frame_layout(crate::render::geometry::OutputFormat::Mp4);
                let video = build_video_frame_layout(crate::render::geometry::OutputFormat::Mp4);
                let canvas = crate::render::geometry::video_canvas(
                    crate::render::geometry::standard_geometry(
                        crate::render::geometry::OutputFormat::Mp4,
                    )
                    .content,
                );
                assert_eq!(
                    (video.frame_width, video.frame_height),
                    (canvas.width as i64, canvas.height as i64)
                );
                assert_eq!(video.content.width, content.frame_width);
                assert_eq!(video.content.height, content.frame_height);
                assert_eq!(
                    video.content.x,
                    video.frame_width - content.frame_width - video.content.x
                );
                assert_eq!(
                    video.playfield_left,
                    content.playfield_left + video.content.x as f64
                );
                assert_eq!(
                    video.playfield_top,
                    content.playfield_top + video.content.y as f64
                );
                // 缩放倍率与派生尺寸都不变 => 物件大小不变。
                assert_eq!(video.scale, content.scale);
                let beatmap = beatmap_with_difficulty("4", "5");
                let content_context = build_render_context(
                    &beatmap,
                    Vec::new(),
                    None,
                    TimeAxis::new(0),
                    crate::render::geometry::OutputFormat::Mp4,
                );
                let video_context = build_video_render_context(
                    &beatmap,
                    Vec::new(),
                    None,
                    TimeAxis::new(0),
                    crate::render::geometry::OutputFormat::Mp4,
                );
                assert_eq!(
                    video_context.frame_circle_diameter,
                    content_context.frame_circle_diameter
                );
                assert_eq!(
                    video_context.slider_body_widths(false),
                    content_context.slider_body_widths(false)
                );
                assert_eq!(
                    video_context.slider_follow_size,
                    content_context.slider_follow_size
                );
                assert_eq!(
                    video_context.slider_ball_size,
                    content_context.slider_ball_size
                );
                assert_eq!(video_context.spinner_size, content_context.spinner_size);
                assert_eq!(
                    video_context.settings.circle_diameter,
                    content_context.settings.circle_diameter
                );
                assert_ne!(
                    video_context.frame_layout.frame_width,
                    content_context.frame_layout.frame_width
                );
            });
        }
    }

    #[test]
    fn gif_scale_does_not_affect_mp4_video_layout_and_object_sizes() {
        let beatmap = beatmap_with_difficulty("4", "5");
        let layout_for = |gif_scale: f64| {
            let mut custom = crate::config::CoreConfig::default();
            custom.render.standard.gif.SCALE = gif_scale;
            crate::config::with_config(std::sync::Arc::new(custom), || {
                let context = build_video_render_context(
                    &beatmap,
                    Vec::new(),
                    None,
                    TimeAxis::new(0),
                    crate::render::geometry::OutputFormat::Mp4,
                );
                (
                    context.frame_layout.frame_width,
                    context.frame_layout.frame_height,
                    context.frame_circle_diameter,
                    context.slider_body_widths(false),
                    context.slider_follow_size,
                    context.spinner_size,
                )
            })
        };

        // GIF 绘制缓冲区（SCALE）与 MP4 的分辨率和物件大小无关。
        assert_eq!(layout_for(1.0), layout_for(2.0));
    }
}

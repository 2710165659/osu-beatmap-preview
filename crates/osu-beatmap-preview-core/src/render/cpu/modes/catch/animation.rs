//! osu!catch GIF 渲染器：2×2 分段动画预览或单屏区间预览。
//!
//! 单帧 683×384（16:9），playfield 的位置与缩放按游戏内 1080p 等比换算
//! （见 `render.catch.gif` 中的 playfield 配置），上下左右留白与游戏一致。

use crate::render::cpu::modes::catch::constants as catch_constants;

use crate::domain::errors::{PreviewError, Result};
use crate::domain::models::Beatmap;
use crate::domain::mods::ModSettings;
use crate::domain::shared::time_selection::{GifRenderOptions, TimeAxis};
use crate::domain::timeout::RequestDeadline;
use crate::render::canvas::Img;
use crate::render::cpu::AnimationFrames;
use crate::render::text::{draw_text, text_size};

use super::caught::CatcherDisplay;
use super::drawing::{draw_catch_object_with_alpha, object_diameter};
use super::objects::{build_catch_render_objects, effective_difficulty, ObjType, RenderObject};
use crate::render::visibility::{Flashlight, FlashlightKind, KiaiTimeline, VisibilityTimeline};

pub struct CatchFlashlight {
    path: std::sync::Arc<super::catcher::CatcherPath>,
    timeline: VisibilityTimeline,
}

impl CatchFlashlight {
    pub fn new(
        objects: &[RenderObject],
        breaks: &[crate::domain::models::BreakPeriod],
        path: std::sync::Arc<super::catcher::CatcherPath>,
    ) -> Self {
        let hit_times = objects
            .iter()
            .filter(|object| matches!(object.object_type, ObjType::Fruit | ObjType::Droplet))
            .map(|object| object.start_time as f64);
        Self {
            path,
            timeline: VisibilityTimeline::new(hit_times, breaks),
        }
    }

    pub fn at(&self, time: i64, layout: &AnimationLayout) -> Flashlight {
        Flashlight {
            center: [
                layout.playfield_left + self.path.position_at(time) * layout.playfield_scale,
                layout.playfield_top
                    + crate::render::cpu::modes::catch::constants::STABLE_CATCHER_Y
                        * layout.playfield_scale,
            ],
            radius: 203.125
                * layout.playfield_scale
                * self.timeline.flashlight_scale(FlashlightKind::Catch, time),
            band: false,
            dim: 0.0,
        }
    }
}
fn rhe(value: f64) -> i64 {
    crate::domain::parser::round_half_even(value)
}

// ─── GIF 布局 ───

pub struct AnimationLayout {
    pub canvas_width: i64,
    pub canvas_height: i64,
    /// playfield（512 宽坐标系）在帧内的缩放。
    pub playfield_scale: f64,
    /// playfield 左边缘在帧内的 x 坐标。
    pub playfield_left: f64,
    /// playfield 顶部在帧内的 y 坐标。
    pub playfield_top: f64,
    pub object_scale: f64,
    pub pixels_per_ms: f64,
    /// 已应用 EZ/HR 的 AR 提前时间；DT/HT 通过谱面时钟推进，无需再乘倍速。
    pub time_preempt: f64,
    pub render_scale: f64,
    pub frame_width: i64,
    pub frame_height: i64,
    /// 物件层缓冲内的内容框。视频物件层的帧就是最终画布，底色只填这块区域，
    /// 物件允许溢出到画布边缘；GIF 与实时链路的内容框等于整帧。
    pub content: crate::render::geometry::PixelRect,
    pub playfield_background: [u8; 4],
    pub judgement_line_color: [u8; 4],
    /// HD 下的 Kiai 轮廓；由完整谱面的效果点切换，不跟随 BPM 闪烁。
    pub hidden_kiai: Option<KiaiTimeline>,
    /// 接盘 Kiai 状态时间轴; 与 HD 开关无关.
    pub kiai: Option<KiaiTimeline>,
}

impl AnimationLayout {
    pub fn with_hidden_kiai(mut self, beatmap: &Beatmap, mods: Option<&ModSettings>) -> Self {
        self.hidden_kiai = mods
            .is_some_and(|mods| mods.hidden)
            .then(|| KiaiTimeline::new(&beatmap.timing_points));
        self
    }

    /// 为 WGPU 接盘 Kiai 状态准备时间轴; 已启用 HD 时直接复用 `hidden_kiai`, 避免重复构建.
    pub fn with_kiai(mut self, beatmap: &Beatmap) -> Self {
        if self.hidden_kiai.is_none() {
            self.kiai = Some(KiaiTimeline::new(&beatmap.timing_points));
        }
        self
    }

    pub fn kiai_active_at(&self, time: i64) -> bool {
        self.kiai
            .as_ref()
            .or(self.hidden_kiai.as_ref())
            .is_some_and(|timeline| timeline.is_active_at(time))
    }
}

pub fn build_animation_layout(
    circle_size: f64,
    approach_rate: f64,
    output_format: crate::render::geometry::OutputFormat,
) -> AnimationLayout {
    let geometry = crate::render::geometry::catch_geometry(output_format);
    let render_scale = crate::render::geometry::output_scale(
        crate::render::geometry::GameMode::Catch,
        output_format,
    );
    let playfield_scale =
        crate::render::cpu::modes::catch::constants::PLAYFIELD_SCALE * render_scale;
    let playfield_left = geometry.playfield.x as f64;
    let playfield_top = geometry.playfield.y as f64;
    let object_scale = super::objects::circle_scale(circle_size);

    // 下落速度：AR 时间窗对应「起始高度→接手」的可视下落距离
    let time_range = super::objects::catch_time_range(approach_rate);
    let visible_fall_height = (crate::render::cpu::modes::catch::constants::STABLE_CATCHER_Y
        - crate::render::cpu::modes::catch::constants::STABLE_FRUIT_START_Y)
        * playfield_scale;
    let pixels_per_ms = visible_fall_height / time_range;

    let (canvas_width, canvas_height) = match output_format {
        crate::render::geometry::OutputFormat::Gif => {
            let catch_gif_sizing = catch_constants::gif::sizing();
            let config = &crate::config::current().render.catch.gif;
            let unit_width = geometry.content.width
                + catch_gif_sizing.INFO_MARGIN_LEFT
                + catch_gif_sizing.INFO_MARGIN_RIGHT;
            let info_bottom = if catch_constants::gif::style::SHOW_TIME_LABEL {
                catch_gif_sizing.INFO_MARGIN_BOTTOM
            } else {
                0
            };
            let unit_height =
                geometry.content.height + catch_gif_sizing.INFO_MARGIN_TOP + info_bottom;
            (
                catch_gif_sizing.PAGE_MARGIN_LEFT
                    + catch_gif_sizing.PAGE_MARGIN_RIGHT
                    + config.structure.IMAGES_PER_ROW as i64 * unit_width
                    + (config.structure.IMAGES_PER_ROW as i64 - 1) * catch_gif_sizing.GRID_GAP,
                catch_gif_sizing.PAGE_MARGIN_TOP
                    + catch_gif_sizing.PAGE_MARGIN_BOTTOM
                    + config.structure.ROW_COUNT as i64 * unit_height
                    + (config.structure.ROW_COUNT as i64 - 1) * catch_gif_sizing.GRID_GAP,
            )
        }
        crate::render::geometry::OutputFormat::Mp4 => {
            (geometry.content.width, geometry.content.height)
        }
        crate::render::geometry::OutputFormat::Png => unreachable!("PNG 不使用动画布局"),
    };

    AnimationLayout {
        canvas_width,
        canvas_height,
        playfield_scale,
        playfield_left,
        playfield_top,
        object_scale,
        pixels_per_ms,
        time_preempt: time_range,
        render_scale,
        frame_width: geometry.content.width,
        frame_height: geometry.content.height,
        content: crate::render::geometry::PixelRect {
            x: 0,
            y: 0,
            width: geometry.content.width,
            height: geometry.content.height,
        },
        playfield_background: match output_format {
            crate::render::geometry::OutputFormat::Mp4 => {
                catch_constants::mp4::style::PLAYFIELD_BACKGROUND
            }
            _ => catch_constants::gif::style::PLAYFIELD_BACKGROUND,
        },
        judgement_line_color:
            crate::render::cpu::modes::catch::constants::ANIMATION_JUDGEMENT_LINE_COLOR,
        hidden_kiai: None,
        kiai: None,
    }
}

/// MP4 物件层布局：帧尺寸 = 视频画布，playfield 与内容框按 [`video_canvas`] 居中。
///
/// 物件层与最终画布同尺寸后，水果只会被视频边界裁剪，不会再被内容框切掉一半；
/// `playfield_scale` 与物件直径完全沿用内容框布局，因此分辨率与物件大小都不变。
pub fn build_video_animation_layout(
    circle_size: f64,
    approach_rate: f64,
    output_format: crate::render::geometry::OutputFormat,
) -> AnimationLayout {
    let layout = build_animation_layout(circle_size, approach_rate, output_format);
    let geometry = crate::render::geometry::catch_geometry(output_format);
    let canvas = crate::render::geometry::video_canvas(geometry.content);
    AnimationLayout {
        canvas_width: canvas.width as i64,
        canvas_height: canvas.height as i64,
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

/// 第 segment_index 段在画布上的左上角。
pub fn frame_origin(segment_index: usize, layout: &AnimationLayout) -> (i64, i64) {
    let catch_gif_sizing = catch_constants::gif::sizing();
    let row_index = segment_index as i64
        / crate::config::current()
            .render
            .catch
            .gif
            .structure
            .IMAGES_PER_ROW as i64;
    let col_index = segment_index as i64
        % crate::config::current()
            .render
            .catch
            .gif
            .structure
            .IMAGES_PER_ROW as i64;
    let unit_width =
        layout.frame_width + catch_gif_sizing.INFO_MARGIN_LEFT + catch_gif_sizing.INFO_MARGIN_RIGHT;
    let info_bottom = if catch_constants::gif::style::SHOW_TIME_LABEL {
        catch_gif_sizing.INFO_MARGIN_BOTTOM
    } else {
        0
    };
    let unit_height = layout.frame_height + catch_gif_sizing.INFO_MARGIN_TOP + info_bottom;
    let x = catch_gif_sizing.PAGE_MARGIN_LEFT
        + catch_gif_sizing.INFO_MARGIN_LEFT
        + col_index * (unit_width + catch_gif_sizing.GRID_GAP);
    let y = catch_gif_sizing.PAGE_MARGIN_TOP
        + catch_gif_sizing.INFO_MARGIN_TOP
        + row_index * (unit_height + catch_gif_sizing.GRID_GAP);
    (x, y)
}

// ─── 对外接口 ───

pub fn prepare_catch_gif_frames(
    beatmap: &Beatmap,
    mods: Option<&ModSettings>,
    options: GifRenderOptions,
    fps: Option<u32>,
    deadline: &RequestDeadline,
) -> Result<AnimationFrames> {
    prepare_catch_gif_frames_with_skin(beatmap, mods, options, fps, deadline, None)
}

pub fn prepare_catch_gif_frames_with_skin(
    beatmap: &Beatmap,
    mods: Option<&ModSettings>,
    options: GifRenderOptions,
    fps: Option<u32>,
    deadline: &RequestDeadline,
    skin: Option<std::sync::Arc<crate::skin::Skin>>,
) -> Result<AnimationFrames> {
    deadline.check()?;
    let (times_ms, duration_seconds, time_axis) = options.into_parts();
    prepare_catch_segment_gif_frames(
        beatmap,
        mods,
        times_ms,
        duration_seconds,
        time_axis,
        fps,
        deadline,
        skin,
    )
}

#[allow(clippy::too_many_arguments)]
fn prepare_catch_segment_gif_frames(
    beatmap: &Beatmap,
    mods: Option<&ModSettings>,
    times_ms: crate::domain::shared::time_selection::PreviewTimeSelection,
    duration_seconds: Option<f64>,
    time_axis: TimeAxis,
    fps: Option<u32>,
    deadline: &RequestDeadline,
    skin: Option<std::sync::Arc<crate::skin::Skin>>,
) -> Result<AnimationFrames> {
    deadline.check()?;
    let hit_objects = match beatmap.hit_objects.as_catch() {
        Some(v) if !v.is_empty() => v,
        _ => return Err(PreviewError::render("catch beatmap has no hit objects")),
    };

    let difficulty = effective_difficulty(beatmap, mods);
    let mut render_objects =
        build_catch_render_objects(beatmap, hit_objects, mods, &difficulty, false)?;
    let show_catcher = crate::config::current().render.catch.gif.style.SHOW_CATCHER;
    let catcher = (show_catcher || mods.is_some_and(|m| m.flashlight)).then(|| {
        std::sync::Arc::new(super::catcher::build_catcher_path(
            &render_objects,
            difficulty.cs,
        ))
    });
    let flashlight = mods.is_some_and(|mods| mods.flashlight).then(|| {
        CatchFlashlight::new(
            &render_objects,
            &beatmap.break_periods,
            catcher.as_ref().unwrap().clone(),
        )
    });
    let catcher = catcher
        .filter(|_| show_catcher)
        .map(|path| CatcherDisplay::new(&render_objects, path, difficulty.cs));

    let speed_multiplier = mods.map(|m| m.speed_multiplier).unwrap_or(1.0);
    let segment_duration_ms = duration_seconds
        .map(|seconds| seconds * 1000.0)
        .unwrap_or(crate::config::current().render.catch.gif.style.DURATION_MS);
    let gameplay_segment_duration = rhe(segment_duration_ms * speed_multiplier);
    let fps = fps
        .map(f64::from)
        .unwrap_or(crate::config::current().render.catch.gif.style.FPS);
    let spans: Vec<(i64, i64)> = hit_objects
        .iter()
        .map(|h| (h.start_time, h.end_time))
        .collect();
    let segment_timings = times_ms.choose(
        beatmap,
        spans,
        (crate::config::current()
            .render
            .catch
            .gif
            .structure
            .ROW_COUNT
            * crate::config::current()
                .render
                .catch
                .gif
                .structure
                .IMAGES_PER_ROW) as usize,
        gameplay_segment_duration,
    )?;

    let layout = build_animation_layout(
        difficulty.cs,
        difficulty.ar,
        crate::render::geometry::OutputFormat::Gif,
    )
    .with_hidden_kiai(beatmap, mods);
    let frame_count = rhe(segment_duration_ms * fps / 1000.0).max(1) as usize;

    let segment_snapshot_times: Vec<Vec<i64>> = segment_timings
        .iter()
        .map(|timing| {
            (0..frame_count)
                .map(|frame_index| {
                    timing.start_time + rhe(frame_index as f64 * 1000.0 * speed_multiplier / fps)
                })
                .collect()
        })
        .collect();

    // 按开始时间降序排序，先画晚出现的对象，后画早出现的（早的盖在上层）
    render_objects.sort_by_key(|o| std::cmp::Reverse(o.start_time));
    // 各段按时间二分裁剪可见窗口，避免每帧全量遍历
    let start_times: Vec<i64> = render_objects.iter().map(|o| o.start_time).collect();

    let render = move |frame_index: usize| -> Img {
        let mut canvas = Img::new(
            layout.canvas_width as u32,
            layout.canvas_height as u32,
            catch_constants::gif::style::PLAYFIELD_BACKGROUND,
        );
        for (segment_index, segment_timing) in segment_timings.iter().enumerate() {
            let snapshot_time = segment_snapshot_times[segment_index][frame_index];
            let (frame_x, frame_y) = frame_origin(segment_index, &layout);
            let mut frame = render_animation_frame_with_skin(
                &render_objects,
                &start_times,
                snapshot_time,
                &layout,
                None,
                catcher.as_ref(),
                skin.as_ref(),
            );
            if let Some(flashlight) = &flashlight {
                flashlight.at(snapshot_time, &layout).apply(
                    &mut frame,
                    crate::render::geometry::PixelRect {
                        x: 0,
                        y: 0,
                        width: layout.frame_width,
                        height: layout.frame_height,
                    },
                );
            }
            canvas.alpha_composite(&frame, frame_x, frame_y);
            if catch_constants::gif::style::SHOW_TIME_LABEL {
                draw_gif_time_label(
                    &mut canvas,
                    segment_timing.start_time,
                    gameplay_segment_duration,
                    frame_x,
                    frame_y,
                    segment_timing.is_preview,
                    time_axis,
                    &layout,
                );
            }
        }
        canvas
    };

    Ok(AnimationFrames::with_frame_rate(frame_count, fps, render))
}

/// 渲染单段单帧：背景、判定线、接取效果、下落物件，最后叠加接盘主体。
pub fn render_animation_frame(
    render_objects: &[RenderObject],
    start_times_desc: &[i64],
    snapshot_time: i64,
    layout: &AnimationLayout,
    background: Option<&Img>,
    catcher: Option<&CatcherDisplay>,
) -> Img {
    render_animation_frame_with_skin(
        render_objects,
        start_times_desc,
        snapshot_time,
        layout,
        background,
        catcher,
        None,
    )
}

pub fn render_animation_frame_with_skin(
    render_objects: &[RenderObject],
    start_times_desc: &[i64],
    snapshot_time: i64,
    layout: &AnimationLayout,
    background: Option<&Img>,
    catcher: Option<&CatcherDisplay>,
    skin: Option<&std::sync::Arc<crate::skin::Skin>>,
) -> Img {
    let mut frame = render_object_frame_with_skin(
        render_objects,
        start_times_desc,
        snapshot_time,
        layout,
        background,
        catcher,
        skin.map(std::sync::Arc::as_ref),
    );
    if let Some(catcher) = catcher {
        catcher.draw_catcher_cpu_with_skin(&mut frame, snapshot_time, layout, skin);
    }
    frame
}

/// 物件层暂不绘制接盘主体，供回放插入漏接物件后再统一合成前景。
pub(crate) fn render_object_frame_with_skin(
    render_objects: &[RenderObject],
    start_times_desc: &[i64],
    snapshot_time: i64,
    layout: &AnimationLayout,
    background: Option<&Img>,
    catcher: Option<&CatcherDisplay>,
    skin: Option<&crate::skin::Skin>,
) -> Img {
    let mut frame = match background {
        Some(background) => background.clone(),
        None => {
            // 视频物件层的帧是最终画布，底色只填内容框：内容框之外的补边仍由
            // 合成阶段用画布底色处理，水果则可以溢出到画布边缘而不被切掉。
            let mut frame = Img::new(
                layout.frame_width as u32,
                layout.frame_height as u32,
                [0, 0, 0, 0],
            );
            let content = layout.content;
            frame.fill_rect_size(
                content.x,
                content.y,
                content.width,
                content.height,
                layout.playfield_background,
            );
            frame
        }
    };

    let playfield_left = layout.playfield_left;
    let playfield_right = playfield_left
        + crate::render::cpu::modes::catch::constants::PLAYFIELD_WIDTH * layout.playfield_scale;
    // playfield 区域底色
    if background.is_none() {
        frame.set_rect_size(
            rhe(playfield_left),
            layout.content.y,
            rhe(playfield_right) - rhe(playfield_left),
            layout.content.height,
            layout.playfield_background,
        );
    }

    // 判定线（接手所在高度）；使用皮肤接盘时不绘制程序化水平线
    let has_catcher_skin = catcher.is_some()
        && skin.is_some_and(|skin| {
            skin.catch.catcher_idle.is_some()
                || skin.catch.catcher_fail.is_some()
                || skin.catch.catcher_kiai.is_some()
        });
    let judgement_y = layout.playfield_top
        + crate::render::cpu::modes::catch::constants::STABLE_CATCHER_Y * layout.playfield_scale;
    if !has_catcher_skin {
        let judgement_y_px = rhe(judgement_y);
        let line_height = crate::render::geometry::scale_stroke_px(2.0, layout.render_scale);
        frame.set_rect_size(
            rhe(playfield_left),
            judgement_y_px,
            rhe(playfield_right) - rhe(playfield_left),
            line_height,
            layout.judgement_line_color,
        );
    }

    if let Some(catcher) = catcher {
        catcher.draw_notes_cpu_with_skin(&mut frame, snapshot_time, layout, skin);
    }

    // 可见时间窗：对象在 [snapshot, snapshot + 下落时间窗 + 余量] 内才可能出现在帧中。
    // 下落时间窗按内容框高度计算，与画布补边无关。
    let fall_window_ms = (layout.content.height as f64 / layout.pixels_per_ms).ceil() as i64 + 2000;
    // start_times_desc 为降序；找到可见区间 [lo, hi)
    let lo = start_times_desc.partition_point(|&t| t > snapshot_time + fall_window_ms);
    let hi = start_times_desc.partition_point(|&t| t >= snapshot_time - 2000);

    let kiai_active = layout
        .hidden_kiai
        .as_ref()
        .is_some_and(|timeline| timeline.is_active_at(snapshot_time));
    for catch_object in &render_objects[lo..hi] {
        if catcher.is_some_and(|catcher| catcher.has_caught(catch_object, snapshot_time)) {
            continue;
        }
        draw_gif_object(
            &mut frame,
            catch_object,
            snapshot_time,
            judgement_y,
            layout,
            kiai_active,
            skin,
        );
    }

    frame
}

/// 绘制单个下落中的对象（超出帧范围的直接跳过）。
#[allow(clippy::too_many_arguments)]
fn draw_gif_object(
    frame: &mut Img,
    catch_object: &RenderObject,
    snapshot_time: i64,
    judgement_y: f64,
    layout: &AnimationLayout,
    kiai_active: bool,
    skin: Option<&crate::skin::Skin>,
) {
    let local_time = catch_object.start_time - snapshot_time;
    let center_x = layout.playfield_left + catch_object.x * layout.playfield_scale;
    let center_y = judgement_y - local_time as f64 * layout.pixels_per_ms;
    let diameter = object_diameter(
        layout.object_scale,
        layout.playfield_scale,
        catch_object.scale_factor,
    );

    if center_y + diameter / 2.0 < 0.0 || center_y - diameter / 2.0 > judgement_y {
        return;
    }

    let alpha = object_alpha(
        catch_object,
        snapshot_time,
        layout.time_preempt,
        kiai_active,
    );
    if let Some(skin) = skin {
        if super::drawing::draw_catch_object_skin(
            skin,
            catch_object,
            [center_x, center_y],
            diameter,
            alpha,
            |sprite, spec| crate::render::skin::draw_cpu(frame, sprite, spec, None),
        ) {
            return;
        }
    }

    draw_catch_object_with_alpha(frame, catch_object, center_x, center_y, diameter, alpha);
}

/// 对齐 CatchModHidden：剩余提前时间从 60% 到 44% 时线性淡出。
/// https://github.com/ppy/osu/blob/master/osu.Game.Rulesets.Catch/Mods/CatchModHidden.cs
pub(crate) fn object_alpha(
    object: &RenderObject,
    snapshot_time: i64,
    time_preempt: f64,
    kiai_active: bool,
) -> u8 {
    if !object.hidden {
        return 255;
    }
    if time_preempt <= 0.0 {
        return 0;
    }
    let remaining = (object.start_time as f64 - snapshot_time as f64) / time_preempt;
    let hidden_alpha = (((remaining - 0.44) / (0.6 - 0.44)).clamp(0.0, 1.0) * 255.0).round() as u8;
    // Kiai 中以固定约 30% 不透明度近似淡淡的水果轮廓。
    // 这是圆形预览样式的亮度选择，不是 stable 皮肤 lighting 的精确参数。
    const KIAI_OUTLINE_ALPHA: u8 = 77;
    if kiai_active {
        hidden_alpha.max(KIAI_OUTLINE_ALPHA)
    } else {
        hidden_alpha
    }
}

#[allow(clippy::too_many_arguments)]
pub fn draw_gif_time_label(
    canvas: &mut Img,
    start_time: i64,
    duration_ms: i64,
    frame_x: i64,
    frame_y: i64,
    is_preview: bool,
    time_axis: TimeAxis,
    layout: &AnimationLayout,
) {
    let catch_gif_sizing = catch_constants::gif::sizing();
    let label = format!(
        "{} - {}",
        crate::render::text::format_mmss_floor(time_axis.to_display(start_time)),
        crate::render::text::format_mmss_floor(time_axis.to_display(start_time + duration_ms))
    );
    let color = if is_preview {
        catch_constants::gif::style::PREVIEW_TIME_LABEL_COLOR
    } else {
        catch_constants::gif::style::TIME_LABEL_COLOR
    };
    let note_color = if is_preview {
        catch_constants::gif::style::PREVIEW_TIME_LABEL_COLOR
    } else {
        catch_constants::gif::style::TIME_LABEL_NOTE_COLOR
    };
    let (label_w, label_h) = text_size(&label, catch_gif_sizing.TIME_LABEL_FONT_SIZE);
    let x = frame_x + (layout.frame_width - label_w as i64) / 2;
    let y = frame_y + layout.frame_height + catch_gif_sizing.TIME_LABEL_TOP_GAP;
    draw_text(
        canvas,
        x,
        y,
        &label,
        catch_gif_sizing.TIME_LABEL_FONT_SIZE,
        color,
    );

    if is_preview {
        let note = "Preview Time";
        let (note_w, _) = text_size(note, catch_gif_sizing.TIME_LABEL_NOTE_FONT_SIZE);
        let note_x = frame_x + (layout.frame_width - note_w as i64) / 2;
        draw_text(
            canvas,
            note_x,
            y + label_h as i64 + catch_gif_sizing.TIME_LABEL_NOTE_TOP_GAP,
            note,
            catch_gif_sizing.TIME_LABEL_NOTE_FONT_SIZE,
            note_color,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::cpu::modes::catch::drawing::object_diameter;
    use crate::render::cpu::modes::catch::objects::{ObjType, RenderObject};

    #[test]
    fn plate_covers_falling_notes_and_caught_notes_stay_above_it_on_cpu_and_gpu() {
        use super::super::catcher::build_catcher_path;
        use super::super::objects::build_fruit_object;
        use crate::render::{
            geometry::OutputFormat,
            scene::{DrawCommand, FrameSceneBuilder},
        };
        use std::sync::Arc;

        let mut config = crate::config::CoreConfig::default();
        config.render.catch.gif.SCALE = 0.75;
        config.render.catch.mp4.SCALE = 1.25;
        crate::config::with_config(Arc::new(config), || {
            let mut objects = [
                build_fruit_object(256.0, 1100, [40, 150, 220], None),
                build_fruit_object(256.0, 1000, [40, 150, 220], None),
            ];
            objects[1].event_time = Some(1000.5);
            objects[1].hyper_dash = true;
            let catcher =
                CatcherDisplay::new(&objects, Arc::new(build_catcher_path(&objects, 5.0)), 5.0);
            for format in [OutputFormat::Gif, OutputFormat::Mp4] {
                let layout = if format == OutputFormat::Gif {
                    build_animation_layout(5.0, 5.0, format)
                } else {
                    build_video_animation_layout(5.0, 5.0, format)
                };
                let background = Img::new(
                    layout.frame_width as u32,
                    layout.frame_height as u32,
                    [10, 20, 30, 255],
                );
                let center_x = layout.playfield_left + 256.0 * layout.playfield_scale;
                let judgement_y = layout.playfield_top
                    + catch_constants::STABLE_CATCHER_Y * layout.playfield_scale;
                let full_radius =
                    object_diameter(layout.object_scale, layout.playfield_scale, 1.0) as f32 / 2.0;
                for time in [999, 1000, 1001, 1050, 1100, 1150, 1050] {
                    let image = render_animation_frame(
                        &objects,
                        &[1100, 1000],
                        time,
                        &layout,
                        Some(&background),
                        Some(&catcher),
                    );
                    assert_eq!(
                        image.get(center_x.round() as u32, judgement_y.round() as u32),
                        [0xff, 0xa7, 0x86, 255],
                    );
                    let mut scene = FrameSceneBuilder::new(image.w, image.h, time);
                    crate::render::wgpu::modes::catch::draw_scene(
                        &mut scene,
                        &objects,
                        &[1100, 1000],
                        time,
                        &layout,
                        None,
                        Some(&catcher),
                    );
                    let scene = scene.finish();
                    assert!(scene.commands[scene.commands.len() - 5..]
                        .iter()
                        .all(|command| { matches!(command, DrawCommand::Rectangle { .. }) }));
                    let mut clipped = false;
                    let mut falling = 0;
                    let mut caught = 0;
                    for command in scene.commands.iter() {
                        match command {
                            DrawCommand::PushClip(rect) => {
                                assert_eq!(rect.height, judgement_y.round() as f32);
                                assert!(!clipped);
                                clipped = true;
                            }
                            DrawCommand::PopClip => {
                                assert!(clipped);
                                clipped = false;
                            }
                            DrawCommand::Circle { radius, .. } if *radius == full_radius => {
                                assert!(!clipped);
                                falling += 1;
                            }
                            DrawCommand::Circle { radius, .. } => {
                                assert_eq!(*radius, full_radius * 0.5);
                                assert!(clipped);
                                caught += 1;
                            }
                            _ => (),
                        }
                    }
                    assert!(!clipped);
                    let expected_caught = usize::from(time >= 1001) + usize::from(time >= 1100);
                    assert_eq!((caught, falling), (expected_caught, 2 - expected_caught));
                    if time >= 1100 {
                        let below_plate = (judgement_y
                            + catch_constants::CATCHER_PLATE_HEIGHT
                                * layout.object_scale.abs()
                                * layout.playfield_scale)
                            .ceil() as u32
                            + 2;
                        for y in below_plate..below_plate + full_radius.ceil() as u32 {
                            for x in 0..image.w {
                                assert_eq!(image.get(x, y), background.get(x, y));
                            }
                        }
                    }
                }
            }
        });
    }

    #[test]
    fn hidden_opacity_uses_preempt_fraction_for_every_object_kind() {
        let mut object =
            super::super::objects::build_fruit_object(256.0, 10_000, [30, 120, 220], None);
        object.hidden = true;
        for kind in [
            ObjType::Fruit,
            ObjType::Droplet,
            ObjType::TinyDroplet,
            ObjType::Banana,
        ] {
            object.object_type = kind;
            for preempt in [450.0, 1200.0, 1800.0] {
                for (remaining, expected) in
                    [(0.8, 255), (0.6, 255), (0.52, 128), (0.44, 0), (0.2, 0)]
                {
                    let snapshot = object.start_time - rhe(preempt * remaining);
                    assert_eq!(object_alpha(&object, snapshot, preempt, false), expected);
                }
            }
        }
        object.hidden = false;
        assert_eq!(object_alpha(&object, object.start_time, 1200.0, false), 255);
    }

    #[test]
    fn gif_catcher_uses_its_own_config_and_output_scale() {
        let beatmap = crate::parse_beatmap_bytes(
            b"osu file format v14\n[General]\nMode:2\n[Difficulty]\nCircleSize:5\nApproachRate:5\n[TimingPoints]\n0,500,4,1,0,100,1,0\n[HitObjects]\n256,192,1000,1,0\n",
        ).unwrap();
        for scale in [0.75, 1.25] {
            let mut frames = Vec::new();
            for enabled in [false, true] {
                let mut config = crate::config::CoreConfig::default();
                config.render.catch.gif.SCALE = scale;
                config.render.catch.gif.structure.ROW_COUNT = 1;
                config.render.catch.gif.structure.IMAGES_PER_ROW = 1;
                config.render.catch.gif.style.SHOW_CATCHER = enabled;
                config.render.catch.mp4.style.SHOW_CATCHER = !enabled;
                let animation = crate::config::with_config(std::sync::Arc::new(config), || {
                    prepare_catch_gif_frames(
                        &beatmap,
                        None,
                        GifRenderOptions::Segments {
                            times_ms: Some(vec![1000]),
                            duration_seconds: Some(0.1),
                            time_axis: TimeAxis::new(0),
                        },
                        Some(10),
                        &RequestDeadline::new(
                            std::time::Instant::now(),
                            "gif",
                            std::time::Duration::from_secs(30),
                        ),
                    )
                    .unwrap()
                });
                frames.push(animation.render(0));
            }
            assert_eq!((frames[0].w, frames[0].h), (frames[1].w, frames[1].h));
            assert_ne!(frames[0].data, frames[1].data);
        }
    }

    #[test]
    fn hidden_gif_frames_fade_fruit_before_the_judgement_line() {
        let beatmap = crate::parse_beatmap_bytes(
            b"osu file format v14\n[General]\nMode:2\n\
              [Difficulty]\nCircleSize:5\nApproachRate:5\n\
              [TimingPoints]\n0,500,4,1,0,100,1,0\n\
              [HitObjects]\n256,192,1000,1,0,0:0:0:0:\n",
        )
        .unwrap();
        let deadline = RequestDeadline::new(
            std::time::Instant::now(),
            "gif",
            std::time::Duration::from_secs(30),
        );
        let options = GifRenderOptions::Segments {
            times_ms: Some(vec![400]),
            duration_seconds: Some(0.5),
            time_axis: TimeAxis::new(0),
        };
        let normal =
            prepare_catch_gif_frames(&beatmap, None, options.clone(), Some(20), &deadline).unwrap();
        let mods = ModSettings {
            hidden: true,
            ..ModSettings::new()
        };
        let hidden =
            prepare_catch_gif_frames(&beatmap, Some(&mods), options, Some(20), &deadline).unwrap();
        assert!(normal.render(0).data != hidden.render(0).data);

        let layout = build_animation_layout(5.0, 5.0, crate::render::geometry::OutputFormat::Gif);
        let (origin_x, origin_y) = frame_origin(0, &layout);
        let x =
            rhe(origin_x as f64 + layout.playfield_left + 256.0 * layout.playfield_scale) as u32;
        let y = rhe(origin_y as f64
            + layout.playfield_top
            + super::super::constants::STABLE_CATCHER_Y * layout.playfield_scale
            - 500.0 * layout.pixels_per_ms) as u32;
        assert_ne!(normal.render(2).get(x, y), layout.playfield_background);
        assert_eq!(hidden.render(2).get(x, y), layout.playfield_background);
    }

    #[test]
    fn hidden_kiai_fruit_does_not_blink_while_falling() {
        let mut config = crate::config::CoreConfig::default();
        config.render.catch.gif.structure.ROW_COUNT = 1;
        config.render.catch.gif.structure.IMAGES_PER_ROW = 1;

        crate::config::with_config(std::sync::Arc::new(config), || {
            let beatmap = crate::parse_beatmap_bytes(
                b"osu file format v14\n[General]\nMode:2\n[Difficulty]\nCircleSize:5\nApproachRate:5\n[TimingPoints]\n0,500,4,1,0,100,1,1\n[HitObjects]\n256,192,3000,1,0,0:0:0:0:\n",
            ).unwrap();
            let mods = ModSettings {
                hidden: true,
                ..ModSettings::new()
            };
            let frames = prepare_catch_gif_frames(
                &beatmap,
                Some(&mods),
                GifRenderOptions::Segments {
                    times_ms: Some(vec![2500]),
                    duration_seconds: Some(0.4),
                    time_axis: TimeAxis::new(0),
                },
                Some(20),
                &RequestDeadline::new(
                    std::time::Instant::now(),
                    "gif",
                    std::time::Duration::from_secs(30),
                ),
            )
            .unwrap();
            let layout =
                build_animation_layout(5.0, 5.0, crate::render::geometry::OutputFormat::Gif);
            let (origin_x, origin_y) = frame_origin(0, &layout);
            let x = rhe(origin_x as f64 + layout.playfield_left + 256.0 * layout.playfield_scale)
                as u32;
            let center_at = |index: usize| {
                let time = 2500 + index as i64 * 50;
                let y = rhe(origin_y as f64
                    + layout.playfield_top
                    + super::super::constants::STABLE_CATCHER_Y * layout.playfield_scale
                    - (3000 - time) as f64 * layout.pixels_per_ms) as u32;
                frames.render(index).get(x, y)
            };
            let initial = center_at(0);
            assert_ne!(
                initial, layout.playfield_background,
                "Kiai 中保留淡淡的水果轮廓"
            );
            for index in 1..frames.frame_count() {
                assert_eq!(
                    center_at(index),
                    initial,
                    "已淡出的同一水果不能按 BPM 忽明忽暗，frame={index}"
                );
            }
        });
    }

    #[test]
    fn hidden_kiai_reveals_a_faint_fruit_and_stops_at_the_effect_boundary() {
        let mut config = crate::config::CoreConfig::default();
        config.render.catch.gif.structure.ROW_COUNT = 1;
        config.render.catch.gif.structure.IMAGES_PER_ROW = 1;

        crate::config::with_config(std::sync::Arc::new(config), || {
            let beatmap = crate::parse_beatmap_bytes(
            b"osu file format v14\n[General]\nMode:2\n\
              [Difficulty]\nCircleSize:5\nApproachRate:5\n\
              [TimingPoints]\n0,500,4,1,0,100,1,0\n750,-100,4,1,0,100,0,1\n1300,-100,4,1,0,100,0,0\n\
              [HitObjects]\n128,192,1000,1,0,0:0:0:0:\n256,192,1500,1,0,0:0:0:0:\n384,192,2500,1,0,0:0:0:0:\n",
        ).unwrap();
            let mut without_kiai = beatmap.clone();
            for point in &mut without_kiai.timing_points {
                point.kiai_mode = false;
            }
            let deadline = RequestDeadline::new(
                std::time::Instant::now(),
                "gif",
                std::time::Duration::from_secs(30),
            );
            let mods = ModSettings {
                hidden: true,
                ..ModSettings::new()
            };
            let prepare = |map: &Beatmap| {
                prepare_catch_gif_frames(
                    map,
                    Some(&mods),
                    GifRenderOptions::Segments {
                        times_ms: Some(vec![1000]),
                        duration_seconds: Some(1.0),
                        time_axis: TimeAxis::new(0),
                    },
                    Some(20),
                    &deadline,
                )
                .unwrap()
            };
            let hidden = prepare(&without_kiai);
            let kiai = prepare(&beatmap);
            let layout =
                build_animation_layout(5.0, 5.0, crate::render::geometry::OutputFormat::Gif);
            let (origin_x, origin_y) = frame_origin(0, &layout);
            let x = rhe(origin_x as f64 + layout.playfield_left + 256.0 * layout.playfield_scale)
                as u32;
            let y = rhe(origin_y as f64
                + layout.playfield_top
                + super::super::constants::STABLE_CATCHER_Y * layout.playfield_scale
                - 500.0 * layout.pixels_per_ms) as u32;
            let normal = prepare_catch_gif_frames(
                &beatmap,
                None,
                GifRenderOptions::Segments {
                    times_ms: Some(vec![1000]),
                    duration_seconds: Some(1.0),
                    time_axis: TimeAxis::new(0),
                },
                Some(20),
                &deadline,
            )
            .unwrap();
            assert_eq!(hidden.render(0).get(x, y), layout.playfield_background);
            let ghost = kiai.render(0).get(x, y);
            assert_ne!(
                ghost, layout.playfield_background,
                "Kiai 中已淡出的水果应保留淡淡的轮廓"
            );
            assert_ne!(
                ghost,
                normal.render(0).get(x, y),
                "Kiai 轮廓不能取消 HD 淡出"
            );
            assert!(
                kiai.render(6).data == hidden.render(6).data,
                "Kiai 关闭后应恢复普通 HD"
            );
            let first = kiai.render(0);
            kiai.render(10);
            assert!(
                first.data == kiai.render(0).data,
                "乱序出帧不能改变 Kiai 轮廓"
            );
            // 标签使用输出时间，倍速下只比较游玩区域。
            let playfield = |image: Img| {
                image
                    .crop(
                        origin_x as u32,
                        origin_y as u32,
                        (origin_x + layout.frame_width) as u32,
                        (origin_y + layout.frame_height) as u32,
                    )
                    .data
            };
            for (speed, rate_index, normal_index) in [(1.5, 2, 3), (0.75, 4, 3)] {
                let rate = ModSettings {
                    hidden: true,
                    speed_multiplier: speed,
                    ..ModSettings::new()
                };
                let frames = prepare_catch_gif_frames(
                    &beatmap,
                    Some(&rate),
                    GifRenderOptions::Segments {
                        times_ms: Some(vec![1000]),
                        duration_seconds: Some(1.0),
                        time_axis: TimeAxis::new(0),
                    },
                    Some(20),
                    &deadline,
                )
                .unwrap();
                assert!(
                    playfield(frames.render(rate_index)) == playfield(kiai.render(normal_index)),
                    "倍速不能改变同一谱面时刻的 Kiai 轮廓"
                );
            }
        });
    }

    #[test]
    fn video_layout_centers_content_box_without_resizing_fruit() {
        for scale in [1.0_f64, 2.0] {
            let mut custom = crate::config::CoreConfig::default();
            custom.render.catch.mp4.SCALE = scale;
            crate::config::with_config(std::sync::Arc::new(custom), || {
                let content =
                    build_animation_layout(4.0, 5.0, crate::render::geometry::OutputFormat::Mp4);
                let video = build_video_animation_layout(
                    4.0,
                    5.0,
                    crate::render::geometry::OutputFormat::Mp4,
                );
                let geometry = crate::render::geometry::catch_geometry(
                    crate::render::geometry::OutputFormat::Mp4,
                );
                let canvas = crate::render::geometry::video_canvas(geometry.content);
                assert_eq!(
                    (video.frame_width, video.frame_height),
                    (canvas.width as i64, canvas.height as i64)
                );
                assert_eq!(
                    (video.content.x, video.content.y),
                    (canvas.origin_x, canvas.origin_y)
                );
                assert_eq!(
                    (video.content.width, video.content.height),
                    (content.frame_width, content.frame_height)
                );
                assert_eq!(
                    video.playfield_left,
                    content.playfield_left + canvas.origin_x as f64
                );
                assert_eq!(
                    video.playfield_top,
                    content.playfield_top + canvas.origin_y as f64
                );
                // 缩放与物件尺寸都不随画布变化。
                assert_eq!(video.playfield_scale, content.playfield_scale);
                assert_eq!(video.object_scale, content.object_scale);
                assert_eq!(video.pixels_per_ms, content.pixels_per_ms);
                assert_eq!(
                    object_diameter(video.object_scale, video.playfield_scale, 1.0),
                    object_diameter(content.object_scale, content.playfield_scale, 1.0)
                );
                assert_ne!(video.frame_width, content.frame_width);
            });
        }
    }

    #[test]
    fn video_layout_allows_fruit_beyond_content_box() {
        let layout =
            build_video_animation_layout(4.0, 5.0, crate::render::geometry::OutputFormat::Mp4);
        let start_time = 5_000;
        let objects = vec![RenderObject {
            source_id: 0,
            object_type: ObjType::Fruit,
            x: 0.0,
            start_time,
            color: [255, 0, 128],
            scale_factor: 1.0,
            event_time: None,
            hyper_dash: true,
            last_in_combo: false,
            hidden: false,
            edge: false,
            banana_shower_id: None,
            banana_route_x: None,
        }];
        let frame =
            render_animation_frame(&objects, &[start_time], start_time, &layout, None, None);

        let centre_x = layout.playfield_left;
        let radius = object_diameter(layout.object_scale, layout.playfield_scale, 1.0) / 2.0;
        let hyper_dash_outer = radius * 1.6;
        assert!(
            centre_x - hyper_dash_outer < layout.content.x as f64,
            "测试前提：hyperdash 外环必须越过内容框"
        );
        let judge_y = layout.playfield_top
            + crate::render::cpu::modes::catch::constants::STABLE_CATCHER_Y
                * layout.playfield_scale;
        let mut painted_left_of_content = false;
        for x in (layout.content.x - 30)..layout.content.x {
            for y in (judge_y.round() as i64 - 12)..=(judge_y.round() as i64 + 12) {
                if x >= 0 && y >= 0 && frame.get(x as u32, y as u32)[3] > 0 {
                    painted_left_of_content = true;
                }
            }
        }
        assert!(
            painted_left_of_content,
            "内容框左侧仍应画出水果外环（此前会被内容框裁掉一半）"
        );
        // 补边本身保持透明，让合成阶段的画布底色透出来。
        assert_eq!(frame.get(0, 0)[3], 0);
    }
}

//! Standard 打击圈和滑条头的命中时间轴、皮肤分层与光效。

use super::appearance::{rgba, ArgonCircle};
use crate::render::canvas::Img;
use crate::render::cpu::modes::standard::{
    alpha,
    constants::ARGON_BORDER_RATIO,
    context::{stacked_position, to_frame_point, RenderContext, RenderSettings},
    slider::{alpha_to_byte, SliderRenderData},
};
use crate::render::shared::draw::OverlayCanvas;
use crate::render::skin::centered;
use crate::skin::{Skin, SkinSprite, SkinVersion};
use std::sync::{Arc, LazyLock};

pub(crate) const CIRCLE_BASE_DIAMETER: f32 = 128.0;
const ARGON_MS: i64 = 800;
const SHORT_MS: i64 = 60;
const LEGACY_MS: i64 = 240;
pub(crate) const LIGHTING_MS: i64 = 1400;

pub(crate) fn circle_scale(context: &RenderContext) -> f32 {
    context.frame_circle_diameter as f32 / CIRCLE_BASE_DIAMETER
}

pub(crate) fn scaled_size(sprite: &SkinSprite, scale: f32) -> [f32; 2] {
    sprite.logical_size().map(|v| v * scale)
}

impl RenderSettings {
    fn argon_duration(&self) -> i64 {
        if self.hit_lighting {
            ARGON_MS
        } else {
            640
        }
    }

    pub(crate) fn head_lifetime(&self, slider: bool, skin: Option<&Skin>) -> i64 {
        if self.hit_lighting && !slider && skin.is_some_and(|s| s.standard.lighting.is_some()) {
            LIGHTING_MS
        } else if self.hit_lighting && circle_base(skin, slider).is_none() {
            ARGON_MS
        } else if !self.hit_animations {
            SHORT_MS
        } else if circle_base(skin, slider).is_some() {
            LEGACY_MS
        } else {
            self.argon_duration()
        }
    }

    // 实时预览允许中途更换皮肤，裁剪上界要包含独立的 Legacy 判定光效。
    pub(crate) fn max_head_lifetime(&self, slider: bool) -> i64 {
        if self.hit_lighting && !slider {
            LIGHTING_MS
        } else {
            self.head_lifetime(slider, None)
        }
    }
}

fn circle_base(skin: Option<&Skin>, slider: bool) -> Option<&SkinSprite> {
    let std = &skin?.standard;
    if slider {
        std.slider_start_circle.as_ref()
    } else {
        std.hit_circle.as_ref()
    }
}

#[derive(Clone, Copy)]
pub(crate) struct HeadState {
    pub opacity: f64,
    // 只有成功命中才启动皮肤动画，回放保留判定的小数毫秒。
    pub hit_age: Option<f64>,
}

impl HeadState {
    pub fn preview(start: i64, time: i64, settings: &RenderSettings) -> Self {
        let opacity = if settings.hidden && !settings.hidden_only_approach && !settings.traceable {
            alpha::hidden_object_alpha(start, start, time, settings)
        } else {
            alpha::normal_object_alpha(start, time.max(start), time, settings)
        };
        Self {
            opacity,
            hit_age: (time >= start).then_some(time as f64 - start as f64),
        }
    }
}

fn progress(age: f64, duration: f64) -> f64 {
    (age / duration).clamp(0.0, 1.0)
}

fn fade_out(age: f64, duration: i64) -> f64 {
    (1.0 - progress(age, duration as f64)).powi(2)
}

struct Layers {
    opacity: f64,
    scale: f32,
    digit_opacity: f64,
    digit_scale: f32,
    argon_age: Option<f64>,
}

impl Layers {
    fn still(opacity: f64) -> Self {
        Self {
            opacity,
            scale: 1.0,
            digit_opacity: opacity,
            digit_scale: 1.0,
            argon_age: None,
        }
    }

    fn hit(age: f64, settings: &RenderSettings, legacy: Option<SkinVersion>) -> Self {
        if !settings.hit_animations {
            return Self::still(fade_out(age, SHORT_MS));
        }
        let Some(version) = legacy else {
            let mut layers = Self::still(fade_out(age, settings.argon_duration()));
            layers.digit_opacity *= 1.0 - progress(age, 75.0);
            layers.argon_age = Some(age);
            return layers;
        };
        let opacity = 1.0 - progress(age, LEGACY_MS as f64);
        let scale = 1.0 + 0.4 * (1.0 - opacity * opacity) as f32;
        let (digit_opacity, digit_scale) = if version > SkinVersion::V1 {
            (1.0 - progress(age, LEGACY_MS as f64 / 4.0), 1.0)
        } else {
            (opacity, scale)
        };
        Self {
            opacity,
            scale,
            digit_opacity,
            digit_scale,
            argon_age: None,
        }
    }
}

/// 静态底图与内置数字各自复用后端的位图缓存或几何命令。
pub(crate) enum DefaultLayer {
    Base,
    Number { scale: f32 },
}

// Legacy 闪光属于判定层。先画完所有闪光，避免较早的判定盖住正在接近的物件。
pub(crate) fn draw_preview_lighting(
    canvas: &mut impl OverlayCanvas,
    context: &RenderContext,
    skin: Option<&Skin>,
    visible: &[usize],
    time: i64,
    mut slider_data: impl FnMut(usize) -> Arc<SliderRenderData>,
) {
    if !context.settings.hit_lighting || skin.is_none_or(|s| s.standard.lighting.is_none()) {
        return;
    }
    for &id in visible {
        let object = &context.hit_objects[id];
        let age = time - object.end_time;
        if !(0..LIGHTING_MS).contains(&age) {
            continue;
        }
        let center = if object.hit_type & 8 != 0 {
            to_frame_point(256.0, 192.0, &context.frame_layout)
        } else if object.hit_type & 2 != 0 && object.slider_repeats % 2 != 0 {
            let data = slider_data(id);
            data.timing_path
                .points
                .last()
                .copied()
                .unwrap_or(data.head_center)
        } else {
            let (x, y) = stacked_position(object, &context.settings);
            to_frame_point(x, y, &context.frame_layout)
        };
        draw_lighting(canvas, context, skin, id, center, age as f64);
    }
}

pub(crate) fn draw_lighting(
    canvas: &mut impl OverlayCanvas,
    context: &RenderContext,
    skin: Option<&Skin>,
    id: usize,
    center: (f64, f64),
    age: f64,
) {
    let Some(light) = skin.and_then(|s| s.standard.lighting.as_ref()) else {
        return;
    };
    let alpha = progress(age, 200.0) * (1.0 - progress(age - 400.0, 1000.0));
    let size = circle_scale(context) * (1.2 - 0.4 * fade_out(age, 600) as f32);
    let mut spec = centered([center.0 as f32, center.1 as f32], scaled_size(light, size));
    spec.color = rgba(
        context.combo_info[id].color_for_skin(skin),
        alpha_to_byte(alpha),
    );
    spec.additive = true;
    canvas.skin_sprite(light, spec);
}

pub(crate) fn draw<C: OverlayCanvas>(
    canvas: &mut C,
    context: &RenderContext,
    skin: Option<&Skin>,
    id: usize,
    center: (f64, f64),
    state: HeadState,
    mut fallback: impl FnMut(&mut C, DefaultLayer, f64),
) {
    if state.opacity <= 0.0 {
        return;
    }
    let slider = context.hit_objects[id].hit_type & 2 != 0;
    let combo = context.combo_info[id];
    let color = combo.color_for_skin(skin);
    let scale = circle_scale(context);
    let point = [center.0 as f32, center.1 as f32];
    let settings = &context.settings;
    let base = circle_base(skin, slider);
    let layers = if let Some(age) = state.hit_age {
        Layers::hit(age, settings, base.and(skin).map(|s| s.config.version))
    } else {
        Layers::still(1.0)
    };
    if !settings.hit_animations
        && settings.hit_lighting
        && base.is_none()
        && skin.is_none_or(|s| s.standard.lighting.is_none())
    {
        if let Some(age) = state.hit_age {
            draw_argon_glow(
                canvas,
                center,
                context.frame_circle_diameter as f64,
                color,
                state.opacity * fade_out(age, ARGON_MS),
                age,
                true,
            );
        }
    }
    let opacity = layers.opacity * state.opacity;
    let alpha = alpha_to_byte(opacity);
    if alpha == 0 {
        return;
    }
    let diameter = context.frame_circle_diameter as f64;
    let sprite_scale = scale * layers.scale;
    if let Some(base) = base {
        let mut spec = centered(point, scaled_size(base, sprite_scale));
        spec.color = rgba(color, alpha);
        canvas.skin_sprite(base, spec);
    } else if let Some(age) = layers.argon_age {
        draw_argon_fill(canvas, center, diameter, color, opacity, age, slider);
    } else {
        fallback(canvas, DefaultLayer::Base, opacity);
    }
    let overlay = skin.and_then(|skin| {
        let std = &skin.standard;
        if slider {
            std.slider_start_circle_overlay.as_ref()
        } else {
            std.hit_circle_overlay.as_ref()
        }
    });
    let above = skin.is_none_or(|s| s.config.general.hit_circle_overlay_above_number);
    let draw_overlay = |canvas: &mut C| {
        if let Some(overlay) = overlay {
            let mut spec = centered(point, scaled_size(overlay, sprite_scale));
            spec.color[3] = alpha;
            canvas.skin_sprite(overlay, spec);
        }
    };
    if !above {
        draw_overlay(canvas);
    }
    let digit_opacity = layers.digit_opacity * state.opacity;
    let digit_alpha = alpha_to_byte(digit_opacity);
    if digit_alpha > 0
        && !skin.is_some_and(|skin| {
            draw_digits_skin(
                canvas,
                scale * layers.digit_scale,
                skin,
                combo.number,
                center,
                digit_alpha,
            )
        })
    {
        fallback(
            canvas,
            DefaultLayer::Number {
                scale: layers.digit_scale,
            },
            digit_opacity,
        );
    }
    if above {
        draw_overlay(canvas);
    }
    if let Some(age) = layers.argon_age {
        draw_argon_flash(
            canvas,
            center,
            diameter,
            color,
            opacity,
            age,
            settings.hit_lighting,
        );
    }
}

// osu-framework 的 OutElasticHalf 包含末端偏移修正，400 ms 时精确收敛。
fn out_elastic_half(age: f64) -> f64 {
    let t = progress(age, 400.0);
    if t == 1.0 {
        return 1.0;
    }
    1.0 - (-10.0 * t).exp2() * (std::f64::consts::TAU * t / 0.6).cos() - t / 2048.0
}

fn tint_white(color: [u8; 3], amount: f64) -> [u8; 3] {
    color.map(|v| (v as f64 + (255 - v) as f64 * amount).round() as u8)
}

fn draw_argon_fill(
    canvas: &mut impl OverlayCanvas,
    center: (f64, f64),
    diameter: f64,
    color: [u8; 3],
    opacity: f64,
    age: f64,
    slider: bool,
) {
    const DELAY: f64 = 150.0 / 12.0;
    if age >= DELAY + 80.0 + 150.0 {
        return;
    }
    let circle = ArgonCircle::new(diameter, color);
    let fill = alpha_to_byte(opacity * (1.0 - progress(age, 150.0)).powi(5));
    if fill > 0 && !slider {
        canvas.blend_circle(
            center.0,
            center.1,
            diameter * 0.5 - diameter / 256.0,
            rgba(circle.fill, fill),
        );
    }
    let elapsed = age - DELAY;
    let outer = alpha_to_byte(opacity * (1.0 - progress(elapsed - 80.0, 150.0)));
    if outer > 0 {
        let scale = 1.0 - 0.2 * out_elastic_half(elapsed);
        let colors = circle
            .outer
            .map(|c| rgba(tint_white(c, progress(elapsed, 80.0)), outer));
        // Argon 的外渐变是实心圆。内渐变和暗色填充独立退去后，圆心也应显露高光。
        canvas.gradient_ring(center, circle.outer_radius * scale, 0.0, colors);
    }
    if fill > 0 {
        canvas.gradient_ring(
            center,
            circle.inner_radius,
            0.0,
            circle.inner.map(|c| rgba(c, fill)),
        );
        canvas.blend_circle(
            center.0,
            center.1,
            circle.inner_radius - circle.gradient_width,
            rgba(circle.fill, fill),
        );
    }
}

fn draw_argon_glow(
    canvas: &mut impl OverlayCanvas,
    center: (f64, f64),
    diameter: f64,
    color: [u8; 3],
    opacity: f64,
    age: f64,
    lighting: bool,
) {
    let mut flash = 1.0 - (1.0 - progress(age, 150.0)).powi(5);
    if !lighting {
        flash *= (1.0 - progress(age - 150.0, 150.0)).powi(5);
    }
    let alpha = alpha_to_byte(opacity * flash);
    if alpha > 0 {
        let (mask, size) = if lighting {
            (&*LARGE_FLASH, 1.7)
        } else {
            (&*SMALL_FLASH, 1.1)
        };
        let mut spec = centered(
            [center.0 as f32, center.1 as f32],
            [(diameter * size) as f32; 2],
        );
        spec.color = rgba(color, alpha);
        spec.additive = true;
        canvas.skin_sprite(mask, spec);
    }
}

fn draw_argon_flash(
    canvas: &mut impl OverlayCanvas,
    center: (f64, f64),
    diameter: f64,
    color: [u8; 3],
    opacity: f64,
    age: f64,
    lighting: bool,
) {
    draw_argon_glow(canvas, center, diameter, color, opacity, age, lighting);
    let border = diameter * ARGON_BORDER_RATIO;
    let radius = (diameter + (border - diameter * 0.2) * out_elastic_half(age)) / 2.0;
    let t = progress(age, ARGON_MS as f64);
    let rgb = tint_white(color, 1.0 - t);
    let colors = [0.5, 1.0].map(|factor| rgba(rgb, alpha_to_byte(opacity * (1.0 - factor * t))));
    canvas.gradient_ring(center, radius, radius - border, colors);
}

// FlashPiece 的实心半径为物件半径的一半，Glow 的边缘按距离平方衰减。
// 两种掩码只生成一次，缩放和染色交给当前帧的绘制后端。
static LARGE_FLASH: LazyLock<SkinSprite> = LazyLock::new(|| flash_mask(1.2));
static SMALL_FLASH: LazyLock<SkinSprite> = LazyLock::new(|| flash_mask(0.6));

fn flash_mask(glow: f64) -> SkinSprite {
    const SIZE: u32 = 192;
    let radius = f64::from(SIZE) / 2.0;
    let mut mask = Img::new(SIZE, SIZE, [255; 4]);
    for y in 0..mask.h {
        for x in 0..mask.w {
            let distance =
                (x as f64 + 0.5 - radius).hypot(y as f64 + 0.5 - radius) / radius * (0.5 + glow);
            let alpha = (1.0 - (distance - 0.5) / glow).clamp(0.0, 1.0).powi(2);
            mask.put(x, y, [255, 255, 255, alpha_to_byte(alpha)]);
        }
    }
    SkinSprite::new(Arc::new(mask), false)
}

fn draw_digits_skin(
    scene: &mut impl OverlayCanvas,
    scale: f32,
    skin: &Skin,
    number: u32,
    center: (f64, f64),
    alpha: u8,
) -> bool {
    let mut digits = [0u8; 10];
    let mut count = 0usize;
    let mut value = number;
    loop {
        digits[count] = (value % 10) as u8;
        count += 1;
        value /= 10;
        if value == 0 {
            break;
        }
    }

    let scale = scale * 0.8;
    let mut glyphs: [Option<(&SkinSprite, [f32; 2])>; 10] = [None; 10];
    let mut total_width = 0.0f32;
    for index in 0..count {
        let digit = digits[count - 1 - index] as usize;
        let Some(sprite) = skin.standard.hit_circle_digits[digit].as_ref() else {
            return false;
        };
        let size = scaled_size(sprite, scale);
        total_width += size[0];
        glyphs[index] = Some((sprite, size));
    }

    let overlap = skin.config.fonts.hit_circle_overlap as f32 * scale;
    total_width -= overlap * (count.saturating_sub(1)) as f32;
    let mut x = center.0 as f32 - total_width * 0.5;
    let y = center.1 as f32;
    for (sprite, size) in glyphs[..count].iter().flatten().copied() {
        let mut spec = centered([x + size[0] * 0.5, y], size);
        spec.color = [255, 255, 255, alpha];
        scene.skin_sprite(sprite, spec);
        x += size[0] - overlap;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::processing::timeline::TimeAxis;
    use crate::render::cpu::modes::standard::context::{
        build_render_context, build_visible_indexes_by_snapshot, standard_objects,
    };
    use crate::render::geometry::OutputFormat;
    use crate::render::scene::{DrawCommand, FrameSceneBuilder};

    fn context(format: OutputFormat) -> RenderContext {
        let beatmap = crate::parse_beatmap_bytes(b"osu file format v14\n[General]\nMode:0\n[Difficulty]\nCircleSize:5\nSliderMultiplier:1.4\n[TimingPoints]\n0,500,4,1,0,100,1,0\n[HitObjects]\n256,192,1000,1,0\n100,100,2000,2,0,L|120:100,1,20\n").unwrap();
        build_render_context(
            &beatmap,
            standard_objects(&beatmap).unwrap(),
            None,
            TimeAxis::new(0),
            format,
        )
    }

    #[test]
    fn formats_keep_independent_hit_settings_and_short_slider_heads() {
        use OutputFormat::*;
        for format in [Png, Gif, Mp4] {
            let s = context(format).settings;
            assert!(!s.hit_animations && !s.hit_lighting);
        }
        let mut config = crate::config::CoreConfig::default();
        config.render.standard.mp4.style.HIT_ANIMATIONS = true;
        config.render.standard.gif.style.HIT_ANIMATIONS = true;
        config.render.standard.gif.style.HIT_LIGHTING = true;
        crate::config::with_config(Arc::new(config), || {
            for (format, duration) in [(Png, 60), (Gif, 800), (Mp4, 640)] {
                let ctx = context(format);
                let s = &ctx.settings;
                assert_eq!(HeadState::preview(1000, 999, s).hit_age, None);
                assert_eq!(HeadState::preview(1000, 1000, s).hit_age, Some(0.0));
                let groups = build_visible_indexes_by_snapshot(
                    &ctx,
                    &[1000 + duration - 1, 1000 + duration + 1, 2500, 1000],
                );
                assert!(groups[0].contains(&0));
                assert!(!groups[1].contains(&0));
                assert_eq!(groups[2].contains(&1), duration > 500);
                assert!(groups[3].contains(&0));
            }
        });
    }

    #[test]
    fn argon_hit_exposes_the_bright_disc_then_returns_to_combo_color() {
        let mut ctx = context(OutputFormat::Mp4);
        ctx.settings.hit_animations = true;
        for lighting in [false, true] {
            ctx.settings.hit_lighting = lighting;
            for (color, dominant) in [([255, 157, 206], 0), ([64, 128, 255], 2)] {
                ctx.combo_info[0].color = color;
                for time in [1092, 1150] {
                    let mut image = Img::new(128, 128, [0, 0, 0, 255]);
                    draw(
                        &mut image,
                        &ctx,
                        None,
                        0,
                        (64.0, 64.0),
                        HeadState::preview(1000, time, &ctx.settings),
                        |_, _, _| panic!("命中 75 ms 后数字应已消失"),
                    );
                    let pixel = image.get(64, 64);
                    if time == 1092 {
                        assert!(pixel[..3].iter().all(|&v| v > 215), "高光峰值 {pixel:?}");
                    } else {
                        assert!(
                            pixel[dominant] > pixel[1].saturating_add(32),
                            "连击色 {color:?}，闪光 {lighting}，时间 {time}，圆心 {pixel:?}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn argon_border_starts_shrinking_before_the_filled_gradient() {
        let mut scene = FrameSceneBuilder::new(200, 200, 12);
        let center = (100., 100.);
        let color = [64, 128, 255];
        draw_argon_fill(&mut scene, center, 116., color, 1., 12.5, false);
        draw_argon_flash(&mut scene, center, 116., color, 1., 12.5, false);
        let scene = scene.finish();
        let rings = scene
            .commands
            .iter()
            .filter_map(|cmd| match cmd {
                DrawCommand::GradientRing {
                    radius,
                    inner_radius,
                    ..
                } => Some((*radius, *inner_radius)),
                _ => None,
            })
            .collect::<Vec<_>>();
        // 直径 116 时描边厚 4。延迟结束时，外渐变仍是半径 50 的圆盘。
        assert_eq!(rings[0], (50., 0.));
        let &(outer, inner) = rings.last().unwrap();
        assert!((54.0..58.0).contains(&outer));
        assert_eq!(outer - inner, 4.);
    }

    #[test]
    fn hit_layers_follow_skin_version_and_both_switches() {
        let mut settings = context(OutputFormat::Mp4).settings;
        for lighting in [false, true] {
            settings.hit_lighting = lighting;
            settings.hit_animations = true;
            let duration = if lighting { 800.0 } else { 640.0 };
            let argon = |age| Layers::hit(age, &settings, None);
            assert_eq!(argon(0.0).digit_opacity, 1.0);
            assert_eq!(argon(75.0).digit_opacity, 0.0);
            assert_eq!(argon(duration / 2.0).opacity, 0.25);
            assert!(argon(duration - 1.0).opacity > 0.0);
            assert_eq!(argon(duration).opacity, 0.0);

            for version in [SkinVersion::V1, SkinVersion(1.1), SkinVersion::LATEST] {
                let layer = Layers::hit(120.0, &settings, Some(version));
                assert_eq!(layer.opacity, 0.5);
                assert!((layer.scale - 1.3).abs() < 1e-6);
                let expected = if version == SkinVersion::V1 {
                    (0.5, layer.scale)
                } else {
                    (0.0, 1.0)
                };
                assert_eq!((layer.digit_opacity, layer.digit_scale), expected);
                let end = Layers::hit(240.0, &settings, Some(version));
                assert_eq!((end.opacity, end.scale), (0.0, 1.4));
            }
            settings.hit_animations = false;
            for skin in [None, Some(SkinVersion::V1), Some(SkinVersion::LATEST)] {
                let layer = Layers::hit(30.0, &settings, skin);
                assert_eq!(
                    (layer.opacity, layer.digit_opacity, layer.scale),
                    (0.25, 0.25, 1.0)
                );
                assert!(layer.argon_age.is_none());
                assert_eq!(Layers::hit(60.0, &settings, skin).opacity, 0.0);
            }
        }
    }

    #[test]
    fn slider_judgement_light_follows_the_final_span_and_outlives_the_body() {
        use crate::render::cpu::modes::standard::{
            context::RenderCache, slider::get_slider_render_data,
        };
        let mut skin = Skin::default();
        skin.standard.lighting = Some(SkinSprite::new(Arc::new(Img::new(8, 8, [255; 4])), false));
        let mut ctx = context(OutputFormat::Gif).with_skin(Some(Arc::new(skin)));
        ctx.settings.hit_lighting = true;
        let end = ctx.hit_objects[1].end_time;
        let groups = build_visible_indexes_by_snapshot(&ctx, &[end + 500, end + LIGHTING_MS + 1]);
        assert!(groups[0].contains(&1) && !groups[1].contains(&1));
        let mut cache = RenderCache::default();
        let data = get_slider_render_data(&mut cache, &ctx, 1);
        let mut canvas = FrameSceneBuilder::new(512, 512, end + 500);
        draw_preview_lighting(
            &mut canvas,
            &ctx,
            ctx.custom_skin.as_deref(),
            &[1],
            end + 500,
            |_| Arc::clone(&data),
        );
        let (x, y) = *data.timing_path.points.last().unwrap();
        assert_ne!(data.head_center, (x, y));
        assert!(matches!(canvas.finish().commands.as_ref(),
            [DrawCommand::TransformedSprite { position, additive: true, .. }] if *position == [x as f32, y as f32]));
    }

    #[test]
    fn legacy_overlay_scales_with_base_and_lighting_can_outlive_both() {
        let mut ctx = context(OutputFormat::Mp4);
        ctx.settings.hit_animations = true;
        let mut skin = Skin::default();
        let sprite = SkinSprite::new(Arc::new(Img::new(128, 128, [255; 4])), false);
        skin.standard.hit_circle = Some(sprite.clone());
        skin.standard.hit_circle_overlay = Some(sprite.clone());
        skin.standard.lighting = Some(sprite);
        skin.config.version = SkinVersion::LATEST;
        let sprites = |ctx: &RenderContext, time| {
            let mut scene = FrameSceneBuilder::new(512, 512, time);
            draw_preview_lighting(&mut scene, ctx, Some(&skin), &[0], time, |_| unreachable!());
            draw(
                &mut scene,
                ctx,
                Some(&skin),
                0,
                (256.0, 256.0),
                HeadState::preview(1000, time, &ctx.settings),
                |_, _, _| panic!("新版皮肤的数字应已消失"),
            );
            scene
                .finish()
                .commands
                .iter()
                .filter_map(|cmd| match cmd {
                    DrawCommand::TransformedSprite {
                        size,
                        color,
                        additive,
                        ..
                    } => Some((size[0], color[3], *additive)),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        let half = sprites(&ctx, 1120);
        assert_eq!(
            half,
            vec![(ctx.frame_circle_diameter as f32 * 1.3, 128, false); 2]
        );
        assert!(sprites(&ctx, 1240).is_empty());
        ctx.settings.hit_lighting = true;
        let overlap = sprites(&ctx, 1120);
        assert!(overlap[0].2);
        assert_eq!(&overlap[1..], &half);
        ctx.settings.hit_animations = false;
        let light = sprites(&ctx, 1400);
        assert_eq!(light.len(), 1);
        assert!(light[0].2 && light[0].1 == 255);
        assert!(sprites(&ctx, 2400).is_empty());
    }
}

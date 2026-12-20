//! Standard WGPU 皮肤渲染适配, 按物件与图层逐层回退到默认几何绘制.

use crate::domain::models::StandardHitObject;
use crate::render::cpu::modes::standard::constants::ARGON_SLIDER_BODY_ALPHA;
use crate::render::cpu::modes::standard::context::to_frame_point;
use crate::render::cpu::modes::standard::context::RenderContext;
use crate::render::cpu::modes::standard::slider::{
    alpha_to_byte, darken, slider_ball_arrow_angle, SliderRenderData,
};
use crate::render::cpu::modes::standard::spinner;
use crate::render::scene::SceneRect;
use crate::render::shared::draw::OverlayCanvas;
use crate::render::skin::centered;
use crate::skin::{Skin, SkinAnimationMode, SkinSprite};

const CIRCLE_BASE_DIAMETER: f32 = 128.0;
const DEFAULT_FPS: f64 = 60.0;

#[derive(Clone, Copy)]
pub(crate) enum CircleKind {
    HitCircle,
    SliderStart,
}

fn circle_scale(context: &RenderContext) -> f32 {
    context.frame_circle_diameter as f32 / CIRCLE_BASE_DIAMETER
}

fn scaled_size(sprite: &SkinSprite, scale: f32) -> [f32; 2] {
    let [w, h] = sprite.logical_size();
    [w * scale, h * scale]
}

fn animation_fps(skin: &Skin) -> f64 {
    skin.config
        .general
        .animation_framerate
        .unwrap_or(DEFAULT_FPS)
}

pub(crate) fn draw_circle_base_skin(
    scene: &mut impl OverlayCanvas,
    context: &RenderContext,
    skin: &Skin,
    kind: CircleKind,
    center: (f64, f64),
    color: [u8; 3],
    alpha: u8,
) -> bool {
    let std = &skin.standard;
    let circle = match kind {
        CircleKind::HitCircle => std.hit_circle.as_ref(),
        CircleKind::SliderStart => std.slider_start_circle.as_ref().or(std.hit_circle.as_ref()),
    };
    let Some(circle) = circle else {
        return false;
    };
    let mut spec = centered(
        [center.0 as f32, center.1 as f32],
        scaled_size(circle, circle_scale(context)),
    );
    spec.color = [color[0], color[1], color[2], alpha];
    scene.skin_sprite(circle, spec);
    true
}

pub(crate) fn draw_circle_overlay_skin(
    scene: &mut impl OverlayCanvas,
    context: &RenderContext,
    skin: &Skin,
    kind: CircleKind,
    center: (f64, f64),
    alpha: u8,
) {
    let std = &skin.standard;
    let overlay = match kind {
        CircleKind::HitCircle => std.hit_circle_overlay.as_ref(),
        CircleKind::SliderStart => std
            .slider_start_circle_overlay
            .as_ref()
            .or(std.hit_circle_overlay.as_ref()),
    };
    let Some(overlay) = overlay else {
        return;
    };
    let mut spec = centered(
        [center.0 as f32, center.1 as f32],
        scaled_size(overlay, circle_scale(context)),
    );
    spec.color = [255, 255, 255, alpha];
    scene.skin_sprite(overlay, spec);
}

pub(crate) fn draw_digits_skin(
    scene: &mut impl OverlayCanvas,
    context: &RenderContext,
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

    let scale = circle_scale(context) * 0.8;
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

pub(crate) fn draw_approach_skin(
    scene: &mut impl OverlayCanvas,
    skin: &Skin,
    center: (f64, f64),
    diameter: f64,
    color: [u8; 3],
    opacity: f64,
) -> bool {
    let Some(sprite) = skin.standard.approach_circle.as_ref() else {
        return false;
    };
    let scale = diameter as f32 / CIRCLE_BASE_DIAMETER;
    let mut spec = centered(
        [center.0 as f32, center.1 as f32],
        scaled_size(sprite, scale),
    );
    spec.color = [color[0], color[1], color[2], alpha_to_byte(opacity)];
    scene.skin_sprite(sprite, spec);
    true
}

pub(crate) fn slider_colors(
    context: &RenderContext,
    skin: Option<&Skin>,
    color: [u8; 3],
    alpha: u8,
) -> ([u8; 4], [u8; 4]) {
    let border = match skin {
        Some(skin) => skin
            .config
            .colours
            .slider_border
            .map_or([255, 255, 255, alpha], |c| [c[0], c[1], c[2], alpha]),
        None => [color[0], color[1], color[2], alpha],
    };
    let body = if context.settings.traceable {
        let mut background = context.style.background_color;
        if skin.is_some() {
            background[3] = ((background[3] as u16 * alpha as u16 + 127) / 255) as u8;
        }
        background
    } else if let Some(track) = skin.and_then(|skin| skin.config.colours.slider_track_override) {
        [
            track[0],
            track[1],
            track[2],
            (alpha as f64 * ARGON_SLIDER_BODY_ALPHA).round() as u8,
        ]
    } else {
        let value = darken(color, 4.0);
        [
            value[0],
            value[1],
            value[2],
            (alpha as f64 * ARGON_SLIDER_BODY_ALPHA).round() as u8,
        ]
    };
    (border, body)
}

pub(crate) fn draw_slider_end_skin(
    scene: &mut impl OverlayCanvas,
    context: &RenderContext,
    skin: &Skin,
    tail: [f32; 2],
    color: [u8; 3],
    alpha: u8,
) {
    let scale = circle_scale(context);
    if let Some(end_circle) = skin.standard.slider_end_circle.as_ref() {
        let mut base = centered(tail, scaled_size(end_circle, scale));
        base.color = [color[0], color[1], color[2], alpha];
        scene.skin_sprite(end_circle, base);
    }
    if let Some(overlay) = skin.standard.slider_end_circle_overlay.as_ref() {
        let mut spec = centered(tail, scaled_size(overlay, scale));
        spec.color = [255, 255, 255, alpha];
        scene.skin_sprite(overlay, spec);
    }
}

pub(crate) fn draw_tick_skin(
    scene: &mut impl OverlayCanvas,
    context: &RenderContext,
    skin: &Skin,
    center: (f64, f64),
    alpha: u8,
) -> bool {
    let Some(sprite) = skin.standard.slider_score_point.as_ref() else {
        return false;
    };
    let mut spec = centered(
        [center.0 as f32, center.1 as f32],
        scaled_size(sprite, circle_scale(context)),
    );
    spec.color = [255, 255, 255, alpha];
    scene.skin_sprite(sprite, spec);
    true
}

pub(crate) fn draw_reverse_arrow_skin(
    scene: &mut impl OverlayCanvas,
    context: &RenderContext,
    skin: &Skin,
    center: (f64, f64),
    angle: f64,
    alpha: u8,
) -> bool {
    let Some(sprite) = skin.standard.reverse_arrow.as_ref() else {
        return false;
    };
    let mut spec = centered(
        [center.0 as f32, center.1 as f32],
        scaled_size(sprite, circle_scale(context)),
    );
    spec.rotation = angle as f32;
    spec.color = [255, 255, 255, alpha];
    scene.skin_sprite(sprite, spec);
    true
}

pub(crate) fn draw_slider_follow_skin(
    scene: &mut impl OverlayCanvas,
    context: &RenderContext,
    skin: &Skin,
    point: [f32; 2],
    elapsed_ms: f64,
    alpha: u8,
) -> bool {
    let Some(anim) = skin.standard.slider_follow_circle.as_ref() else {
        return false;
    };
    if let Some(frame) = anim.frame_at(elapsed_ms, animation_fps(skin), SkinAnimationMode::Loop) {
        let mut spec = centered(point, scaled_size(frame, circle_scale(context)));
        spec.color = [255, 255, 255, alpha];
        scene.skin_sprite(frame, spec);
    }
    true
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_slider_ball_skin(
    scene: &mut impl OverlayCanvas,
    context: &RenderContext,
    skin: &Skin,
    slider: &SliderRenderData,
    object: &StandardHitObject,
    point: [f32; 2],
    completion: f64,
    elapsed_ms: f64,
    color: [u8; 3],
    alpha: u8,
) -> bool {
    let Some(anim) = skin.standard.slider_ball.as_ref() else {
        return false;
    };
    let scale = circle_scale(context);
    if let Some(nd) = skin.standard.slider_ball_nd.as_ref() {
        let mut spec = centered(point, scaled_size(nd, scale));
        spec.color = [255, 255, 255, alpha];
        scene.skin_sprite(nd, spec);
    }

    let frame = match skin
        .config
        .general
        .slider_ball_frames
        .filter(|&n| n > 0 && (n as usize) < anim.frames().len())
    {
        Some(limit) => {
            let fps = animation_fps(skin);
            let index = if fps.is_finite() && fps > 0.0 {
                ((elapsed_ms.max(0.0) / 1000.0) * fps).floor() as usize % limit as usize
            } else {
                0
            };
            anim.frames().get(index)
        }
        None => anim.frame_at(elapsed_ms, animation_fps(skin), SkinAnimationMode::Loop),
    };
    if let Some(frame) = frame {
        let repeats = object.slider_repeats.max(1) as i64;
        let span_index =
            ((completion.clamp(0.0, 1.0) * repeats as f64).floor() as i64).min(repeats - 1);
        let flip_y = skin.config.general.slider_ball_flip && span_index % 2 == 1;
        let mut size = scaled_size(frame, scale);
        if flip_y {
            size[1] = -size[1];
        }
        let tint = if skin.config.general.allow_slider_ball_tint {
            [color[0], color[1], color[2], alpha]
        } else if let Some(ball) = skin.config.colours.slider_ball {
            [ball[0], ball[1], ball[2], alpha]
        } else {
            [255, 255, 255, alpha]
        };
        let mut spec = centered(point, size);
        spec.rotation =
            slider_ball_arrow_angle(&slider.timing_path, repeats, completion).unwrap_or(0.0) as f32;
        spec.color = tint;
        scene.skin_sprite(frame, spec);
    }

    if let Some(spec_sprite) = skin.standard.slider_ball_spec.as_ref() {
        let mut spec = centered(point, scaled_size(spec_sprite, scale));
        spec.color = [255, 255, 255, alpha];
        spec.additive = true;
        scene.skin_sprite(spec_sprite, spec);
    }
    true
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_follow_point_skin(
    scene: &mut impl OverlayCanvas,
    context: &RenderContext,
    skin: &Skin,
    center: (f64, f64),
    rotation_deg: f64,
    elapsed_ms: f64,
    progress: f64,
    alpha: u8,
) -> bool {
    let Some(anim) = skin.standard.follow_point.as_ref() else {
        return false;
    };
    if let Some(frame) = anim.frame_at(elapsed_ms, animation_fps(skin), SkinAnimationMode::Loop) {
        let scale = context.frame_layout.scale as f32 * (1.5 - 0.5 * progress as f32);
        let mut spec = centered(
            [center.0 as f32, center.1 as f32],
            scaled_size(frame, scale),
        );
        spec.rotation = rotation_deg.to_radians() as f32;
        spec.color = [255, 255, 255, alpha];
        scene.skin_sprite(frame, spec);
    }
    true
}

pub(crate) fn draw_spinner_skin(
    scene: &mut impl OverlayCanvas,
    context: &RenderContext,
    skin: &Skin,
    object: &StandardHitObject,
    time: i64,
    replay: Option<(f64, f64, f64)>,
) -> bool {
    let std = &skin.standard;
    let has_v2 = std.spinner_top.is_some()
        || std.spinner_bottom.is_some()
        || std.spinner_middle.is_some()
        || std.spinner_middle2.is_some();
    let has_v1 = std.spinner_circle.is_some() || std.spinner_background.is_some();
    let use_v2 = (skin.config.version.is_v2() && has_v2) || (!has_v1 && has_v2);
    if !use_v2 && !has_v1 {
        return false;
    }

    let Some(state) = spinner::state(context, object, time, replay) else {
        return true;
    };
    let (cx, cy) = to_frame_point(256.0, 192.0, &context.frame_layout);
    let center = [cx as f32, cy as f32];
    let scale = context.frame_layout.frame_height as f32 / 480.0;
    let alpha_byte = alpha_to_byte(state.alpha);
    let blink = if !skin.config.general.spinner_no_blink && state.progress >= 0.9 {
        let phase = ((state.elapsed.max(0.0) / 50.0).floor() as i64) & 1;
        if phase == 0 {
            1.0
        } else {
            0.45
        }
    } else {
        1.0
    };

    if skin.config.general.spinner_fade_playfield {
        scene.fill_rect_size(
            0,
            0,
            context.frame_layout.frame_width,
            context.frame_layout.frame_height,
            [0, 0, 0, alpha_to_byte(state.alpha * 0.5)],
        );
    }

    if use_v2 {
        draw_spinner_v2(
            scene,
            std,
            center,
            scale,
            state.rotation as f32,
            state.progress,
            state.alpha,
            blink,
        );
    } else {
        draw_spinner_v1(
            scene,
            skin,
            center,
            scale,
            state.rotation as f32,
            state.progress,
            state.alpha,
            blink,
        );
    }

    if let Some(approach) = std.spinner_approach_circle.as_ref() {
        let ratio = (1.0 - (state.elapsed / state.duration).clamp(0.0, 1.0)) as f32;
        if ratio > 0.0 {
            let tint = skin
                .config
                .colours
                .spinner_approach_circle
                .unwrap_or([255, 255, 255, 255]);
            let mut spec = centered(center, scaled_size(approach, scale * ratio));
            spec.color = [tint[0], tint[1], tint[2], alpha_byte];
            scene.skin_sprite(approach, spec);
        }
    }

    if let Some(spin) = std.spinner_spin.as_ref() {
        let spin_alpha = if state.elapsed < 0.0 {
            state.alpha
        } else {
            state.alpha * (1.0 - (state.elapsed / 400.0).clamp(0.0, 1.0))
        };
        if spin_alpha > 0.0 {
            let mut spec = centered(
                [center[0], center[1] + 95.0 * scale],
                scaled_size(spin, scale),
            );
            spec.color = [255, 255, 255, alpha_to_byte(spin_alpha)];
            scene.skin_sprite(spin, spec);
        }
    }

    if state.complete {
        if let Some(clear) = std.spinner_clear.as_ref() {
            let mut spec = centered(
                [center[0], center[1] - 95.0 * scale],
                scaled_size(clear, scale),
            );
            spec.color = [255, 255, 255, alpha_byte];
            scene.skin_sprite(clear, spec);
        }
    }

    if state.elapsed >= 0.0 {
        if let Some(rpm) = std.spinner_rpm.as_ref() {
            let mut spec = centered(
                [
                    center[0],
                    context.frame_layout.frame_height as f32 - 28.0 * scale,
                ],
                scaled_size(rpm, scale),
            );
            spec.color = [255, 255, 255, alpha_byte];
            scene.skin_sprite(rpm, spec);
        }
    }

    true
}

#[allow(clippy::too_many_arguments)]
fn draw_spinner_v2(
    scene: &mut impl OverlayCanvas,
    std: &crate::skin::StandardSkinAssets,
    center: [f32; 2],
    scale: f32,
    rotation: f32,
    progress: f64,
    alpha: f64,
    blink: f64,
) {
    let alpha_byte = alpha_to_byte(alpha);
    if let Some(glow) = std.spinner_glow.as_ref() {
        let glow_alpha = alpha_to_byte(alpha * progress * blink);
        if glow_alpha > 0 {
            let mut spec = centered(
                center,
                scaled_size(glow, scale * (0.8 + 0.2 * progress as f32)),
            );
            spec.color = [3, 151, 255, glow_alpha];
            spec.additive = true;
            scene.skin_sprite(glow, spec);
        }
    }
    if let Some(bottom) = std.spinner_bottom.as_ref() {
        let mut spec = centered(center, scaled_size(bottom, scale));
        spec.rotation = rotation * 0.5;
        spec.color = [255, 255, 255, alpha_byte];
        scene.skin_sprite(bottom, spec);
    }
    if let Some(top) = std.spinner_top.as_ref() {
        let mut spec = centered(center, scaled_size(top, scale));
        spec.rotation = rotation;
        spec.color = [255, 255, 255, alpha_byte];
        scene.skin_sprite(top, spec);
    }
    if let Some(middle2) = std.spinner_middle2.as_ref() {
        let mut spec = centered(center, scaled_size(middle2, scale));
        spec.rotation = rotation;
        spec.color = [255, 255, 255, alpha_byte];
        scene.skin_sprite(middle2, spec);
    }
    if let Some(middle) = std.spinner_middle.as_ref() {
        let gb = (255.0 * (1.0 - progress)).round() as u8;
        let mut spec = centered(center, scaled_size(middle, scale));
        spec.color = [255, gb, gb, alpha_byte];
        scene.skin_sprite(middle, spec);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_spinner_v1(
    scene: &mut impl OverlayCanvas,
    skin: &Skin,
    center: [f32; 2],
    scale: f32,
    rotation: f32,
    progress: f64,
    alpha: f64,
    blink: f64,
) {
    let std = &skin.standard;
    let alpha_byte = alpha_to_byte(alpha);
    if let Some(bg) = std.spinner_background.as_ref() {
        let tint = skin
            .config
            .colours
            .spinner_background
            .unwrap_or([255, 255, 255, 255]);
        let mut spec = centered(center, scaled_size(bg, scale));
        spec.color = [tint[0], tint[1], tint[2], alpha_byte];
        scene.skin_sprite(bg, spec);
    }
    if let Some(circle) = std.spinner_circle.as_ref() {
        let mut spec = centered(center, scaled_size(circle, scale));
        spec.rotation = rotation;
        spec.color = [255, 255, 255, alpha_byte];
        scene.skin_sprite(circle, spec);
    }
    if let Some(metre) = std.spinner_metre.as_ref() {
        let size = scaled_size(metre, scale);
        let visible_h = size[1] * progress as f32;
        if visible_h > 0.0 {
            let top = center[1] - size[1] * 0.5;
            let clip = SceneRect {
                x: center[0] - size[0] * 0.5,
                y: top + (size[1] - visible_h),
                width: size[0],
                height: visible_h,
            };
            let mut spec = centered(center, size);
            spec.color = [255, 255, 255, alpha_to_byte(alpha * blink)];
            scene.skin_sprite_clipped(metre, spec, clip);
        }
    }
    if let Some(osu) = std.spinner_osu.as_ref() {
        let mut spec = centered(center, scaled_size(osu, scale));
        spec.color = [255, 255, 255, alpha_byte];
        scene.skin_sprite(osu, spec);
    }
}

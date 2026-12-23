//! 转盘时间轴、旋转状态和 Legacy 两套素材的绘制规则。
use super::animation::alpha_to_byte;
use crate::domain::models::StandardHitObject;
use crate::render::cpu::modes::standard::context::to_frame_point;
use crate::render::cpu::modes::standard::context::RenderContext;
use crate::render::scene::SceneRect;
use crate::render::shared::draw::OverlayCanvas;
use crate::render::shared::standard::circle::scaled_size;
use crate::render::skin::centered;
use crate::skin::Skin;
use std::f64::consts::TAU;

pub(crate) fn difficulty(od: f64, low: f64, mid: f64, high: f64) -> f64 {
    if od <= 5.0 {
        low + (mid - low) * od / 5.0
    } else {
        mid + (high - mid) * (od - 5.0) / 5.0
    }
}

/// 游戏 Autoplay 每真实毫秒转动 0.05 rad；倍速只换算时间，不能重复加速旋转。
pub fn autoplay_rotation(elapsed_ms: f64, rate: f64) -> f64 {
    elapsed_ms.max(0.0) * 0.05 / rate
}

pub(crate) struct SpinnerState {
    pub(crate) preempt: f64,
    pub(crate) elapsed: f64,
    pub(crate) duration: f64,
    pub(crate) after: f64,
    pub(crate) alpha: f64,
    pub(crate) required: f64,
    pub(crate) rotation: f64,
    pub(crate) spins: f64,
    pub(crate) progress: f64,
    pub(crate) complete: bool,
}

/// 按当前时间计算转盘生命周期、旋转角和完成度，支持任意顺序取帧。
pub(crate) fn state(
    context: &RenderContext,
    object: &StandardHitObject,
    time: i64,
    replay: Option<(f64, f64, f64)>,
) -> Option<SpinnerState> {
    let preempt = context.settings.preempt_ms.max(1) as f64;
    let elapsed = (time - object.start_time) as f64;
    let duration = (object.end_time - object.start_time).max(1) as f64;
    let after = (elapsed - duration).max(0.0);
    let alpha = if elapsed < 0.0 {
        ((elapsed + preempt) / context.settings.fade_in_ms.max(1.0)).clamp(0.0, 1.0)
    } else {
        (1.0 - after / 240.0).clamp(0.0, 1.0)
    };
    if alpha <= 0.0 {
        return None;
    }
    let required =
        (difficulty(context.spinner_od, 90.0, 150.0, 225.0) / 60000.0 * duration + 0.0001).floor();
    let rotation = replay.map_or_else(
        || {
            if context.spun_out {
                // SO 以完成所需圈数为目标，并像官方一样去掉音乐倍速。
                elapsed.clamp(0.0, duration) / context.spinner_rate * 1.01 * required / duration
                    * TAU
            } else {
                autoplay_rotation(elapsed.clamp(0.0, duration), context.spinner_rate)
            }
        },
        |r| r.0,
    );
    let spins = replay.map_or(rotation / TAU, |r| r.1);
    let progress = if required <= 0.0 {
        1.0
    } else {
        (spins / required).clamp(0.0, 1.0)
    };
    Some(SpinnerState {
        preempt,
        elapsed,
        duration,
        after,
        alpha,
        required,
        rotation,
        spins,
        progress,
        complete: progress >= 1.0,
    })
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
    let use_v2 = has_v2 && (skin.config.version.is_v2() || !has_v1);
    if !use_v2 && !has_v1 {
        return false;
    }

    let Some(state) = state(context, object, time, replay) else {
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

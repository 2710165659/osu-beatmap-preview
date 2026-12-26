//! 转盘时间轴、旋转状态和 Legacy 两套素材的绘制规则。
use super::animation::alpha_to_byte;
use crate::domain::models::StandardHitObject;
use crate::render::cpu::modes::standard::context::to_frame_point;
use crate::render::cpu::modes::standard::context::RenderContext;
use crate::render::scene::SceneRect;
use crate::render::shared::draw::OverlayCanvas;
use crate::render::shared::standard::circle::scaled_size;
use crate::render::skin::centered;
use crate::render::skin::digits::{draw_digits, TextAlign};
use crate::skin::{Skin, SkinOrigin, SkinSprite};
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
    // Legacy 先检查背景是否存在，透明占位图同样会选择旧式转盘。
    let old_style = std.spinner_background.is_some();
    if !old_style && std.spinner_top.is_none() {
        return false;
    }

    let Some(mut state) = state(context, object, time, replay) else {
        return true;
    };
    let fade = context.settings.fade_in_ms.max(1.0);
    if state.elapsed < 0.0 {
        state.alpha = (1.0 + state.elapsed / fade).clamp(0.0, 1.0);
        if state.alpha == 0.0 {
            return true;
        }
    }
    let (cx, cy) = to_frame_point(256.0, 192.0, &context.frame_layout);
    let layout = LegacyLayout {
        center: [cx as f32, cy as f32],
        unit: context.frame_layout.scale as f32,
        alpha: state.alpha,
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
    if old_style {
        layout.old_style(scene, skin, &state, time);
    } else {
        layout.new_style(scene, skin, &state);
    }
    if let Some(approach) = &std.spinner_approach_circle {
        if old_style
            || std
                .spinner_top
                .as_ref()
                .is_some_and(|s| s.origin != SkinOrigin::Classic)
        {
            let ratio = (state.elapsed / state.duration).clamp(0.0, 1.0) as f32;
            let mut spec = layout.sprite(approach, 248.0, 1.86 - 1.76 * ratio);
            if let Some(tint) = skin.config.colours.spinner_approach_circle {
                spec.color[..3].copy_from_slice(&tint[..3]);
            }
            scene.skin_sprite(approach, spec);
        }
    }
    layout.indicators(scene, skin, context, &state, replay.map(|r| r.2));
    true
}

// LegacySpinner 的 640×480 窗口坐标中盘心在 (320, 248)，素材使用 0.625 倍逻辑像素。
const SPRITE_SCALE: f32 = 0.625;
struct LegacyLayout {
    center: [f32; 2],
    unit: f32,
    alpha: f64,
}

fn ease_out(t: f64) -> f64 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(2)
}

impl LegacyLayout {
    fn position(&self, x: f32, y: f32) -> [f32; 2] {
        [
            self.center[0] + x * self.unit,
            self.center[1] + (y - 248.0) * self.unit,
        ]
    }

    fn sprite(&self, sprite: &SkinSprite, y: f32, scale: f32) -> crate::render::scene::SpriteSpec {
        let mut spec = centered(
            self.position(0.0, y),
            scaled_size(sprite, self.unit * SPRITE_SCALE * scale),
        );
        spec.color[3] = alpha_to_byte(self.alpha);
        spec
    }

    fn old_style(
        &self,
        scene: &mut impl OverlayCanvas,
        skin: &Skin,
        state: &SpinnerState,
        time: i64,
    ) {
        let std = &skin.standard;
        if let Some(bg) = &std.spinner_background {
            let mut spec = self.sprite(bg, 248.0, 1.0);
            let tint = skin
                .config
                .colours
                .spinner_background
                .unwrap_or([100, 100, 100, 255]);
            spec.color[..3].copy_from_slice(&tint[..3]);
            scene.skin_sprite(bg, spec);
        }
        if let Some(circle) = &std.spinner_circle {
            let mut spec = self.sprite(circle, 248.0, 1.0);
            spec.rotation = state.rotation as f32;
            scene.skin_sprite(circle, spec);
        }
        if let Some(metre) = &std.spinner_metre {
            let bars = metre_bars(state.progress, !skin.config.general.spinner_no_blink, time);
            let mut spec = self.sprite(metre, 29.0, 1.0);
            spec.origin = [0.0; 2];
            spec.position = self.position(-320.0, 29.0);
            // 遮罩以固定的 692 逻辑像素为基准，底部超过标尺的部分始终可见。
            let offset = (1.0 - bars as f32 / 10.0) * 692.0 * SPRITE_SCALE * self.unit;
            let clip = SceneRect {
                x: spec.position[0],
                y: spec.position[1] + offset,
                width: spec.size[0],
                height: spec.size[1] - offset,
            };
            if clip.height > 0.0 {
                scene.skin_sprite_clipped(metre, spec, clip);
            }
        }
    }

    fn new_style(&self, scene: &mut impl OverlayCanvas, skin: &Skin, state: &SpinnerState) {
        let std = &skin.standard;
        let scale = 0.8 + 0.2 * ease_out(state.progress) as f32;
        if let Some(glow) = &std.spinner_glow {
            let mut spec = self.sprite(glow, 248.0, scale);
            spec.color = [3, 151, 255, alpha_to_byte(self.alpha * state.progress)];
            spec.additive = true;
            scene.skin_sprite(glow, spec);
        }
        let rotation = state.rotation as f32;
        let top = if std.spinner_middle2.is_some() {
            rotation * 0.5
        } else {
            rotation
        };
        for (sprite, angle) in [
            (&std.spinner_bottom, top / 3.0),
            (&std.spinner_top, top),
            (&std.spinner_middle2, rotation),
        ] {
            if let Some(sprite) = sprite {
                let mut spec = self.sprite(sprite, 248.0, scale);
                spec.rotation = angle;
                scene.skin_sprite(sprite, spec);
            }
        }
        if let Some(middle) = &std.spinner_middle {
            let mut spec = self.sprite(middle, 248.0, scale);
            let gb = alpha_to_byte(1.0 - (state.elapsed / state.duration).clamp(0.0, 1.0));
            spec.color[1..3].fill(gb);
            scene.skin_sprite(middle, spec);
        }
    }

    fn indicators(
        &self,
        scene: &mut impl OverlayCanvas,
        skin: &Skin,
        context: &RenderContext,
        state: &SpinnerState,
        replay_rpm: Option<f64>,
    ) {
        let std = &skin.standard;
        let fade = context.settings.fade_in_ms.max(1.0);
        let remaining = state.duration - state.elapsed;
        let turns = state.spins;
        // 支持跳转取帧，按已转圈数与经过时间估计跨过整圈的时刻。
        let elapsed = state.elapsed.clamp(0.0, state.duration);
        let ms_per_turn = if turns > 0.0 { elapsed / turns } else { 0.0 };
        let age = |turn: f64| state.elapsed - turn * ms_per_turn;
        let digits = |scene: &mut _, value: u32, position, align, scale, opacity| {
            draw_digits(
                scene,
                &skin.common.score_digits,
                &value.to_string(),
                skin.config.fonts.score_overlap,
                position,
                align,
                [self.unit * scale; 2],
                [255, 255, 255, alpha_to_byte(self.alpha * opacity)],
                false,
            );
        };
        let maximum = max_bonus_spins(context.spinner_od, state.duration, state.required);
        let bonus = (turns.floor() - state.required - 2.0).clamp(0.0, maximum);
        if bonus > 0.0 {
            let age = age(state.required + 2.0 + bonus);
            let (scale, opacity) = if bonus >= maximum {
                (
                    1.4 + 0.4 * ease_out(age / 1000.0),
                    1.0 - ease_out(age / 500.0),
                )
            } else {
                let t = ease_out(age / 800.0);
                (f64::from(SPRITE_SCALE) * (2.0 - 0.72 * t), 1.0 - t)
            };
            digits(
                scene,
                (bonus * 100.0) as u32,
                self.position(0.0, 328.0),
                TextAlign::Center,
                scale as f32,
                opacity,
            );
        }

        // 回放底部常驻误差条。按转盘的 480 高坐标给它留出一行，转速底图与数字一起移动。
        let rpm_y = if replay_rpm.is_some() { 413.0 } else { 445.0 };
        let offset = 50.0 * (1.0 - ease_out(1.0 + state.elapsed / fade)) as f32;
        if let Some(rpm) = &std.spinner_rpm {
            let mut spec = self.sprite(rpm, rpm_y, 1.0);
            spec.origin = [0.0; 2];
            spec.position = self.position(-87.0, rpm_y + offset);
            scene.skin_sprite(rpm, spec);
        }
        let rpm = replay_rpm.unwrap_or_else(|| {
            if ms_per_turn > 0.0 {
                60000.0 / ms_per_turn
            } else {
                0.0
            }
        });
        digits(
            scene,
            rpm as u32,
            self.position(80.0, rpm_y + 3.0 + offset),
            TextAlign::TopRight,
            SPRITE_SCALE * 0.9,
            1.0,
        );

        if let Some(spin) = &std.spinner_spin {
            let fade_in = (1.0 + state.elapsed * 2.0 / fade).clamp(0.0, 1.0);
            let mut opacity = (remaining / state.duration.min(400.0)).clamp(0.0, 1.0);
            if turns >= 1.0 {
                opacity = opacity.min((1.0 - age(1.0) / 300.0).max(0.0));
            }
            let mut spec = self.sprite(spin, 364.0, 1.0);
            spec.color[3] = alpha_to_byte(self.alpha * fade_in * opacity);
            scene.skin_sprite(spin, spec);
        }

        if let Some(clear) = &std.spinner_clear {
            if state.complete && state.elapsed >= 0.0 && remaining > 0.0 {
                let age = age(state.required).max(400.0 - remaining);
                let scale = if age < 240.0 {
                    2.0 - 1.2 * ease_out(age / 240.0)
                } else {
                    0.8 + 0.2 * ((age - 240.0) / 160.0).min(1.0)
                };
                let mut spec = self.sprite(clear, 144.0, scale as f32);
                spec.color[3] =
                    alpha_to_byte(self.alpha * ease_out(age / 400.0) * (remaining / 50.0).min(1.0));
                scene.skin_sprite(clear, spec);
            }
        }
    }
}

pub(crate) fn max_bonus_spins(od: f64, duration: f64, required: f64) -> f64 {
    ((difficulty(od, 250.0, 380.0, 430.0) / 60000.0 * duration + 0.0001).floor() - required - 2.0)
        .max(0.0)
}

fn metre_bars(progress: f64, blink: bool, time: i64) -> u32 {
    let percent = (progress * 100.0) as u32;
    if !blink {
        return percent / 10;
    }
    // 用谱面时间生成可复现的闪烁，避免导出和跳转到同一帧时改变刻度。
    let percent = percent.min(99);
    let sample = (time as u32).wrapping_mul(2_654_435_761) >> 16;
    percent / 10 + u32::from(sample % 10 < percent % 10)
}

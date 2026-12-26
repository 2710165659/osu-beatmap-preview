//! Legacy 太鼓转盘的预告、击打进度、收圈和完成提示。
use crate::render::{
    cpu::modes::taiko::{
        animation::{SWELL_BODY_FADE_MS, SWELL_CLEAR_MS, SWELL_TRANSITION_MS},
        animation_render::{
            gif_row_center_y, judgement_line_x, AnimationLayout, PreparedTaikoHitObject,
            TaikoReplayDrawState, TaikoReplayHitResult,
        },
        constants::TAIKO_BASE_HEIGHT,
    },
    shared::draw::OverlayCanvas,
    skin::{
        centered,
        digits::{draw_digits, TextAlign},
    },
    text::shared_text_sprite,
};
use crate::skin::{Skin, SkinSprite};

#[derive(Default)]
struct Motion {
    hits: u32,
    turns: f64,
    pulse: f64,
    count_growth: f64,
}

impl Motion {
    // 叠加每次有效击打的衰减量，直接从时间线求值，跳转与不同 FPS 不依赖上一帧。
    fn sample(ages: impl Iterator<Item = f64>) -> Self {
        let mut motion = Self::default();
        let mut previous = 0.0;
        for age in ages {
            motion.hits += 1;
            motion.turns += 1.0 - (-age / 130.0).exp2();
            motion.count_growth += 1.0 - (-age / 17.5).exp2();
            if motion.hits > 1 {
                motion.pulse *= ((age - previous) / 120.0).exp2();
            }
            motion.pulse = (motion.pulse + 0.02).min(0.14);
            previous = age;
        }
        motion.pulse *= (-previous / 120.0).exp2();
        motion
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn draw<T: TaikoReplayHitResult>(
    target: &mut impl OverlayCanvas,
    skin: &Skin,
    object: &PreparedTaikoHitObject,
    layout: &AnimationLayout,
    row: i64,
    time: i64,
    warning_x: i64,
    alpha: f64,
    completed_at: f64,
    replay: Option<&TaikoReplayDrawState<'_, T>>,
) -> bool {
    let assets = &skin.taiko;
    let Some(circle) = &assets.spinner_circle else {
        return false;
    };
    let base = &object.hit_object;
    let unit = layout.row_height as f32 / TAIKO_BASE_HEIGHT as f32;
    let y = gif_row_center_y(row, layout) as f32;
    let hit_x = judgement_line_x(layout) as f32;
    let center = [hit_x + 250.0 * unit, y + 100.0 * unit];
    let elapsed = (time - base.start_time) as f64;
    let transition = (elapsed / SWELL_TRANSITION_MS).clamp(0.0, 1.0) as f32;
    let opacity = |factor: f32| (255.0 * alpha as f32 * factor.clamp(0.0, 1.0)).round() as u8;
    let sprite = |asset: &SkinSprite, pos, scale: f32, fade| {
        let mut spec = centered(pos, asset.logical_size().map(|v| v * unit * scale));
        spec.color[3] = opacity(fade);
        spec
    };
    if transition < 1.0 {
        let x = (warning_x as f32).max(hit_x);
        let pos = [
            x + (center[0] - x) * transition,
            y + (center[1] - y) * transition,
        ];
        let scale = if assets.spinner_warning.is_some() {
            1.0
        } else {
            0.18
        };
        let zoom = 3.0 - (3.0 - scale) * (1.0 - transition).powi(2);
        let warning = assets.spinner_warning.as_ref().unwrap_or(circle);
        target.skin_sprite(warning, sprite(warning, pos, zoom, 1.0 - transition));
    }
    if elapsed <= 0.0 {
        return true;
    }

    let required = object.swell_required_hits.max(1);
    let duration = (base.end_time - base.start_time).max(1) as f64;
    let since_clear = time as f64 - completed_at;
    let fade = (1.0 - (since_clear / SWELL_BODY_FADE_MS).clamp(0.0, 1.0) as f32).powi(2);
    if fade > 0.0 {
        let motion = if let Some(state) = replay {
            Motion::sample(
                state
                    .nodes
                    .iter()
                    .flatten()
                    .filter(|(at, result)| *at <= time as f64 && result.is_hit())
                    .map(|(at, _)| time as f64 - at),
            )
        } else {
            let step = (duration / f64::from(required)).min(50.0);
            Motion::sample(
                (0..required)
                    .map(|i| elapsed - f64::from(i) * step)
                    .take_while(|age| *age >= 0.0),
            )
        };
        let body_alpha = transition * fade;
        let mut body = sprite(
            circle,
            center,
            0.8 + motion.pulse as f32 + 0.05 * (1.0 - fade),
            body_alpha,
        );
        body.rotation = (motion.turns % 2.0 * std::f64::consts::PI) as f32;
        target.skin_sprite(circle, body);
        if let Some(ring) = &assets.spinner_approach_circle {
            let progress = (elapsed / duration).clamp(0.0, 1.0) as f32;
            target.skin_sprite(
                ring,
                sprite(
                    ring,
                    center,
                    (1.86 - 1.76 * progress) * 0.8,
                    body_alpha * 0.8,
                ),
            );
        }

        let count = required.saturating_sub(motion.hits).to_string();
        let pos = [center[0], center[1] + 130.0 * unit];
        let size = unit * (1.0 + 0.6 * motion.count_growth as f32 / required as f32);
        if draw_digits(
            target,
            &skin.common.score_digits,
            &count,
            skin.config.fonts.score_overlap,
            pos,
            TextAlign::Center,
            [size; 2],
            [255, 255, 255, opacity(body_alpha)],
            false,
        )
        .is_none()
        {
            let text = shared_text_sprite(&count, (32.0 * size).round().max(1.0) as u32, [255; 4]);
            target.sprite_opacity(
                &text,
                (pos[0] - text.w as f32 * 0.5).round() as i64,
                (pos[1] - text.h as f32 * 0.5).round() as i64,
                alpha * f64::from(body_alpha),
            );
        }
    }
    if since_clear >= 0.0 && replay.is_none_or(|state| state.end.is_some_and(|(_, r)| r.is_hit())) {
        if let Some(clear) = &assets.spinner_osu {
            let rise = 1.0 - (1.0 - (since_clear / 240.0).min(1.0) as f32).powi(2);
            let pos = [center[0], center[1] - (40.0 + 144.0 * rise) * unit];
            let opacity = ((SWELL_CLEAR_MS - since_clear) / 300.0) as f32;
            target.skin_sprite(clear, sprite(clear, pos, 0.4 + 0.6 * rise, opacity));
        }
    }
    true
}

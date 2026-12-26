//! 通用 HUD 的皮肤血条、分数、准确率及评级贴图。

use super::OverlayCanvas;
use crate::render::scene::{SceneRect, SpriteSpec};
use crate::render::skin::centered;
use crate::render::skin::digits::{draw_digits, TextAlign};
use crate::skin::SkinAnimationMode;

const LEGACY_HEIGHT: f32 = 768.0;
const POSITION_SCALE: f32 = LEGACY_HEIGHT / 480.0;
const DEFAULT_SCOREBAR_FPS: f64 = 60.0;

pub(super) fn draw_health(
    target: &mut impl OverlayCanvas,
    health: f64,
    pulse: f64,
    scale: f64,
) -> bool {
    let Some(skin) = target.skin().cloned() else {
        return false;
    };
    let common = &skin.common;
    if common.scorebar_bg.is_none() && common.scorebar_colour.is_none() {
        return false;
    }
    // 血条贴图按 768 高等比绘制，背景可能包含整幅游玩区域的边框。
    let hud_scale = crate::render::geometry::preview_frame_size(scale).1 as f32 / LEGACY_HEIGHT;
    if hud_scale <= 0.0 {
        return true;
    }
    if let Some(bg) = common.scorebar_bg.as_ref() {
        target.skin_sprite(
            bg,
            top_left([0.0; 2], bg.logical_size().map(|v| v * hud_scale)),
        );
    }
    let Some(colour_anim) = common.scorebar_colour.as_ref() else {
        return true;
    };
    let default_fps = skin
        .config
        .general
        .animation_framerate
        .unwrap_or(DEFAULT_SCOREBAR_FPS);
    let Some(colour) = colour_anim.frame_at(
        target.skin_time_ms() as f64,
        default_fps,
        SkinAnimationMode::Loop,
    ) else {
        return true;
    };

    // 全透明 marker 仍然表示新版血条，两种样式的位置均基于 480 高坐标。
    let modern = common.scorebar_marker.is_some();
    let offset = if modern { [7.5, 7.8] } else { [3.0, 10.0] };
    let [x, y] = offset.map(|v| v * POSITION_SCALE * hud_scale);
    let tint = if modern {
        super::legacy_health_tint(health)
    } else {
        [255; 3]
    };
    let health = health.clamp(0.0, 1.0) as f32;
    // LegacyFill 用首帧的尺寸固定遮罩，动画各帧保留自身尺寸。
    let [w, h] = colour_anim.frames()[0].logical_size();
    let fill_w = w * hud_scale * health;
    let bar_h = h * hud_scale;
    if fill_w > 0.0 && bar_h > 0.0 {
        let mut spec = top_left([x, y], colour.logical_size().map(|v| v * hud_scale));
        spec.color[..3].copy_from_slice(&tint);
        target.skin_sprite_clipped(
            colour,
            spec,
            SceneRect {
                x,
                y,
                width: fill_w,
                height: bar_h,
            },
        );
    }

    if health > 0.0 {
        let marker = common.scorebar_marker.as_ref().or_else(|| {
            if health < 0.2 {
                common
                    .scorebar_kidanger2
                    .as_ref()
                    .or(common.scorebar_kidanger.as_ref())
                    .or(common.scorebar_ki.as_ref())
            } else if health < 0.5 {
                common
                    .scorebar_kidanger
                    .as_ref()
                    .or(common.scorebar_ki.as_ref())
            } else {
                common.scorebar_ki.as_ref()
            }
        });
        if let Some(marker) = marker {
            let [mw, mh] = marker.logical_size();
            let pulse_scale = hud_scale * (1.0 + 0.2 * pulse.clamp(0.0, 1.0) as f32);
            let marker_y = if modern { y + bar_h * 0.5 } else { y };
            let mut spec = centered([x + fill_w, marker_y], [mw * pulse_scale, mh * pulse_scale]);
            spec.color[..3].copy_from_slice(&tint);
            spec.additive = modern && health >= 0.5;
            target.skin_sprite(marker, spec);
        }
    }

    true
}

pub(super) fn draw_score(
    target: &mut impl OverlayCanvas,
    text: &str,
    anchor: [i64; 2],
    scale: f64,
) -> Option<[f32; 2]> {
    let skin = target.skin().cloned()?;
    draw_digits(
        target,
        &skin.common.score_digits,
        text,
        skin.config.fonts.score_overlap,
        anchor.map(|v| v as f32),
        TextAlign::ScoreRight,
        [scale as f32; 2],
        [255; 4],
        false,
    )
}

pub(super) fn draw_rank(
    target: &mut impl OverlayCanvas,
    rank: &str,
    right: f32,
    center_y: f32,
    height: f32,
) -> bool {
    let Some(skin) = target.skin().cloned() else {
        return false;
    };
    let Some(sprite) = skin.common.ranks.get(rank) else {
        return false;
    };
    let [w, h] = sprite.logical_size();
    let [top, bottom] = sprite.glyph_bounds();
    if sprite.transparent || bottom <= top {
        return true;
    }
    let scale = height / (bottom - top);
    let center = [
        right - w * scale * 0.5,
        center_y + (h - top - bottom) * scale * 0.5,
    ];
    target.skin_sprite(sprite, centered(center, [w * scale, h * scale]));
    true
}

fn top_left(position: [f32; 2], size: [f32; 2]) -> SpriteSpec {
    SpriteSpec {
        position,
        origin: [0.0; 2],
        size,
        rotation: 0.0,
        color: [255; 4],
        additive: false,
    }
}

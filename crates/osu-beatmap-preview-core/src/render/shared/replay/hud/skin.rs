//! 通用 HUD 的皮肤贴图绘制: 血条, 分数, 准确度与连击数字.

use super::OverlayCanvas;
use crate::render::scene::{SceneRect, SpriteSpec};
use crate::render::skin::centered;
use crate::render::skin::digits::{draw_digits, TextAlign};
use crate::skin::SkinAnimationMode;

const SCOREBAR_COLOUR_OFFSET: [f32; 2] = [3.0, 10.0];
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
    let Some(colour_anim) = common.scorebar_colour.as_ref() else {
        return false;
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
        return false;
    };

    let hud_scale = scale as f32;
    if hud_scale <= 0.0 {
        return true;
    }

    if let Some(bg) = common.scorebar_bg.as_ref() {
        let [w, h] = bg.logical_size();
        target.skin_sprite(bg, top_left([0.0, 0.0], [w * hud_scale, h * hud_scale]));
    }

    let health = health.clamp(0.0, 1.0) as f32;
    let colour_x = SCOREBAR_COLOUR_OFFSET[0] * hud_scale;
    let colour_y = SCOREBAR_COLOUR_OFFSET[1] * hud_scale;
    let [w, h] = colour.logical_size();
    let bar_w = w * hud_scale;
    let bar_h = h * hud_scale;
    let fill_w = bar_w * health;

    if fill_w > 0.0 && bar_h > 0.0 {
        target.skin_sprite_clipped(
            colour,
            top_left([colour_x, colour_y], [bar_w, bar_h]),
            SceneRect {
                x: colour_x,
                y: colour_y,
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
            target.skin_sprite(
                marker,
                centered(
                    [colour_x + fill_w, colour_y + bar_h * 0.5],
                    [mw * pulse_scale, mh * pulse_scale],
                ),
            );
        }
    }

    true
}

pub(super) fn draw_score(
    target: &mut impl OverlayCanvas,
    text: &str,
    anchor: [i64; 2],
    scale: f64,
) -> Option<f32> {
    let skin = target.skin().cloned()?;
    draw_digits(
        target,
        &skin.common.score_digits,
        text,
        skin.config.fonts.score_overlap,
        anchor.map(|v| v as f32),
        TextAlign::TopRight,
        scale as f32,
        [255; 4],
    )
}

pub(super) fn draw_combo(
    target: &mut impl OverlayCanvas,
    text: &str,
    anchor: [i64; 2],
    center: bool,
    scale: f64,
    color: [u8; 4],
) -> bool {
    let Some(skin) = target.skin().cloned() else {
        return false;
    };
    let align = if center {
        TextAlign::Center
    } else {
        TextAlign::BottomLeft
    };
    let fonts = &skin.config.fonts;
    let candidates = [
        (&skin.common.combo_digits, fonts.combo_overlap),
        (&skin.common.score_digits, fonts.score_overlap),
    ];
    for (digits, overlap) in candidates {
        if draw_digits(
            target,
            digits,
            text,
            overlap,
            anchor.map(|v| v as f32),
            align,
            scale as f32,
            color,
        )
        .is_some()
        {
            return true;
        }
    }
    false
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

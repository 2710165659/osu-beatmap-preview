//! Taiko 皮肤贴图绘制辅助: 轨道, 鼓面, 音符, 滚筒与转盘.

use super::animation_render::{
    gif_row_center_y, gif_row_top, hidden_alpha, judgement_line_x, object_x, AnimationLayout,
    PreparedTaikoHitObject,
};
use super::constants::*;
use crate::render::scene::SpriteSpec;
use crate::render::shared::draw::OverlayCanvas;
use crate::render::skin::centered;
use crate::skin::{Skin, SkinSprite};

const TAIKO_NOTE_BASE_PX: f32 = 128.0;

#[inline]
fn alpha_u8(alpha: f64) -> u8 {
    (alpha.clamp(0.0, 1.0) * 255.0).round() as u8
}

#[inline]
fn sprite_size_by_scale(sprite: &SkinSprite, scale: f32) -> [f32; 2] {
    let [w, h] = sprite.logical_size();
    [w * scale, h * scale]
}

#[inline]
fn tinted_centered(position: [f32; 2], size: [f32; 2], rgb: [u8; 3], alpha: f64) -> SpriteSpec {
    let mut spec = centered(position, size);
    spec.color = [rgb[0], rgb[1], rgb[2], alpha_u8(alpha)];
    spec
}

/// 皮肤是否提供了任意轨道背景或判定目标贴图.
#[cfg(feature = "replay")]
pub(crate) fn has_track_skin(skin: &Skin) -> bool {
    let taiko = &skin.taiko;
    taiko.bar_left.is_some() || taiko.bar_right.is_some() || taiko.hit_target.is_some()
}

/// 绘制 Taiko 轨道背景与判定目标; 有皮肤时按图层替换, 缺失部分与无皮肤共用程序化绘制.
pub(crate) fn draw_track_background(
    target: &mut impl OverlayCanvas,
    layout: &AnimationLayout,
    skin: Option<&Skin>,
) {
    let taiko = skin.map(|skin| &skin.taiko);
    let top = gif_row_top(0, layout);
    let left = layout.playfield_left;
    let panel_width = layout.left_panel_width;
    let row_height = layout.row_height;
    let center_y = gif_row_center_y(0, layout) as f32;

    let bar_left_sprite = taiko.and_then(|taiko| taiko.bar_left.as_ref());
    let bar_left_width = bar_left_sprite.map(|sprite| {
        let [bw, bh] = sprite.logical_size();
        bw * (row_height as f32 / bh.max(1.0))
    });

    let track_left = left + panel_width;
    let right_end = track_left + layout.right_panel_width;
    if let Some(bar_right) = taiko.and_then(|taiko| taiko.bar_right.as_ref()) {
        // 若 bar_left 保持宽高比后窄于 panel_width, 右侧轨道向左延伸以避免缝隙.
        let right_start = bar_left_width
            .map(|w| (left as f32 + w).min(track_left as f32))
            .unwrap_or(track_left as f32);
        let width = (right_end as f32 - right_start).max(1.0);
        let pos = [right_start + width * 0.5, center_y];
        target.skin_sprite(bar_right, centered(pos, [width, row_height as f32]));
    } else {
        target.fill_rect_size(
            track_left,
            top,
            layout.right_panel_width,
            row_height,
            layout.track_background_color,
        );
        let edge =
            crate::render::geometry::scale_stroke_px(1.0, layout.render_scale).clamp(1, row_height);
        target.fill_rect_size(
            track_left,
            top,
            layout.right_panel_width,
            edge,
            layout.track_edge_color,
        );
        target.fill_rect_size(
            track_left,
            top + row_height - edge,
            layout.right_panel_width,
            edge,
            layout.track_edge_color,
        );
    }

    if let Some(bar_left) = bar_left_sprite {
        let width = bar_left_width.unwrap_or(panel_width as f32);
        let mut spec = centered([left as f32, center_y], [width, row_height as f32]);
        spec.origin = [0.0, 0.5];
        target.skin_sprite(bar_left, spec);
    } else {
        target.fill_rect_size(left, top, panel_width, row_height, [30, 30, 30, 255]);
        let stripe = ((panel_width as f64 * 0.12) as i64).max(2);
        target.fill_rect_size(left, top, stripe, row_height, layout.track_accent_color);
        target.fill_rect_size(
            left + panel_width - stripe,
            top,
            stripe,
            row_height,
            layout.track_accent_color,
        );
        let panel_cx = left as f64 + panel_width as f64 / 2.0;
        let panel_cy = top as f64 + row_height as f64 / 2.0;
        let drum_radius = row_height.min(panel_width) as f64 * 0.36;
        target.blend_circle(
            panel_cx,
            panel_cy,
            drum_radius + (1.5 * layout.render_scale).max(0.5),
            [20, 20, 20, 255],
        );
        target.blend_circle(panel_cx, panel_cy, drum_radius, [248, 238, 220, 255]);
        let line_w = crate::render::geometry::scale_stroke_px(2.0, layout.render_scale);
        target.fill_rect_size(
            panel_cx.round() as i64 - line_w / 2,
            (panel_cy - drum_radius).round() as i64,
            line_w,
            (2.0 * drum_radius).round() as i64,
            [180, 165, 135, 255],
        );
    }

    let target_x = judgement_line_x(layout) as f32;
    if let Some(hit_target) = taiko.and_then(|taiko| taiko.hit_target.as_ref()) {
        let scale = layout.normal_note_diameter as f32 / TAIKO_NOTE_BASE_PX;
        target.skin_sprite(
            hit_target,
            centered(
                [target_x, center_y],
                sprite_size_by_scale(hit_target, scale),
            ),
        );
    } else {
        let diameter = layout.normal_note_diameter as f32;
        target.ring(
            [target_x, center_y],
            diameter / 2.0,
            diameter * NOTE_RING_THICKNESS_RATIO as f32,
            layout.judgement_line_color,
        );
    }
}

/// 绘制单个皮肤音符圆盘与 overlay; 无对应贴图时返回 false 以回退默认绘制.
pub(crate) fn draw_note_sprite(
    target: &mut impl OverlayCanvas,
    skin: &Skin,
    is_strong: bool,
    rgb: [u8; 3],
    position: [f32; 2],
    diameter: f32,
    alpha: f64,
) -> bool {
    if alpha <= 0.0 || diameter <= 0.0 {
        return true;
    }
    let taiko = &skin.taiko;
    let base_scale = |sprite: &SkinSprite, is_big_asset: bool| {
        let [w, h] = sprite.logical_size();
        // 大音符贴图本身已是放大尺寸时, 按大音符基准换算以避免二次放大.
        if is_big_asset && w.max(h) > 140.0 {
            diameter / (TAIKO_NOTE_BASE_PX * BIG_NOTE_SCALE as f32)
        } else {
            diameter / TAIKO_NOTE_BASE_PX
        }
    };
    let (base, base_is_big) = if is_strong {
        match taiko.big_circle.as_ref() {
            Some(sprite) => (Some(sprite), true),
            None => (taiko.hit_circle.as_ref(), false),
        }
    } else {
        (taiko.hit_circle.as_ref(), false)
    };
    let Some(base) = base else {
        return false;
    };
    let scale = base_scale(base, base_is_big);
    target.skin_sprite(
        base,
        tinted_centered(position, sprite_size_by_scale(base, scale), rgb, alpha),
    );
    let (overlay, overlay_is_big) = if is_strong {
        match taiko.big_circle_overlay.as_ref() {
            Some(sprite) => (Some(sprite), true),
            None => (taiko.hit_circle_overlay.as_ref(), false),
        }
    } else {
        (taiko.hit_circle_overlay.as_ref(), false)
    };
    if let Some(overlay) = overlay {
        let overlay_scale = base_scale(overlay, overlay_is_big);
        target.skin_sprite(
            overlay,
            tinted_centered(
                position,
                sprite_size_by_scale(overlay, overlay_scale),
                [255, 255, 255],
                alpha,
            ),
        );
    }
    true
}

pub(super) fn draw_drumroll(
    target: &mut impl OverlayCanvas,
    hit_object: &PreparedTaikoHitObject,
    layout: &AnimationLayout,
    snapshot_time: i64,
    skin: &Skin,
) -> bool {
    let taiko = &skin.taiko;
    let base = &hit_object.hit_object;
    let is_big = base.hitsound & HIT_SOUNDS_STRONG != 0;
    let has_head = if is_big {
        taiko.big_circle.is_some() || taiko.hit_circle.is_some()
    } else {
        taiko.hit_circle.is_some()
    };
    if taiko.roll_middle.is_none() && taiko.roll_end.is_none() && !has_head {
        return false;
    }

    let clip_left = judgement_line_x(layout);
    let clip_right = layout.playfield_left + layout.left_panel_width + layout.right_panel_width;
    let ended = snapshot_time >= base.end_time;
    let mut alpha = if hit_object.hidden {
        hidden_alpha(
            base.start_time as f64,
            snapshot_time,
            hit_object.start_multiplier,
            layout.time_range,
        )
    } else {
        1.0
    };
    if ended {
        alpha *= (1.0 - (snapshot_time - base.end_time) as f64 / 100.0).clamp(0.0, 1.0);
    }
    if alpha <= 0.0 {
        return true;
    }

    let start_x = object_x(
        base.start_time as f64,
        snapshot_time as f64,
        hit_object.start_multiplier,
        layout,
    )
    .max(clip_left);
    let end_x = object_x(
        base.end_time as f64,
        snapshot_time as f64,
        hit_object.end_multiplier,
        layout,
    );
    let center_y = gif_row_center_y(0, layout);
    let head_diameter = if is_big {
        layout.big_note_diameter
    } else {
        layout.normal_note_diameter
    };
    let body_ratio = if is_big {
        SWELL_BODY_HEIGHT_RATIO
    } else {
        SPAN_BODY_HEIGHT_RATIO
    };
    let body_height = (head_diameter as f64 * body_ratio).round().max(1.0) as i64;
    let scale = head_diameter as f32 / TAIKO_NOTE_BASE_PX;

    let body_left = start_x.max(clip_left);
    let body_right = end_x.min(clip_right);
    if body_right > body_left {
        if let Some(roll_middle) = &taiko.roll_middle {
            let [_, h] = sprite_size_by_scale(roll_middle, scale);
            let width = (body_right - body_left) as f32;
            let pos = [(body_left + body_right) as f32 * 0.5, center_y as f32];
            target.skin_sprite(
                roll_middle,
                tinted_centered(pos, [width, h], ROLL_COLOR, alpha),
            );
        } else {
            target.fill_rect_size(
                body_left,
                center_y - body_height / 2,
                body_right - body_left,
                body_height,
                [ROLL_COLOR[0], ROLL_COLOR[1], ROLL_COLOR[2], alpha_u8(alpha)],
            );
        }
    }

    if end_x >= clip_left && end_x < clip_right {
        if let Some(roll_end) = &taiko.roll_end {
            let [w, h] = sprite_size_by_scale(roll_end, scale);
            let mut spec =
                tinted_centered([end_x as f32, center_y as f32], [w, h], ROLL_COLOR, alpha);
            spec.origin = [0.0, 0.5];
            target.skin_sprite(roll_end, spec);
        } else {
            target.blend_circle(
                end_x as f64,
                center_y as f64,
                body_height as f64 / 2.0,
                [ROLL_COLOR[0], ROLL_COLOR[1], ROLL_COLOR[2], alpha_u8(alpha)],
            );
        }
    }

    if start_x - head_diameter / 2 <= clip_right
        && !draw_note_sprite(
            target,
            skin,
            is_big,
            ROLL_COLOR,
            [start_x as f32, center_y as f32],
            head_diameter as f32,
            alpha,
        )
    {
        target.blend_circle(
            start_x as f64,
            center_y as f64,
            head_diameter as f64 / 2.0,
            [ROLL_COLOR[0], ROLL_COLOR[1], ROLL_COLOR[2], alpha_u8(alpha)],
        );
    }
    true
}

pub(super) fn draw_swell(
    target: &mut impl OverlayCanvas,
    sprite: &SkinSprite,
    center: [f32; 2],
    diameter: i64,
    alpha: f64,
) {
    let [w, h] = sprite.logical_size();
    let scale = diameter as f32 / w.max(h).max(1.0);
    target.skin_sprite(
        sprite,
        tinted_centered(center, [w * scale, h * scale], [255; 3], alpha),
    );
}

/// 尝试使用皮肤绘制单侧鼓面按下高亮 (`drum_inner` / `drum_outer`, 右侧水平翻转).
pub(crate) fn draw_drum_press_skinned(
    target: &mut impl OverlayCanvas,
    layout: &AnimationLayout,
    skin: &Skin,
    rim: bool,
    right: bool,
    alpha: f64,
) -> bool {
    let sprite = if rim {
        skin.taiko.drum_outer.as_ref()
    } else {
        skin.taiko.drum_inner.as_ref()
    };
    let Some(sprite) = sprite else {
        return false;
    };
    if alpha <= 0.0 {
        return true;
    }
    let scale = if let Some(bar_left) = skin.taiko.bar_left.as_ref() {
        let [_, bh] = bar_left.logical_size();
        layout.row_height as f32 / bh.max(1.0)
    } else {
        layout.row_height as f32 / TAIKO_BASE_HEIGHT as f32
    };
    let drum_x = layout.playfield_left as f32 + layout.left_panel_width as f32 * 0.5;
    let [w, h] = sprite_size_by_scale(sprite, scale);
    let center_y = gif_row_center_y(0, layout) as f32;
    let (size, origin_x) = if rim {
        ([if right { w } else { -w }, h], 0.0)
    } else {
        ([if right { -w } else { w }, h], 1.0)
    };
    let mut spec = tinted_centered([drum_x, center_y], size, [255, 255, 255], alpha);
    spec.origin = [origin_x, 0.5];
    target.skin_sprite(sprite, spec);
    true
}

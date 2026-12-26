//! Taiko 皮肤的轨道、鼓面、音符、连打和转盘绘制。

use crate::render::cpu::modes::taiko::animation_render::{
    gif_row_center_y, gif_row_top, hidden_alpha, judgement_line_x, object_x, AnimationLayout,
    PreparedTaikoHitObject,
};
use crate::render::cpu::modes::taiko::constants::*;
use crate::render::scene::SpriteSpec;
use crate::render::shared::draw::OverlayCanvas;
use crate::render::shared::taiko::beat::TaikoFrame;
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

/// 皮肤是否提供了任意轨道背景或判定目标贴图。
#[cfg(feature = "replay")]
pub(crate) fn has_track_skin(skin: &Skin) -> bool {
    let taiko = &skin.taiko;
    taiko.bar_left.is_some()
        || taiko.bar_right.is_some()
        || taiko.hit_target.is_some()
        || taiko.big_circle.is_some()
        || taiko.hit_0.is_some()
        || taiko.hit_100.is_some()
        || taiko.hit_300.is_some()
        || taiko.bar_right_glow.is_some()
        || taiko.glow.is_some()
}

fn left_width(sprite: &SkinSprite, layout: &AnimationLayout) -> f32 {
    let [w, h] = sprite.logical_size();
    w * (layout.row_height as f32 / h.max(1.0))
}

fn right_bar(layout: &AnimationLayout, left_width: Option<f32>) -> SpriteSpec {
    let track_left = layout.playfield_left + layout.left_panel_width;
    let right_end = track_left + layout.right_panel_width;
    // 左侧贴图比面板窄时，向左延伸右侧轨道，避免缝隙。
    let start = left_width.map_or(track_left as f32, |w| {
        (layout.playfield_left as f32 + w).min(track_left as f32)
    });
    let width = (right_end as f32 - start).max(1.0);
    centered(
        [start + width * 0.5, gif_row_center_y(0, layout) as f32],
        [width, layout.row_height as f32],
    )
}

/// 静态背景可以跨帧复用。皮肤轨道的判定点需在动态光效之后绘制。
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
    let bar_left_width = bar_left_sprite.map(|sprite| left_width(sprite, layout));

    let track_left = left + panel_width;
    if let Some(bar_right) = taiko.and_then(|taiko| taiko.bar_right.as_ref()) {
        target.skin_sprite(bar_right, right_bar(layout, bar_left_width));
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

    if skin.is_none() {
        draw_target(target, layout, None);
    }
}

pub(crate) fn draw_track_effects(
    target: &mut impl OverlayCanvas,
    layout: &AnimationLayout,
    skin: &Skin,
    frame: TaikoFrame<'_>,
) {
    let taiko = &skin.taiko;
    if let Some(bar) = taiko
        .bar_right_glow
        .as_ref()
        .filter(|_| frame.bar_alpha > 0.0)
    {
        let left = taiko
            .bar_left
            .as_ref()
            .map(|sprite| left_width(sprite, layout));
        let mut spec = right_bar(layout, left);
        spec.color[3] = alpha_u8(frame.bar_alpha);
        target.skin_sprite(bar, spec);
    }
    if let Some(glow) = taiko.glow.as_ref().filter(|_| frame.target_alpha > 0.0) {
        let scale = (frame.target_scale * layout.row_height as f64 / TAIKO_BASE_HEIGHT) as f32;
        let center = [
            judgement_line_x(layout) as f32,
            gif_row_center_y(0, layout) as f32,
        ];
        target.skin_sprite(
            glow,
            tinted_centered(
                center,
                sprite_size_by_scale(glow, scale),
                [255, 228, 0],
                frame.target_alpha,
            ),
        );
    }
}

pub(crate) fn draw_target(
    target: &mut impl OverlayCanvas,
    layout: &AnimationLayout,
    taiko: Option<&crate::skin::TaikoSkinAssets>,
) {
    let center_y = gif_row_center_y(0, layout) as f32;
    let target_x = judgement_line_x(layout) as f32;
    if let Some(taiko) = taiko.filter(|t| t.hit_target.is_some() || t.big_circle.is_some()) {
        let scale = layout.row_height as f32 / TAIKO_BASE_HEIGHT as f32;
        for (sprite, factor, alpha) in [
            (&taiko.hit_target, 0.83, 0.47),
            (&taiko.big_circle, 0.8, 0.22),
        ] {
            if let Some(sprite) = sprite {
                target.skin_sprite(
                    sprite,
                    tinted_centered(
                        [target_x, center_y],
                        sprite_size_by_scale(sprite, scale * factor),
                        [255; 3],
                        alpha,
                    ),
                );
            }
        }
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

pub(crate) struct NoteSprite {
    pub strong: bool,
    pub color: [u8; 3],
    pub position: [f32; 2],
    pub diameter: f32,
    pub alpha: f64,
}

/// 底图和外框分别按 128 像素基准居中。Kiai 只叠加到底图，外框保持原色。
pub(crate) fn draw_note_sprite(
    target: &mut impl OverlayCanvas,
    skin: &Skin,
    note: NoteSprite,
    frame: TaikoFrame<'_>,
    start_time: f64,
) -> bool {
    let taiko = &skin.taiko;
    let (base, overlay) = if note.strong {
        (
            taiko.big_circle.as_ref().or(taiko.hit_circle.as_ref()),
            taiko
                .big_circle_overlay
                .as_ref()
                .or(taiko.hit_circle_overlay.as_ref()),
        )
    } else {
        (taiko.hit_circle.as_ref(), taiko.hit_circle_overlay.as_ref())
    };
    let Some(base) = base else {
        return false;
    };
    if note.alpha <= 0.0 || note.diameter <= 0.0 {
        return true;
    }
    let spec = |sprite: &SkinSprite, rgb| {
        let [w, h] = sprite.logical_size();
        let scale = note.diameter / TAIKO_NOTE_BASE_PX * (160.0 / w.max(h)).min(1.0);
        tinted_centered(note.position, [w * scale, h * scale], rgb, note.alpha)
    };
    let mut base_spec = spec(base, note.color);
    target.skin_sprite(base, base_spec);
    if frame.legacy_flash > 0.0 {
        base_spec.additive = true;
        base_spec.color[3] = alpha_u8(note.alpha * frame.legacy_flash);
        target.skin_sprite(base, base_spec);
    }
    if let Some(animation) = overlay {
        let frames = animation.frames();
        let sprite = frames
            .get(frame.overlay_index(start_time))
            .unwrap_or(&frames[0]);
        target.skin_sprite(sprite, spec(sprite, [255; 3]));
    }
    true
}

pub(crate) fn draw_drumroll(
    target: &mut impl OverlayCanvas,
    hit_object: &PreparedTaikoHitObject,
    layout: &AnimationLayout,
    frame: TaikoFrame<'_>,
    skin: &Skin,
) -> bool {
    let snapshot_time = frame.time;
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
            NoteSprite {
                strong: is_big,
                color: ROLL_COLOR,
                position: [start_x as f32, center_y as f32],
                diameter: head_diameter as f32,
                alpha,
            },
            frame,
            base.start_time as f64,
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

pub(crate) fn draw_swell(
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

/// 尝试使用皮肤绘制单侧鼓面按下高亮 (`drum_inner` / `drum_outer`，右侧水平翻转)。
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::{
        scene::{DrawCommand, FrameSceneBuilder},
        shared::taiko::beat::BeatTimeline,
        Img,
    };
    use crate::skin::SkinAnimation;
    use std::sync::Arc;

    #[test]
    fn taiko_flash_is_below_the_animated_overlay_on_cpu_and_scene() {
        let beats = BeatTimeline::new(&[crate::domain::models::TimingPoint {
            time: 0.0,
            beat_length: 500.0,
            uninherited: true,
            kiai_mode: true,
            meter: 4,
            omit_first_bar_line: false,
            sample_set: 0,
            sample_index: 0,
            sample_volume: 100,
        }]);
        let sprite = |color| SkinSprite::new(Arc::new(Img::new(128, 128, color)), false);
        let mut skin = Skin::default();
        skin.taiko.hit_circle = Some(sprite([255; 4]));
        let mut overlay = Img::new(128, 128, [0; 4]);
        overlay.fill_rect_size(0, 0, 128, 16, [255; 4]);
        let border = SkinSprite::new(Arc::new(overlay), false);
        skin.taiko.hit_circle_overlay = Some(SkinAnimation::new(
            vec![sprite([0; 4]), border.clone()],
            None,
        ));
        let note = || NoteSprite {
            position: [32.0; 2],
            diameter: 64.0,
            alpha: 1.0,
            color: [100; 3],
            strong: true,
        };
        let frame = beats.frame(1000, 50, None);
        let mut image = Img::new(64, 64, [0; 4]);
        draw_note_sprite(&mut image, &skin, note(), frame, 1000.0);
        assert_eq!(image.get(32, 4), [255; 4]);
        assert!(image.get(32, 32)[0] > 100);
        let mut builder = FrameSceneBuilder::new(64, 64, 1000);
        draw_note_sprite(&mut builder, &skin, note(), frame, 1000.0);
        let scene = builder.finish();
        assert!(matches!(scene.commands.as_ref(),[
            DrawCommand::TransformedSprite {additive:false,..},
            DrawCommand::TransformedSprite {additive:true,..},
            DrawCommand::TransformedSprite {resource,additive:false,..}
        ] if Arc::ptr_eq(&scene.resources[resource], &border.image)));
    }
}

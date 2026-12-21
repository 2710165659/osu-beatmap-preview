//! Mania 皮肤绘制辅助 (共享 OverlayCanvas, 供 WGPU 场景与 CPU 画布复用).

#[cfg(feature = "replay")]
use crate::gameplay::events::HitResult;
use crate::render::canvas::Rgba;
use crate::render::geometry::scale_px;
use crate::render::scene::{SceneRect, SpriteSpec};
use crate::render::shared::draw::OverlayCanvas;
use crate::render::shared::mania::notes::{NoteColors, NoteParts, NotePosition};
use crate::render::skin::centered;
use crate::render::visibility::ManiaHidden;
use crate::skin::{ManiaColumnAssets, Skin, SkinAnimation, SkinAnimationMode, SkinSprite};

use super::layout::{LaneActivity, ManiaResolvedSkin, LIGHTING_N_DURATION_MS};

fn column_assets(skin: &Skin, lane: usize) -> Option<&ManiaColumnAssets> {
    skin.mania.columns.get(lane)
}

fn frame_from(
    anim: &SkinAnimation,
    time_ms: f64,
    fps: f64,
    mode: SkinAnimationMode,
) -> Option<&SkinSprite> {
    anim.frame_at(time_ms, fps, mode)
}

pub(crate) fn draw_barlines(
    scene: &mut impl OverlayCanvas,
    resolved: &ManiaResolvedSkin,
    positions: &[f64],
    snapshot: f64,
    ppu: f64,
) {
    if resolved.barline_height <= 0.0 || resolved.barline_color[3] == 0 {
        return;
    }
    let l = &resolved.layout;
    let height = ((resolved.barline_height * resolved.unit_scale).round() as i64)
        .clamp(1, l.playfield_height.max(1));
    let range = (l.playfield_height + height) as f64 / ppu;
    let first = positions.partition_point(|&pos| pos < snapshot - range);
    for &pos in &positions[first..] {
        if pos > snapshot + range {
            break;
        }
        let y = resolved.y_at(pos, snapshot, ppu) - height / 2;
        let top = y.max(l.playfield_top);
        let bottom = (y + height).min(l.playfield_top + l.playfield_height);
        if bottom > top {
            scene.fill_rect_size(
                l.playfield_left + l.left_panel_width,
                top,
                l.lane_area_width,
                bottom - top,
                resolved.barline_color,
            );
        }
    }
}

/// 绘制 Mania 舞台背景、列底色、分隔线、左右边框和判定线。
pub(crate) fn draw_stage_background(
    scene: &mut impl OverlayCanvas,
    skin: &Skin,
    resolved: &ManiaResolvedSkin,
) {
    let l = &resolved.layout;
    let left = l.playfield_left;
    let top = l.playfield_top;
    let lane_left = left + l.left_panel_width;
    let lane_right = lane_left + l.lane_area_width;

    // 先铺轨道区域底色, 仅含 HUD 皮肤或存在列间距时仍与无皮肤回退一致.
    scene.fill_rect_size(
        lane_left,
        top,
        l.lane_area_width,
        l.playfield_height,
        l.lane_background,
    );

    for (lane, &width) in l.column_widths.iter().enumerate() {
        scene.fill_rect_size(
            lane_left + l.column_left_offsets[lane],
            top,
            width,
            l.playfield_height,
            resolved.column_colors[lane],
        );
    }

    for (i, &line_w) in resolved.column_line_widths.iter().enumerate() {
        if line_w <= 0 {
            continue;
        }
        let x = if i == 0 {
            lane_left
        } else if i < l.column_left_offsets.len() {
            lane_left + l.column_left_offsets[i - 1] + l.column_widths[i - 1]
        } else {
            lane_right - line_w
        };
        scene.fill_rect_size(
            x,
            top,
            line_w,
            l.playfield_height,
            resolved.column_line_color,
        );
    }

    if let Some(sprite) = &skin.mania.stage_left {
        let [sw, sh] = sprite.logical_size();
        let h = l.playfield_height as f32;
        let w = if sh > 0.0 {
            sw * (h / sh)
        } else {
            sw * resolved.unit_scale
        };
        scene.skin_sprite(
            sprite,
            SpriteSpec {
                position: [lane_left as f32, top as f32],
                origin: [1.0, 0.0],
                size: [w, h],
                rotation: 0.0,
                color: [255; 4],
                additive: false,
            },
        );
    } else {
        scene.fill_rect_size(
            left,
            top,
            l.left_panel_width,
            l.playfield_height,
            l.left_panel_background,
        );
    }

    if let Some(sprite) = &skin.mania.stage_right {
        let [sw, sh] = sprite.logical_size();
        let h = l.playfield_height as f32;
        let w = if sh > 0.0 {
            sw * (h / sh)
        } else {
            sw * resolved.unit_scale
        };
        scene.skin_sprite(
            sprite,
            SpriteSpec {
                position: [lane_right as f32, top as f32],
                origin: [0.0, 0.0],
                size: [w, h],
                rotation: 0.0,
                color: [255; 4],
                additive: false,
            },
        );
    } else {
        scene.fill_rect_size(
            lane_right,
            top,
            l.left_panel_width,
            l.playfield_height,
            l.left_panel_background,
        );
    }

    let hit_y = resolved.hit_y() as f32;
    if let Some(sprite) = &skin.mania.stage_hint {
        let [_, sh] = sprite.logical_size();
        let h = (sh * resolved.unit_scale).max(1.0);
        scene.skin_sprite(
            sprite,
            centered(
                [(lane_left + l.lane_area_width / 2) as f32, hit_y],
                [l.lane_area_width as f32, h],
            ),
        );
    } else if resolved.judgement_line {
        scene.blend_line(
            lane_left as f64,
            hit_y as f64,
            lane_right as f64,
            hit_y as f64,
            (2.0 * l.render_scale).max(1.0),
            resolved.judgement_line_color,
        );
    }
}

/// 舞台前景盖住音符与按键，判定和打击光效仍绘制在上层。
pub(crate) fn draw_stage_foreground(
    scene: &mut impl OverlayCanvas,
    skin: &Skin,
    resolved: &ManiaResolvedSkin,
) {
    let Some(sprite) = &skin.mania.stage_bottom else {
        return;
    };
    let l = &resolved.layout;
    let [width, height] = sprite.logical_size();
    let x = (l.playfield_left + l.left_panel_width) as f32 + l.lane_area_width as f32 * 0.5;
    let (y, origin) = if resolved.upside_down {
        (l.playfield_top, 0.0)
    } else {
        (l.playfield_top + l.playfield_height, 1.0)
    };
    let mut spec = centered(
        [x, y as f32],
        [width * resolved.unit_scale, height * resolved.unit_scale],
    );
    spec.origin[1] = origin;
    scene.skin_sprite(sprite, spec);
}

/// 绘制各列按键 (抬起/按下) 以及按下时的 `stage_light`.
pub(crate) fn draw_keys(
    scene: &mut impl OverlayCanvas,
    skin: &Skin,
    resolved: &ManiaResolvedSkin,
    pressed_mask: u32,
    palette: &[Rgba],
    fallback_press_highlight: bool,
) {
    let l = &resolved.layout;
    let lane_left = l.playfield_left + l.left_panel_width;
    let top = l.playfield_top;
    let bottom = top + l.playfield_height;
    let hit_y = resolved.hit_y();
    let light_y = resolved
        .light_position
        .map(|pos| {
            let offset = (pos * resolved.unit_scale).round() as i64;
            if resolved.upside_down {
                bottom - offset
            } else {
                top + offset
            }
        })
        .unwrap_or(hit_y);

    for (lane, &col_w) in l.column_widths.iter().enumerate() {
        let pressed = (pressed_mask & (1u32 << lane)) != 0;
        let x = lane_left + l.column_left_offsets[lane];
        let cx = x as f32 + col_w as f32 * 0.5;

        if pressed {
            if let Some(light) = &skin.mania.stage_light {
                let [_, sh] = light.logical_size();
                let h = sh * resolved.unit_scale;
                let (origin_y, size_h) = if resolved.upside_down {
                    (0.0, -h)
                } else {
                    (1.0, h)
                };
                scene.skin_sprite(
                    light,
                    SpriteSpec {
                        position: [cx, light_y as f32],
                        origin: [0.5, origin_y],
                        size: [col_w as f32, size_h],
                        rotation: 0.0,
                        color: resolved.light_colors[lane],
                        additive: true,
                    },
                );
            }
        }

        let col = column_assets(skin, lane);
        let key_sprite = if pressed {
            col.and_then(|c| c.key_down.as_ref().or(c.key.as_ref()))
        } else {
            col.and_then(|c| c.key.as_ref())
        };

        if let Some(sprite) = key_sprite {
            let [_, sh] = sprite.logical_size();
            // 按键仅横向铺满列宽, 纵向使用皮肤贴图的 768 基准而非 ini 的 480 坐标.
            let h = sh * (l.playfield_height as f32 / 768.0);
            let (y, origin_y, size_h) = if resolved.upside_down {
                let flip = if resolved.key_flip_when_upside_down {
                    -1.0
                } else {
                    1.0
                };
                (top as f32, if flip < 0.0 { 1.0 } else { 0.0 }, h * flip)
            } else {
                (bottom as f32, 1.0, h)
            };
            scene.skin_sprite(
                sprite,
                SpriteSpec {
                    position: [cx, y],
                    origin: [0.5, origin_y],
                    size: [col_w as f32, size_h],
                    rotation: 0.0,
                    color: [255; 4],
                    additive: false,
                },
            );
        } else if pressed && fallback_press_highlight {
            let color = palette[lane.min(palette.len() - 1)];
            scene.fill_rect_size(
                x,
                hit_y - scale_px(6.0, l.render_scale),
                col_w,
                scale_px(8.0, l.render_scale),
                [color[0], color[1], color[2], 180],
            );
        }
    }
}

fn cover_alpha(
    hidden: Option<&ManiaHidden>,
    resolved: &ManiaResolvedSkin,
    y: i64,
    base_alpha: u8,
) -> u8 {
    match hidden {
        Some(h) => {
            let a = h.alpha_at(resolved.hidden_sample_y(y));
            (u16::from(a) * u16::from(base_alpha) / 255) as u8
        }
        None => base_alpha,
    }
}

/// 将滚动舞台坐标和可见性传给共享的音符绘制逻辑。
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_note_scene(
    scene: &mut impl OverlayCanvas,
    skin: &Skin,
    resolved: &ManiaResolvedSkin,
    lane: usize,
    object: &crate::model::ManiaHitObject,
    pos: NotePosition,
    colors: NoteColors,
    hidden: Option<&ManiaHidden>,
    time_ms: f64,
) {
    let l = &resolved.layout;
    let clip = SceneRect {
        x: (l.playfield_left + l.left_panel_width + l.column_left_offsets[lane]) as f32,
        y: l.playfield_top as f32,
        width: l.column_widths[lane] as f32,
        height: l.playfield_height as f32,
    };
    let held_ms = if Some(pos.start) != pos.head {
        time_ms - object.start_time as f64
    } else {
        0.0
    };
    let parts = NoteParts::new(
        column_assets(skin, lane),
        object.is_long_note,
        time_ms,
        resolved.anim_fps,
        held_ms,
    );
    resolved.notes[lane].draw(scene, clip, &parts, pos, colors, |y, a| {
        cover_alpha(hidden, resolved, y, a)
    });
}

/// 统一绘制所有列的 `LightingN` 与 `LightingL`; 若皮肤未提供任一光效则返回 `false`.
pub(crate) fn draw_lighting_effects(
    scene: &mut impl OverlayCanvas,
    skin: &Skin,
    resolved: &ManiaResolvedSkin,
    activity: &LaneActivity,
    time_ms: f64,
) -> bool {
    if skin.mania.lighting_n.is_none() && skin.mania.lighting_l.is_none() {
        return false;
    }
    for lane in 0..activity.lane_count() {
        if let Some(age) = activity
            .latest_hit_age(lane, time_ms)
            .filter(|&age| age < LIGHTING_N_DURATION_MS)
        {
            draw_lighting_n(scene, skin, resolved, lane, age);
        }
        if let Some(elapsed) = activity.active_hold_elapsed(lane, time_ms) {
            draw_lighting_l(scene, skin, resolved, lane, elapsed);
        }
    }
    true
}

fn draw_lighting_n(
    scene: &mut impl OverlayCanvas,
    skin: &Skin,
    resolved: &ManiaResolvedSkin,
    lane: usize,
    age_ms: f64,
) {
    let Some(anim) = &skin.mania.lighting_n else {
        return;
    };
    let Some(sprite) = frame_from(anim, age_ms, resolved.light_fps, SkinAnimationMode::Hide) else {
        return;
    };
    let l = &resolved.layout;
    let cx = (l.playfield_left + l.left_panel_width + l.column_left_offsets[lane]) as f32
        + l.column_widths[lane] as f32 * 0.5;
    let [sw, sh] = sprite.logical_size();
    let scale = resolved.lighting_n_widths[lane]
        .filter(|_| sw > 0.0)
        .map_or(resolved.unit_scale, |w| (w * resolved.unit_scale) / sw);
    let alpha = ((1.0 - age_ms / LIGHTING_N_DURATION_MS).clamp(0.0, 1.0) * 255.0).round() as u8;
    let mut spec = centered([cx, resolved.hit_y() as f32], [sw * scale, sh * scale]);
    spec.color = [255, 255, 255, alpha];
    spec.additive = true;
    scene.skin_sprite(sprite, spec);
}

fn draw_lighting_l(
    scene: &mut impl OverlayCanvas,
    skin: &Skin,
    resolved: &ManiaResolvedSkin,
    lane: usize,
    elapsed_ms: f64,
) {
    let Some(anim) = &skin.mania.lighting_l else {
        return;
    };
    let Some(sprite) = frame_from(
        anim,
        elapsed_ms,
        resolved.light_fps,
        SkinAnimationMode::Loop,
    ) else {
        return;
    };
    let l = &resolved.layout;
    let cx = (l.playfield_left + l.left_panel_width + l.column_left_offsets[lane]) as f32
        + l.column_widths[lane] as f32 * 0.5;
    let [sw, sh] = sprite.logical_size();
    let scale = resolved.lighting_l_widths[lane]
        .filter(|_| sw > 0.0)
        .map_or(resolved.unit_scale, |w| (w * resolved.unit_scale) / sw);
    let mut spec = centered([cx, resolved.hit_y() as f32], [sw * scale, sh * scale]);
    spec.additive = true;
    scene.skin_sprite(sprite, spec);
}

/// 绘制 Mania 专属判定动画; 若当前判定无皮肤素材返回 `false`, 由调用方回退默认绘制.
#[cfg(feature = "replay")]
pub(crate) fn draw_judgement_scene(
    scene: &mut impl OverlayCanvas,
    skin: &Skin,
    resolved: &ManiaResolvedSkin,
    result: HitResult,
    center: [i64; 2],
    age_ms: f64,
) -> bool {
    let anim = match result {
        HitResult::Perfect => skin.mania.hit_300g.as_ref().or(skin.mania.hit_300.as_ref()),
        HitResult::Great => skin.mania.hit_300.as_ref(),
        HitResult::Good => skin.mania.hit_200.as_ref(),
        HitResult::Ok => skin.mania.hit_100.as_ref(),
        HitResult::Meh => skin.mania.hit_50.as_ref(),
        HitResult::Miss => skin.mania.hit_0.as_ref(),
        _ => return false,
    };
    let Some(anim) = anim else {
        return false;
    };
    let Some(curve) = crate::render::shared::mania::feedback::animation(result, age_ms) else {
        return true;
    };
    if curve.alpha <= 0.0 {
        return true;
    }
    let Some(sprite) = frame_from(anim, age_ms, resolved.anim_fps, SkinAnimationMode::HoldLast)
    else {
        return true;
    };
    let [sw, sh] = sprite.logical_size();
    let scale = resolved.unit_scale * curve.scale as f32;
    let alpha = (curve.alpha.clamp(0.0, 1.0) * 255.0).round() as u8;
    let mut spec = centered(
        [center[0] as f32, center[1] as f32],
        [sw * scale, sh * scale],
    );
    spec.rotation = curve.rotation as f32;
    spec.color = [255, 255, 255, alpha];
    scene.skin_sprite(sprite, spec);
    true
}

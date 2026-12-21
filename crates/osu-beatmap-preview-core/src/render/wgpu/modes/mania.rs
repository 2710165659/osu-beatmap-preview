//! Mania WGPU 实时帧源准备。

pub(crate) mod layout;
pub(crate) mod skin;

use std::sync::{Arc, Mutex};

use crate::domain::errors::{PreviewError, Result};
use crate::domain::models::Beatmap;
use crate::domain::mods::ModSettings;
use crate::domain::parser::round_half_even;
use crate::render::canvas::{Img, Rgba};
use crate::render::cpu::modes::mania::animation::{
    build_scroll_map, build_video_layout, compute_time_range, mania_flashlight, mania_note_cover,
    mania_visibility_timeline, visible_pos_window,
};
use crate::render::cpu::modes::mania::hit_flash::HitFlashes;
use crate::render::cpu::modes::mania::skin::load_mania_skin_config;
use crate::render::cpu::modes::mania::{
    apply_hold_off_mod, apply_inverse_mod, apply_mirror_mod, build_sv_changes, darken,
    is_native_mania, mania_objects, resolve_key_count,
};
use crate::render::geometry::{GameMode, OutputFormat};
use crate::render::scene::{FrameSceneBuilder, SceneRect};
use crate::render::shared::mania::notes::NoteColors;
use crate::render::text::render_text_sprite;
use crate::render::wgpu::RealtimeFrameSource;
use crate::skin::Skin;

#[cfg(feature = "replay")]
pub fn prepare_replay(
    prepared: Arc<crate::replay::preparation::mania::PreparedMania>,
    gameplay: Arc<crate::gameplay::timeline::GameplayTimeline>,
    font: Option<crate::render::shared::replay::font::ArgonFont>,
    dimensions: (u32, u32),
) -> Result<RealtimeFrameSource> {
    prepare_replay_with_skin(prepared, gameplay, font, dimensions, None)
}

#[cfg(feature = "replay")]
pub fn prepare_replay_with_skin(
    prepared: Arc<crate::replay::preparation::mania::PreparedMania>,
    gameplay: Arc<crate::gameplay::timeline::GameplayTimeline>,
    font: Option<crate::render::shared::replay::font::ArgonFont>,
    dimensions: (u32, u32),
    skin: Option<&Arc<Skin>>,
) -> Result<RealtimeFrameSource> {
    let plan = crate::render::shared::mania::replay::ReplayRenderPlan::new_with_skin(
        prepared,
        gameplay,
        font,
        Some(dimensions),
        skin.map(Arc::as_ref),
    )?;
    Ok(RealtimeFrameSource::new_with_skin(
        GameMode::Mania,
        move |time, skin| {
            let mut scene =
                FrameSceneBuilder::new(dimensions.0, dimensions.1, time).with_skin(skin);
            plan.draw_scene(&mut scene, time);
            plan.draw_scene_overlay(&mut scene, time);
            Ok(scene.finish())
        },
    ))
}

/// 为 Mania 会话预计算 SV 距离轴和物件位置，seek 时只做二分裁剪与绘制。
pub fn prepare_realtime(
    beatmap: &Beatmap,
    mods: Option<&ModSettings>,
) -> Result<RealtimeFrameSource> {
    prepare_realtime_with_skin(beatmap, mods, None)
}

pub fn prepare_realtime_with_skin(
    beatmap: &Beatmap,
    mods: Option<&ModSettings>,
    initial_skin: Option<&Arc<Skin>>,
) -> Result<RealtimeFrameSource> {
    let key_count = resolve_key_count(beatmap)?;
    let palette = crate::render::cpu::modes::mania::lane_palette(key_count);
    let original_objects = mania_objects(beatmap);
    let mut hit_objects = original_objects.clone();
    if mods.is_some_and(|value| value.inverse) {
        hit_objects = apply_inverse_mod(&hit_objects, &beatmap.timing_points);
    }
    if mods.is_some_and(|value| value.hold_off) {
        hit_objects = apply_hold_off_mod(&hit_objects);
    }
    if mods.is_some_and(|m| m.mirror) {
        apply_mirror_mod(&mut hit_objects, key_count);
    }
    if hit_objects.is_empty() {
        return Err(PreviewError::render("mania beatmap has no hit objects"));
    }
    let hidden = mods.is_some_and(|mods| mods.hidden);
    let fade_in = mods.is_some_and(|mods| mods.fade_in);
    let flashlight = mods.is_some_and(|mods| mods.flashlight);
    let visibility = (hidden || fade_in || flashlight)
        .then(|| mania_visibility_timeline(&hit_objects, &beatmap.break_periods));
    let speed = mods.map_or(1.0, |value| value.speed_multiplier);
    let skin_config = load_mania_skin_config(key_count, OutputFormat::Mp4);
    // 与 MP4 导出用同一套画布布局：物件层就是 16:9 画布本身，
    // 否则 FL 遮罩只盖住舞台区域，合成阶段补出的背景不会被压暗。
    let layout = build_video_layout(&skin_config, OutputFormat::Mp4);
    let hit_flashes = crate::config::current()
        .render
        .mania
        .mp4
        .style
        .SHOW_HIT_FLASH
        .then(|| HitFlashes::new(&hit_objects, &palette, &layout));
    let native_mania = is_native_mania(beatmap);
    let cs_mode = mods.is_some_and(|value| value.cs_override);
    let scroll_map = build_scroll_map(beatmap, &original_objects, cs_mode, native_mania);
    let time_range = compute_time_range(
        speed,
        skin_config.hit_position,
        crate::render::cpu::modes::mania::constants::DEFAULT_SCROLL_SPEED,
    );
    let pixels_per_scroll_unit = layout.scroll_length as f64 / time_range;
    let last = original_objects
        .iter()
        .map(|object| object.end_time)
        .max()
        .unwrap_or(0);
    let sv_changes = if cs_mode
        || !native_mania
        || !crate::config::current()
            .render
            .mania
            .mp4
            .style
            .SHOW_SV_LABEL
    {
        Vec::new()
    } else {
        build_sv_changes(&beatmap.timing_points, last + round_half_even(time_range))
    };
    let sv_positions = sv_changes
        .iter()
        .map(|&(time, _)| scroll_map.position_at(time as f64))
        .collect::<Vec<_>>();
    let hold_colors = palette
        .iter()
        .map(|&color| darken(color, 0.5))
        .collect::<Vec<Rgba>>();
    let barlines = scroll_map.barlines(beatmap, &hit_objects);
    let pos_start = hit_objects
        .iter()
        .map(|object| scroll_map.position_at(object.start_time as f64))
        .collect::<Vec<_>>();
    let pos_end = hit_objects
        .iter()
        .map(|object| scroll_map.position_at(object.end_time as f64))
        .collect::<Vec<_>>();
    let max_hold_position = pos_start
        .iter()
        .zip(&pos_end)
        .map(|(&start, &end)| (end - start).max(0.0))
        .fold(0.0_f64, f64::max);
    let sv_sprites = sv_changes
        .iter()
        .zip(&sv_positions)
        .map(|(&(_, sv), &position)| {
            let label = crate::render::cpu::modes::mania::format_sv_label(sv);
            let image = render_text_sprite(&label, layout.sv_font_size, [255, 255, 255, 255]);
            (position, Arc::new(image))
        })
        .collect::<Vec<(f64, Arc<Img>)>>();
    let mut activity = layout::LaneActivity::new(key_count as usize);
    for obj in &hit_objects {
        let lane = (obj.lane.max(0) as usize).min(key_count as usize - 1);
        activity.push_hit(lane, obj.start_time as f64);
        if obj.is_long_note {
            activity.push_hold(lane, obj.start_time as f64, obj.end_time as f64);
        }
    }
    activity.finish();
    let skin_cache = Mutex::new(initial_skin.map(|ext| {
        let (resolved, ppu) =
            layout::ManiaResolvedSkin::resolve_realtime(ext, key_count, &skin_config, speed);
        (Arc::downgrade(ext), resolved, ppu)
    }));
    Ok(RealtimeFrameSource::new_with_skin(
        GameMode::Mania,
        move |absolute_time_ms, active_skin| {
            let snapshot_pos = scroll_map.position_at(absolute_time_ms as f64);
            if let Some(ext) = active_skin {
                let (resolved, ppu) = {
                    let mut cache = skin_cache.lock().expect("mania skin cache poisoned");
                    let hit = cache.as_ref().and_then(|(weak, resolved, ppu)| {
                        weak.upgrade()
                            .filter(|cached| Arc::ptr_eq(cached, ext))
                            .map(|_| (Arc::clone(resolved), *ppu))
                    });
                    if let Some(pair) = hit {
                        pair
                    } else {
                        let (resolved, ppu) = layout::ManiaResolvedSkin::resolve_realtime(
                            ext,
                            key_count,
                            &skin_config,
                            speed,
                        );
                        *cache = Some((Arc::downgrade(ext), Arc::clone(&resolved), ppu));
                        (resolved, ppu)
                    }
                };
                let sl = &resolved.layout;
                let mut scene = FrameSceneBuilder::new(
                    sl.image_width as u32,
                    sl.image_height as u32,
                    absolute_time_ms,
                )
                .with_skin(Some(ext));
                let t = absolute_time_ms as f64;
                let pressed_mask = activity.pressed_mask(t);
                skin::draw_stage_background(&mut scene, ext, &resolved);
                skin::draw_barlines(&mut scene, &resolved, &barlines, snapshot_pos, ppu);
                draw_sv_scene_skinned(&mut scene, &sv_sprites, snapshot_pos, &resolved, ppu);
                if resolved.keys_under_notes {
                    skin::draw_keys(&mut scene, ext, &resolved, pressed_mask, &palette, false);
                }
                let note_cover = (hidden || fade_in)
                    .then(|| {
                        visibility
                            .as_ref()
                            .map(|tl| mania_note_cover(tl, absolute_time_ms, sl, fade_in))
                    })
                    .flatten();
                let (lo_pos, hi_pos) = visible_pos_window(snapshot_pos, sl, ppu, max_hold_position);
                let first_visible = pos_start.partition_point(|&position| position < lo_pos);
                for index in first_visible..hit_objects.len() {
                    if pos_start[index] > hi_pos {
                        break;
                    }
                    let obj = &hit_objects[index];
                    let lane = (obj.lane.max(0) as usize).min(sl.column_widths.len() - 1);
                    if t >= obj.end_time as f64 {
                        continue;
                    }
                    let start = pos_start[index];
                    skin::draw_note_scene(
                        &mut scene,
                        ext,
                        &resolved,
                        lane,
                        obj,
                        resolved.note_position(
                            start,
                            start.max(snapshot_pos),
                            pos_end[index],
                            snapshot_pos,
                            ppu,
                        ),
                        NoteColors {
                            tint: [255; 4],
                            head: palette[lane],
                            body: hold_colors[lane],
                        },
                        note_cover.as_ref(),
                        t,
                    );
                }
                if !resolved.keys_under_notes {
                    skin::draw_keys(&mut scene, ext, &resolved, pressed_mask, &palette, false);
                }
                skin::draw_stage_foreground(&mut scene, ext, &resolved);
                if !skin::draw_lighting_effects(&mut scene, ext, &resolved, &activity, t) {
                    if let Some(flashes) = &hit_flashes {
                        flashes.draw_scene(&mut scene, absolute_time_ms, sl.playfield_left, sl);
                    }
                }
                if flashlight {
                    if let Some(timeline) = &visibility {
                        mania_flashlight(timeline, absolute_time_ms, sl, sl.playfield_left)
                            .draw_scene(
                                &mut scene,
                                crate::render::geometry::PixelRect {
                                    x: 0,
                                    y: 0,
                                    width: sl.image_width,
                                    height: sl.image_height,
                                },
                            );
                    }
                }
                return Ok(scene.finish());
            }
            let left = layout.playfield_left;
            let mut scene = FrameSceneBuilder::new(
                layout.image_width as u32,
                layout.image_height as u32,
                absolute_time_ms,
            );
            draw_background_scene(&mut scene, left, &layout);
            draw_sv_scene(
                &mut scene,
                &sv_sprites,
                left,
                snapshot_pos,
                &layout,
                pixels_per_scroll_unit,
            );
            let mut notes = (hidden || fade_in).then(|| {
                // 每个键道单独裁切，左右各保留一列透明像素。小数倍率下 GPU 的
                // 双线性采样需要这两列，直接拉伸一列会改变音符边缘的透明度。
                (0..key_count as usize)
                    .map(|lane| {
                        Img::new(
                            (layout.column_widths[lane] - layout.note_side_padding * 2 + 2) as u32,
                            layout.image_height as u32,
                            [0; 4],
                        )
                    })
                    .collect::<Vec<_>>()
            });
            let (lo_pos, hi_pos) = visible_pos_window(
                snapshot_pos,
                &layout,
                pixels_per_scroll_unit,
                max_hold_position,
            );
            let first_visible = pos_start.partition_point(|&position| position < lo_pos);
            for index in first_visible..hit_objects.len() {
                if pos_start[index] > hi_pos {
                    break;
                }
                visit_hit_object_rects(
                    |lane, rect, color| {
                        if let Some(notes) = &mut notes {
                            notes[lane].set_rect_size(
                                1,
                                rect.y as i64,
                                rect.width as i64,
                                rect.height as i64,
                                color,
                            );
                        } else {
                            scene.rectangle(rect, color);
                        }
                    },
                    &hit_objects[index],
                    &palette,
                    &hold_colors,
                    left,
                    pos_start[index],
                    pos_end[index],
                    snapshot_pos,
                    &layout,
                    pixels_per_scroll_unit,
                );
            }

            if let Some(flashes) = &hit_flashes {
                flashes.draw_scene(&mut scene, absolute_time_ms, left, &layout);
            }
            if let Some(timeline) = &visibility {
                if let Some(notes) = notes {
                    let cover = mania_note_cover(timeline, absolute_time_ms, &layout, fade_in);
                    for (lane, mut strip) in notes.into_iter().enumerate() {
                        let strip_width = i64::from(strip.w);
                        cover.apply(
                            &mut strip,
                            crate::render::geometry::PixelRect {
                                x: 0,
                                y: layout.content.y,
                                width: strip_width,
                                height: layout.content.height,
                            },
                        );
                        let x = left
                            + layout.left_panel_width
                            + layout.column_left_offsets[lane]
                            + layout.note_side_padding;
                        let width = layout.column_widths[lane] - layout.note_side_padding * 2;
                        scene.sprite(
                            Arc::new(strip),
                            rect(x - 1, 0, width + 2, layout.image_height),
                            1.0,
                        );
                    }
                }
                if flashlight {
                    // FL 是整帧遮罩：lazer 的 `ModFlashlight` 把遮罩加到
                    // `drawableRuleset.Overlays`，压在键道底色、判定线和音符之上；
                    // GIF/MP4 导出同样画在合成好的背景上。这里不能只压暗音符层，
                    // 否则实时预览会与 lazer 以及两条导出链路不一致。
                    mania_flashlight(timeline, absolute_time_ms, &layout, left).draw_scene(
                        &mut scene,
                        crate::render::geometry::PixelRect {
                            x: 0,
                            y: 0,
                            width: layout.image_width,
                            height: layout.image_height,
                        },
                    );
                }
            }
            Ok(scene.finish())
        },
    ))
}

fn rect(x: i64, y: i64, width: i64, height: i64) -> SceneRect {
    SceneRect {
        x: x as f32,
        y: y as f32,
        width: width.max(0) as f32,
        height: height.max(0) as f32,
    }
}

fn draw_background_scene(
    scene: &mut FrameSceneBuilder,
    left: i64,
    layout: &crate::render::cpu::modes::mania::animation::AnimationLayout,
) {
    let top = layout.playfield_top;
    let lane_left = left + layout.left_panel_width;
    let lane_right = lane_left + layout.lane_area_width;
    scene.rectangle(
        rect(left, top, layout.segment_width, layout.playfield_height),
        layout.lane_background,
    );
    scene.rectangle(
        rect(left, top, layout.left_panel_width, layout.playfield_height),
        layout.left_panel_background,
    );
    scene.rectangle(
        rect(
            lane_right,
            top,
            layout.left_panel_width,
            layout.playfield_height,
        ),
        layout.left_panel_background,
    );
    for (lane, &width) in layout.column_widths.iter().enumerate() {
        scene.rectangle(
            rect(
                lane_left + layout.column_left_offsets[lane],
                top,
                width,
                layout.playfield_height,
            ),
            layout.column_background,
        );
    }
    let judgement_y = top + layout.hit_position_y;
    scene.line(
        [left as f32, judgement_y as f32],
        [(left + layout.segment_width) as f32, judgement_y as f32],
        (2.0 * layout.render_scale).max(1.0) as f32,
        layout.judgement_line_color,
    );
}

fn draw_sv_scene_skinned(
    scene: &mut FrameSceneBuilder,
    sv_sprites: &[(f64, Arc<Img>)],
    snapshot_pos: f64,
    resolved: &layout::ManiaResolvedSkin,
    pixels_per_scroll_unit: f64,
) {
    let layout = &resolved.layout;
    let (lo_pos, hi_pos) = visible_pos_window(snapshot_pos, layout, pixels_per_scroll_unit, 0.0);
    let start = sv_sprites.partition_point(|(position, _)| *position < lo_pos);
    for (position, sprite) in &sv_sprites[start..] {
        if *position > hi_pos {
            break;
        }
        let y = resolved.y_at(*position, snapshot_pos, pixels_per_scroll_unit);
        if !(layout.playfield_top..=layout.playfield_top + layout.playfield_height).contains(&y) {
            continue;
        }
        let x = (layout.playfield_left - layout.sv_info_margin_left + layout.sv_label_inset).max(0);
        let label_y = (y as f64 - sprite.h as f64 / 2.0).floor() as i64;
        scene.glyph(
            Arc::clone(sprite),
            rect(x, label_y, sprite.w as i64, sprite.h as i64),
            layout.sv_text_color,
        );
    }
}

fn draw_sv_scene(
    scene: &mut FrameSceneBuilder,
    sv_sprites: &[(f64, Arc<Img>)],
    left: i64,
    snapshot_pos: f64,
    layout: &crate::render::cpu::modes::mania::animation::AnimationLayout,
    pixels_per_scroll_unit: f64,
) {
    let (lo_pos, hi_pos) = visible_pos_window(snapshot_pos, layout, pixels_per_scroll_unit, 0.0);
    let start = sv_sprites.partition_point(|(position, _)| *position < lo_pos);
    for (position, sprite) in &sv_sprites[start..] {
        if *position > hi_pos {
            break;
        }
        let y = y_at_position(*position, snapshot_pos, layout, pixels_per_scroll_unit);
        if !(layout.playfield_top..=layout.playfield_top + layout.playfield_height).contains(&y) {
            continue;
        }
        let x = (left - layout.sv_info_margin_left + layout.sv_label_inset).max(0);
        let label_y = (y as f64 - sprite.h as f64 / 2.0).floor() as i64;
        scene.glyph(
            Arc::clone(sprite),
            rect(x, label_y, sprite.w as i64, sprite.h as i64),
            layout.sv_text_color,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn visit_hit_object_rects(
    mut draw: impl FnMut(usize, SceneRect, Rgba),
    hit_object: &crate::domain::models::ManiaHitObject,
    palette: &[Rgba],
    hold_colors: &[Rgba],
    left: i64,
    start_pos: f64,
    end_pos: f64,
    snapshot_pos: f64,
    layout: &crate::render::cpu::modes::mania::animation::AnimationLayout,
    pixels_per_scroll_unit: f64,
) {
    let y_start = y_at_position(start_pos, snapshot_pos, layout, pixels_per_scroll_unit);
    let y_end = y_at_position(end_pos, snapshot_pos, layout, pixels_per_scroll_unit);
    let top = layout.playfield_top;
    let bottom = top + layout.playfield_height;
    if y_start.max(y_end) < top - layout.note_head_height
        || y_start.min(y_end) > bottom + layout.note_head_height
    {
        return;
    }
    let lane = (hit_object.lane.max(0) as usize).min(layout.column_widths.len() - 1);
    let lane_left = left
        + layout.left_panel_width
        + layout.column_left_offsets[lane]
        + layout.note_side_padding;
    let lane_width = layout.column_widths[lane] - layout.note_side_padding * 2;
    if hit_object.is_long_note {
        let body_top = top.max(y_end.min(y_start - layout.note_head_height));
        let body_bottom = bottom.min(y_start);
        if body_top < body_bottom {
            draw(
                lane,
                rect(lane_left, body_top, lane_width, body_bottom - body_top),
                hold_colors[lane.min(hold_colors.len() - 1)],
            );
        }
    }
    let head_top = top.max(y_start - layout.note_head_height);
    let head_bottom = bottom.min(y_start);
    if head_top < head_bottom {
        draw(
            lane,
            rect(lane_left, head_top, lane_width, head_bottom - head_top),
            palette[lane.min(palette.len() - 1)],
        );
    }
}

fn y_at_position(
    object_pos: f64,
    snapshot_pos: f64,
    layout: &crate::render::cpu::modes::mania::animation::AnimationLayout,
    pixels_per_scroll_unit: f64,
) -> i64 {
    layout.playfield_top + layout.hit_position_y
        - round_half_even((object_pos - snapshot_pos) * pixels_per_scroll_unit)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::models::ManiaHitObject;
    use crate::render::cpu::modes::mania::animation::draw_gif_hit_object;

    #[test]
    fn note_cover_lane_strips_match_full_note_layer_with_overlapping_holds() {
        for keys in [4, 7] {
            let skin = load_mania_skin_config(keys, OutputFormat::Mp4);
            let layout = build_video_layout(&skin, OutputFormat::Mp4);
            let left = layout.playfield_left;
            let palette = crate::render::cpu::modes::mania::lane_palette(keys);
            let holds: Vec<_> = palette.iter().map(|&color| darken(color, 0.5)).collect();
            let objects: Vec<_> = (0..keys as usize)
                .flat_map(|lane| {
                    [
                        ManiaHitObject {
                            lane: lane as i32,
                            start_time: 1000,
                            end_time: 3000,
                            is_long_note: true,
                            ..Default::default()
                        },
                        ManiaHitObject {
                            lane: lane as i32,
                            start_time: 1300,
                            end_time: 3500,
                            is_long_note: true,
                            ..Default::default()
                        },
                        ManiaHitObject {
                            lane: lane as i32,
                            start_time: 1500,
                            end_time: 1500,
                            ..Default::default()
                        },
                    ]
                })
                .collect();
            let timeline = mania_visibility_timeline(&objects, &[]);
            for (snapshot, fade_in) in [900, 1600, 3100]
                .into_iter()
                .flat_map(|snapshot| [false, true].map(|fade_in| (snapshot, fade_in)))
            {
                let mut full = Img::new(
                    layout.image_width as u32,
                    layout.image_height as u32,
                    [0; 4],
                );
                let mut strips: Vec<_> = (0..keys as usize)
                    .map(|lane| {
                        Img::new(
                            (layout.column_widths[lane] - layout.note_side_padding * 2 + 2) as u32,
                            full.h,
                            [0; 4],
                        )
                    })
                    .collect();
                for object in &objects {
                    draw_gif_hit_object(
                        &mut full,
                        object,
                        &palette,
                        &holds,
                        left,
                        object.start_time as f64,
                        object.end_time as f64,
                        snapshot as f64,
                        &layout,
                        0.15 * layout.render_scale,
                    );
                    visit_hit_object_rects(
                        |lane, area, color| {
                            strips[lane].set_rect_size(
                                1,
                                area.y as i64,
                                area.width as i64,
                                area.height as i64,
                                color,
                            )
                        },
                        object,
                        &palette,
                        &holds,
                        left,
                        object.start_time as f64,
                        object.end_time as f64,
                        snapshot as f64,
                        &layout,
                        0.15 * layout.render_scale,
                    );
                }
                let cover = mania_note_cover(&timeline, snapshot, &layout, fade_in);
                cover.apply(&mut full, layout.content);
                for (lane, mut strip) in strips.into_iter().enumerate() {
                    let strip_width = i64::from(strip.w);
                    cover.apply(
                        &mut strip,
                        crate::render::geometry::PixelRect {
                            x: 0,
                            y: layout.content.y,
                            width: strip_width,
                            height: layout.content.height,
                        },
                    );
                    let x = left
                        + layout.left_panel_width
                        + layout.column_left_offsets[lane]
                        + layout.note_side_padding;
                    let width = layout.column_widths[lane] - layout.note_side_padding * 2;
                    for y in 0..full.h {
                        for column in [x, x + width / 2, x + width - 1] {
                            assert_eq!(
                                strip.get((column - x + 1) as u32, y),
                                full.get(column as u32, y),
                                "keys={keys} lane={lane} time={snapshot} y={y}"
                            );
                        }
                    }
                }
            }
        }
    }
}

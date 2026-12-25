//! Mania 舞台、按键与打击光效的共享绘制。

#[cfg(feature = "replay")]
use crate::gameplay::events::HitResult;
use crate::render::canvas::Rgba;
use crate::render::geometry::scale_px;
use crate::render::scene::{SceneRect, SpriteSpec};
use crate::render::shared::draw::OverlayCanvas;
use crate::render::shared::mania::notes::{NoteColors, NoteParts, NotePosition};
use crate::render::skin::centered;
use crate::render::visibility::ManiaHidden;
#[cfg(feature = "replay")]
use crate::skin::SkinAnimationMode;
use crate::skin::{ManiaColumnAssets, Skin};

use super::activity::LaneActivity;
use super::layout::ManiaResolvedSkin;
use super::lighting;

fn column_assets(skin: &Skin, lane: usize) -> Option<&ManiaColumnAssets> {
    skin.mania.columns.get(lane)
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
            for offset in l.stage_offsets() {
                scene.fill_rect_size(
                    l.playfield_left + l.left_panel_width + offset,
                    top,
                    l.stage_width(),
                    bottom - top,
                    resolved.barline_color,
                );
            }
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
    for offset in l.stage_offsets() {
        draw_one_background(scene, skin, resolved, l.playfield_left + offset);
    }
}

fn draw_one_background(
    scene: &mut impl OverlayCanvas,
    skin: &Skin,
    resolved: &ManiaResolvedSkin,
    left: i64,
) {
    let l = &resolved.layout;
    let top = l.playfield_top;
    let lane_left = left + l.left_panel_width;
    let lane_right = lane_left + l.stage_width();

    // 先铺轨道区域底色，仅含 HUD 皮肤或存在列间距时仍与无皮肤回退一致。
    scene.fill_rect_size(
        lane_left,
        top,
        l.stage_width(),
        l.playfield_height,
        l.lane_background,
    );

    for (lane, &color) in resolved.column_colors.iter().enumerate() {
        scene.fill_rect_size(
            lane_left + l.column_left_offsets[lane],
            top,
            l.column_widths[lane],
            l.playfield_height,
            color,
        );
    }

    // 分隔线到判定线为止，不延伸至按键区，也不占用列宽。
    let hit = resolved.hit_y();
    let (line_top, line_height) = if resolved.upside_down {
        (hit, top + l.playfield_height - hit)
    } else {
        (top, hit - top)
    };
    let columns = resolved.column_colors.len();
    for (i, &line_w) in resolved.column_line_widths.iter().enumerate() {
        if line_w <= 0 {
            continue;
        }
        let x = l.column_left_offsets[..columns]
            .get(i)
            .map_or(lane_right - line_w, |offset| lane_left + offset);
        scene.fill_rect_size(x, line_top, line_w, line_height, resolved.column_line_color);
    }

    for (sprite, x, origin, panel_x) in [
        (&skin.mania.stage_left, lane_left, 1.0, left),
        (&skin.mania.stage_right, lane_right, 0.0, lane_right),
    ] {
        if let Some(sprite) = sprite {
            // LegacyStageBackground 仅纵向铺满，边框宽度采用贴图的逻辑宽度。
            let height = l.playfield_height as f32;
            scene.skin_sprite(
                sprite,
                SpriteSpec {
                    position: [x as f32, top as f32],
                    origin: [origin, 0.0],
                    size: [sprite.logical_size()[0] * height / 768.0, height],
                    rotation: 0.0,
                    color: [255; 4],
                    additive: false,
                },
            );
        } else {
            scene.fill_rect_size(
                panel_x,
                top,
                l.left_panel_width,
                l.playfield_height,
                l.left_panel_background,
            );
        }
    }

    let hit_y = resolved.hit_y() as f32;
    if let Some(sprite) = &skin.mania.stage_hint {
        let [_, sh] = sprite.logical_size();
        // LegacyHitTarget 给提示贴图独立的纵向倍率，判定线叠在提示贴图上。
        let h = sh * (0.9 * 1.6025) * l.playfield_height as f32 / 768.0;
        scene.skin_sprite(
            sprite,
            centered(
                [(lane_left + lane_right) as f32 * 0.5, hit_y],
                [l.stage_width() as f32, h],
            ),
        );
    }
    if resolved.judgement_line {
        let mut color = resolved.judgement_line_color;
        let alpha = if color[3] == 0 { 255 } else { color[3] };
        color[3] = (f32::from(alpha) * 0.9).round() as u8;
        scene.blend_line(
            lane_left as f64,
            hit_y as f64,
            lane_right as f64,
            hit_y as f64,
            (l.playfield_height as f64 / 768.0).max(1.0),
            color,
        );
    }
}

/// 舞台前景盖住音符与按键，判定和打击光效仍绘制在上层。
fn draw_stage_foreground(
    scene: &mut impl OverlayCanvas,
    skin: &Skin,
    resolved: &ManiaResolvedSkin,
) {
    let Some(sprite) = &skin.mania.stage_bottom else {
        return;
    };
    let l = &resolved.layout;
    let [width, height] = sprite.logical_size();
    let (y, origin) = if resolved.upside_down {
        (l.playfield_top, 0.0)
    } else {
        (l.playfield_top + l.playfield_height, 1.0)
    };
    for offset in l.stage_offsets() {
        let x =
            (l.playfield_left + l.left_panel_width + offset) as f32 + l.stage_width() as f32 * 0.5;
        let mut spec = centered(
            [x, y as f32],
            [width * resolved.unit_scale, height * resolved.unit_scale],
        );
        spec.origin[1] = origin;
        scene.skin_sprite(sprite, spec);
    }
}

/// 绘制各列按键，层级由 KeysUnderNotes 决定。
fn draw_keys(
    scene: &mut impl OverlayCanvas,
    skin: &Skin,
    resolved: &ManiaResolvedSkin,
    pressed_mask: u32,
    palette: &[Rgba],
    fallback_presses: u32,
) {
    let l = &resolved.layout;
    let lane_left = l.playfield_left + l.left_panel_width;
    let top = l.playfield_top;
    let bottom = top + l.playfield_height;
    let hit_y = resolved.hit_y();
    for (lane, &col_w) in l.column_widths.iter().enumerate() {
        let pressed = (pressed_mask & (1u32 << lane)) != 0;
        let x = lane_left + l.column_left_offsets[lane];
        let cx = x as f32 + col_w as f32 * 0.5;

        let col = column_assets(skin, lane);
        let key_sprite = if pressed {
            col.and_then(|c| c.key_down.as_ref().or(c.key.as_ref()))
        } else {
            col.and_then(|c| c.key.as_ref())
        };

        if let Some(sprite) = key_sprite {
            let [_, sh] = sprite.logical_size();
            // 按键仅横向铺满列宽，纵向使用皮肤贴图的 768 基准而非 ini 的 480 坐标。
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
        } else if fallback_presses & (1u32 << lane) != 0 {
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

/// 绘制 Mania 专属判定动画，若当前判定无皮肤素材返回 `false`，由调用方回退默认绘制。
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
    let Some(sprite) = anim.frame_at(age_ms, resolved.anim_fps, SkinAnimationMode::HoldLast) else {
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

/// 同一帧的按键、音符、遮挡层和光效必须使用同一份布局和时间。
pub(crate) struct StageFrame<'a> {
    pub skin: &'a Skin,
    pub resolved: &'a ManiaResolvedSkin,
    pub palette: &'a [Rgba],
    pub time_ms: f64,
    pub hidden: Option<&'a ManiaHidden>,
    pub activity: Option<&'a LaneActivity>,
    pub show_hit_flash: bool,
}

impl StageFrame<'_> {
    pub fn draw_underlay(
        &self,
        scene: &mut impl OverlayCanvas,
        input: Option<u32>,
        bars: &[f64],
        position: f64,
        ppu: f64,
    ) {
        if let Some(activity) = self.activity {
            let pressed = input.unwrap_or_else(|| activity.pressed_mask(self.time_ms));
            lighting::draw_column_lights(
                scene,
                self.skin,
                self.resolved,
                activity,
                self.time_ms,
                pressed,
            );
        }
        draw_barlines(scene, self.resolved, bars, position, ppu);
    }

    /// 回放提供实际输入，普通预览由物件时间轴推算按键。
    pub fn draw<C: OverlayCanvas>(
        &self,
        scene: &mut C,
        input: Option<u32>,
        notes: impl FnOnce(&mut C),
    ) -> bool {
        let pressed =
            input.unwrap_or_else(|| self.activity.map_or(0, |a| a.pressed_mask(self.time_ms)));
        let key_images = self
            .activity
            .map_or(pressed, |a| a.key_image_mask(self.time_ms, pressed));
        let keys = |scene: &mut C| {
            draw_keys(
                scene,
                self.skin,
                self.resolved,
                key_images,
                self.palette,
                input.unwrap_or_default(),
            )
        };
        if self.resolved.keys_under_notes {
            keys(scene);
        }
        notes(scene);
        if !self.resolved.keys_under_notes {
            keys(scene);
        }
        draw_stage_foreground(scene, self.skin, self.resolved);
        // 回放的判定文字在舞台前景之上、顶层光效之下，交给回放叠加层接续绘制。
        input.is_none()
            && self.show_hit_flash
            && self.activity.is_some_and(|a| {
                lighting::draw_hits(scene, self.skin, self.resolved, a, self.time_ms)
            })
    }

    pub fn note(
        &self,
        scene: &mut impl OverlayCanvas,
        object: &crate::model::ManiaHitObject,
        pos: NotePosition,
        colors: NoteColors,
    ) {
        let resolved = self.resolved;
        let lane = (object.lane.max(0) as usize).min(resolved.notes.len() - 1);
        let l = &resolved.layout;
        let clip = SceneRect {
            x: (l.playfield_left + l.left_panel_width + l.column_left_offsets[lane]) as f32,
            y: l.playfield_top as f32,
            width: l.column_widths[lane] as f32,
            height: l.playfield_height as f32,
        };
        let held_ms = if Some(pos.start) != pos.head {
            self.time_ms - object.start_time as f64
        } else {
            0.0
        };
        let parts = NoteParts::new(
            column_assets(self.skin, lane),
            object.is_long_note,
            self.time_ms,
            resolved.anim_fps,
            held_ms,
        );
        resolved.notes[lane].draw(scene, clip, &parts, pos, colors, |y, a| {
            cover_alpha(self.hidden, resolved, y, a)
        });
    }

    pub fn preview(
        &self,
        scene: &mut impl OverlayCanvas,
        objects: &[crate::model::ManiaHitObject],
        starts: &[f64],
        ends: &[f64],
        hold_colors: &[Rgba],
        scroll: ScrollPosition,
    ) -> bool {
        let resolved = self.resolved;
        let (lo, hi) = super::scroll::visible_pos_window(
            scroll.position,
            &resolved.layout,
            scroll.pixels_per_unit,
            scroll.max_hold,
        );
        self.draw(scene, None, |scene| {
            for i in starts.partition_point(|&p| p < lo)..objects.len() {
                let start = starts[i];
                if start > hi {
                    break;
                }
                let object = &objects[i];
                if self.time_ms >= object.end_time as f64 {
                    continue;
                }
                let lane = (object.lane.max(0) as usize).min(self.palette.len() - 1);
                self.note(
                    scene,
                    object,
                    resolved.note_position(
                        start,
                        start.max(scroll.position),
                        ends[i],
                        scroll.position,
                        scroll.pixels_per_unit,
                    ),
                    NoteColors {
                        tint: [255; 4],
                        head: self.palette[lane],
                        body: hold_colors[lane],
                    },
                );
            }
        })
    }
}

pub(crate) struct ScrollPosition {
    pub position: f64,
    pub pixels_per_unit: f64,
    pub max_hold: f64,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::{
        canvas::Img,
        geometry::OutputFormat,
        scene::{DrawCommand, FrameSceneBuilder},
        shared::mania::config::ManiaSkinConfig,
    };
    use crate::skin::SkinSprite;
    use std::sync::Arc;

    #[test]
    fn native_fourteen_key_draws_two_complete_stages_in_equal_cells() {
        let map = crate::parse_beatmap_bytes(
            b"osu file format v14\n[General]\nMode:3\n[Difficulty]\nCircleSize:14\n[TimingPoints]\n0,500,4,1,0,100,1,0\n[HitObjects]\n0,192,1000,1,0\n",
        ).unwrap();
        let mut skin = Skin::default();
        let config = skin.config.mania_keys.entry(14).or_default();
        config.column_width = vec![30.; 14];
        config.column_width[7] = 100.;
        config.column_start = Some(0.);
        config.split_stages = Some(false);
        let sprite = SkinSprite::new(Arc::new(Img::new(4, 4, [255; 4])), false);
        skin.mania.stage_bottom = Some(sprite.clone());
        skin.mania.stage_left = Some(sprite.clone());
        skin.mania.stage_right = Some(sprite);
        for (format, width) in [(OutputFormat::Gif, 1024), (OutputFormat::Mp4, 1280)] {
            let base = ManiaSkinConfig::for_beatmap(&map, 14, format);
            let resolved =
                ManiaResolvedSkin::resolve(&skin, 14, &base, format, Some((width, 720)), false);
            let l = &resolved.layout;
            assert_eq!(l.column_widths[..7], l.column_widths[7..]);
            for i in 0..7 {
                assert_eq!(
                    l.column_left_offsets[i + 7] - l.column_left_offsets[i],
                    i64::from(width / 2)
                );
            }
            let mut scene = FrameSceneBuilder::new(width, 720, 0);
            draw_stage_background(&mut scene, &skin, &resolved);
            draw_stage_foreground(&mut scene, &skin, &resolved);
            let positions = scene
                .finish()
                .commands
                .iter()
                .filter_map(|cmd| match cmd {
                    DrawCommand::TransformedSprite { position, .. } => Some(position[0]),
                    _ => None,
                })
                .collect::<Vec<_>>();
            let quarter = width as f32 / 4.;
            assert_eq!(positions.len(), 6);
            for (i, center) in [quarter, 3. * quarter].into_iter().enumerate() {
                let border_center = (positions[i * 2] + positions[i * 2 + 1]) / 2.;
                assert!((center - border_center).abs() <= 0.5);
                assert_eq!(positions[4 + i], border_center);
            }
        }
    }
}

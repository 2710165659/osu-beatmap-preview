//! Mania 皮肤配置合并、列布局和舞台坐标换算。

use std::sync::Arc;

use super::animation::{build_video_layout, AnimationLayout};
use super::config::ManiaSkinConfig;
use super::scroll::compute_time_range;
use crate::render::canvas::Rgba;
use crate::render::geometry::{scale_px, OutputFormat};
use crate::render::shared::mania::notes::{NotePosition, NoteStyle};
use crate::skin::Skin;

const DEFAULT_ANIM_FPS: f64 = 60.0;
const LEGACY_HIT_POSITION: f32 = 402.0;
const LEGACY_COLUMN_WIDTH: f32 = 30.0;

// Legacy 即使没有对应键数的 [Mania] 节，也有一套独立于程序默认样式的几何参数。
// 仅覆盖 HUD 的皮肤仍沿用项目配置。
fn has_legacy_columns(skin: &Skin, keys: u8) -> bool {
    skin.config.mania_keys.contains_key(&keys)
        || skin
            .mania
            .columns
            .iter()
            .any(|col| col.key.is_some() || col.note.is_some())
}

/// 合并外部 `skin.ini`，项目配置与默认值后的 Mania 运行时布局与配色。
pub(crate) struct ManiaResolvedSkin {
    pub layout: AnimationLayout,
    pub hit_position: f64,
    #[cfg(feature = "replay")]
    pub combo_position: i64,
    #[cfg(feature = "replay")]
    pub score_position: i64,
    pub light_position: Option<f32>,
    pub upside_down: bool,
    pub key_flip_when_upside_down: bool,
    pub keys_under_notes: bool,
    pub judgement_line: bool,
    pub column_line_widths: Vec<i64>,
    pub column_colors: Vec<Rgba>,
    pub light_colors: Vec<Rgba>,
    pub column_line_color: Rgba,
    pub barline_color: Rgba,
    pub barline_height: f32,
    #[cfg(feature = "replay")]
    pub combo_break_color: Rgba,
    pub judgement_line_color: Rgba,
    pub notes: Vec<NoteStyle>,
    pub lighting_scales: Vec<[f32; 2]>,
    pub light_fps: f64,
    pub anim_fps: f64,
    /// 480 高逻辑坐标到输出像素的比例。
    pub unit_scale: f32,
    /// 判定和连击的贴图按 768 高缩放，位置仍使用 480 高坐标。
    #[cfg(feature = "replay")]
    pub texture_scale: f32,
}

impl ManiaResolvedSkin {
    pub fn resolve(
        skin: &Skin,
        key_count: i32,
        base_config: &ManiaSkinConfig,
        output_format: OutputFormat,
        dimensions: Option<(u32, u32)>,
        reserve_hud: bool,
    ) -> Self {
        let keys = key_count.max(1) as usize;
        let ext = skin.config.mania_keys.get(&(key_count as u8));

        let raw_hit_pos = ext
            .and_then(|c| c.hit_position)
            .filter(|v| v.is_finite())
            .or_else(|| has_legacy_columns(skin, key_count as u8).then_some(LEGACY_HIT_POSITION))
            .map(|v| f64::from(v.clamp(240.0, 480.0)));
        let hit_position = raw_hit_pos
            .map(|pos| (480.0 - pos) * 1.6)
            .unwrap_or(base_config.hit_position);
        let combo_position = ext
            .and_then(|c| c.combo_position)
            .map(clamp_pos_480)
            .unwrap_or(base_config.combo_position);
        let score_position = ext
            .and_then(|c| c.score_position)
            .map(clamp_pos_480)
            .unwrap_or(base_config.score_position);

        let (column_widths_768, column_line_widths_768, combined_gaps_768) =
            merge_column_config(skin, key_count, base_config);

        let merged_config = ManiaSkinConfig {
            stage_columns: base_config.stage_columns,
            hit_position,
            combo_position,
            score_position,
            column_widths: column_widths_768,
            column_line_widths: combined_gaps_768,
        };

        let mut layout = build_video_layout(&merged_config, output_format);
        if let Some((width, height)) = dimensions {
            let dx = (i64::from(width) - layout.image_width) / 2;
            layout.playfield_left += dx;
            layout.content.x += dx;
            layout.playfield_top = 0;
            layout.content.y = 0;
            if i64::from(height) != layout.playfield_height && layout.playfield_height > 0 {
                let ratio = f64::from(height) / layout.playfield_height as f64;
                layout.playfield_height = i64::from(height);
                layout.content.height = i64::from(height);
                layout.hit_position_y = (layout.hit_position_y as f64 * ratio).round() as i64;
                layout.scroll_length =
                    ((layout.scroll_length as f64 * ratio).round() as i64).max(1);
            }
            layout.image_width = width.into();
            layout.image_height = height.into();
        }

        // 仅程序默认布局为 HUD 预留空间，避免改变 Legacy 判定线与按键的相对位置。
        if reserve_hud && raw_hit_pos.is_none() {
            let line = layout
                .hit_position_y
                .min(layout.playfield_height - scale_px(44.0, layout.render_scale));
            layout.scroll_length -= layout.hit_position_y - line;
            layout.scroll_length = layout.scroll_length.max(1);
            layout.hit_position_y = line;
            layout.playfield_height -= scale_px(24.0, layout.render_scale);
        }

        // skin.ini 的 HitPosition 为 480 坐标系下距顶部的距离，基于最终 playfield_height 换算。
        if let Some(raw_hit_pos) = raw_hit_pos {
            let line = (raw_hit_pos / 480.0 * layout.playfield_height as f64).round() as i64;
            layout.scroll_length = (layout.scroll_length - (layout.hit_position_y - line)).max(1);
            layout.hit_position_y = line;
        }

        let unit_scale = (layout.playfield_height as f64 / 480.0) as f32;

        if layout.stage_stride.is_some() {
            if dimensions.is_some() {
                layout.arrange_dual_stages();
            }
        } else if let Some(start) = ext.and_then(|c| c.column_start).filter(|v| v.is_finite()) {
            let start_px = (start.clamp(0.0, 1280.0) as f64 * unit_scale as f64).round() as i64;
            let max_left = (layout.image_width - layout.lane_area_width).max(0);
            let lane_left = start_px.clamp(0, max_left);
            layout.playfield_left = lane_left - layout.left_panel_width;
            layout.content.x = layout.playfield_left - layout.sv_info_margin_left;
        } else if let Some(right) = ext.and_then(|c| c.column_right).filter(|v| v.is_finite()) {
            let right_px = (right.clamp(0.0, 1280.0) as f64 * unit_scale as f64).round() as i64;
            let max_left = (layout.image_width - layout.lane_area_width).max(0);
            let lane_left = (right_px - layout.lane_area_width).clamp(0, max_left);
            layout.playfield_left = lane_left - layout.left_panel_width;
            layout.content.x = layout.playfield_left - layout.sv_info_margin_left;
        }

        let column_line_widths = column_line_widths_768
            .iter()
            .take(base_config.stage_columns + 1)
            .map(|&w| {
                if w <= 0 {
                    0
                } else {
                    (w as f64 * 0.740 * layout.playfield_height as f64 / 768.0)
                        .round()
                        .max(1.0) as i64
                }
            })
            .collect();

        let column_colors = (0..base_config.stage_columns)
            .map(|i| {
                ext.and_then(|c| c.colour_columns.get(&(i as u8)).copied())
                    .unwrap_or(layout.column_background)
            })
            .collect();
        let light_colors = (0..keys)
            .map(|i| {
                ext.and_then(|c| c.colour_lights.get(&(i as u8)).copied())
                    .unwrap_or([255, 255, 255, 255])
            })
            .collect();
        let column_line_color = ext
            .and_then(|c| c.colour_column_line)
            .unwrap_or([255, 255, 255, 255]);
        let judgement_line_color =
            ext.and_then(|c| c.colour_judgement_line)
                .unwrap_or(if raw_hit_pos.is_some() {
                    [255; 4]
                } else {
                    layout.judgement_line_color
                });

        let upside_down = ext.and_then(|c| c.upside_down).unwrap_or(false);
        let notes = NoteStyle::for_columns(
            skin,
            &layout.column_widths,
            unit_scale,
            upside_down,
            layout.note_head_height,
            layout.note_side_padding,
        );

        // Legacy 贴图按 768 高缩放。2.5 起 LightingN/LWidth 是相对 30 单位标准列的倍率，
        // 缺失的列按各自 ColumnWidth 回退，不沿用上一个光效宽度。
        let texture_scale = layout.playfield_height as f32 / 768.0;
        let lighting_scales = (0..keys)
            .map(|i| {
                let Some(cfg) = ext.filter(|_| skin.config.version.0 >= 2.5) else {
                    return [texture_scale; 2];
                };
                let column = list_at(&cfg.column_width, i).unwrap_or(LEGACY_COLUMN_WIDTH);
                [&cfg.lighting_n_width, &cfg.lighting_l_width].map(|widths| {
                    texture_scale * list_at(widths, i).unwrap_or(column) / LEGACY_COLUMN_WIDTH
                })
            })
            .collect();

        let anim_fps = skin
            .config
            .general
            .animation_framerate
            .unwrap_or(DEFAULT_ANIM_FPS);
        let light_fps = ext
            .and_then(|c| c.light_frame_per_second)
            .filter(|fps| fps.is_finite() && *fps > 0.0)
            .unwrap_or(DEFAULT_ANIM_FPS);

        Self {
            layout,
            hit_position,
            #[cfg(feature = "replay")]
            combo_position,
            #[cfg(feature = "replay")]
            score_position,
            light_position: ext
                .and_then(|c| c.light_position)
                .filter(|v| v.is_finite())
                .map(|v| v.clamp(0.0, MAX_POSITION_480)),
            upside_down,
            key_flip_when_upside_down: ext
                .and_then(|c| c.key_flip_when_upside_down)
                .unwrap_or(true),
            keys_under_notes: ext.and_then(|c| c.keys_under_notes).unwrap_or(false),
            judgement_line: ext.and_then(|c| c.judgement_line).unwrap_or(true),
            column_line_widths,
            column_colors,
            light_colors,
            column_line_color,
            barline_color: ext.and_then(|c| c.colour_barline).unwrap_or([255; 4]),
            barline_height: ext
                .and_then(|c| c.barline_height)
                .filter(|v| v.is_finite() && *v >= 0.0)
                .unwrap_or(1.2),
            #[cfg(feature = "replay")]
            combo_break_color: ext.and_then(|c| c.colour_break).unwrap_or([255, 0, 0, 255]),
            judgement_line_color,
            notes,
            lighting_scales,
            light_fps,
            anim_fps,
            unit_scale,
            #[cfg(feature = "replay")]
            texture_scale,
        }
    }

    pub fn resolve_realtime(
        skin: &Skin,
        key_count: i32,
        base_config: &ManiaSkinConfig,
        speed: f64,
    ) -> (Arc<Self>, f64) {
        let resolved = Self::resolve(skin, key_count, base_config, OutputFormat::Mp4, None, false);
        let time_range = compute_time_range(
            speed,
            resolved.hit_position,
            crate::render::shared::mania::constants::DEFAULT_SCROLL_SPEED,
        );
        let pixels_per_unit = resolved.layout.scroll_length as f64 / time_range;
        (Arc::new(resolved), pixels_per_unit)
    }

    pub fn hit_y(&self) -> i64 {
        let l = &self.layout;
        if self.upside_down {
            l.playfield_top + (l.playfield_height - l.hit_position_y)
        } else {
            l.playfield_top + l.hit_position_y
        }
    }

    pub fn y_at(&self, object_pos: f64, snapshot_pos: f64, pixels_per_unit: f64) -> i64 {
        let delta = ((object_pos - snapshot_pos) * pixels_per_unit).round_ties_even() as i64;
        if self.upside_down {
            self.hit_y() + delta
        } else {
            self.hit_y() - delta
        }
    }

    pub fn note_position(
        &self,
        start: f64,
        head: f64,
        tail: f64,
        snapshot: f64,
        ppu: f64,
    ) -> NotePosition {
        let y_start = self.y_at(start, snapshot, ppu);
        let y_head = if start == head {
            y_start
        } else {
            self.y_at(head, snapshot, ppu)
        };
        NotePosition {
            start: y_start,
            head: Some(y_head),
            tail: self.y_at(tail, snapshot, ppu),
        }
    }

    /// 将当前帧 y 坐标映射回 `ManiaHidden` 期望的 downscroll 坐标系。
    pub fn hidden_sample_y(&self, y: i64) -> i64 {
        if self.upside_down {
            let l = &self.layout;
            l.playfield_top + l.playfield_height - (y - l.playfield_top)
        } else {
            y
        }
    }
}

/// 合并外部皮肤的 `ColumnWidth`、`ColumnLineWidth` 与 `ColumnSpacing` 到 768 坐标系。
pub(crate) fn merge_column_config(
    skin: &Skin,
    key_count: i32,
    base_config: &ManiaSkinConfig,
) -> (Vec<i64>, Vec<i64>, Vec<i64>) {
    let keys = key_count.max(1) as usize;
    let ext = skin.config.mania_keys.get(&(key_count as u8));

    if !has_legacy_columns(skin, key_count as u8) {
        return (
            base_config.column_widths.clone(),
            base_config.column_line_widths.clone(),
            base_config.column_line_widths.clone(),
        );
    }

    // ColumnFlow 只给 ColumnSpacing 留空。分隔线在列内绘制，SplitStages 和
    // StageSeparation 只是 skin.ini 的保留字段，不能从键数推断舞台间距。
    let column_widths_768 = (0..keys)
        .map(|i| {
            let width = ext
                .and_then(|c| list_at(&c.column_width, i))
                .unwrap_or(LEGACY_COLUMN_WIDTH);
            (width.min(MAX_COLUMN_WIDTH_480) * 1.6).round() as i64
        })
        .collect();
    let column_line_widths_768 = (0..=keys)
        .map(|i| {
            // LegacyManiaSkinDecoder 对 ColumnLineWidth 不应用 1.6 倍缩放。
            let width = ext
                .and_then(|c| c.column_line_width.get(i))
                .copied()
                .unwrap_or(2.0);
            width.clamp(0.0, MAX_COLUMN_GAP_480).round() as i64
        })
        .collect();
    let mut combined_gaps_768 = vec![0; keys + 1];
    if let Some(cfg) = ext {
        for (gap, &spacing) in combined_gaps_768[1..keys]
            .iter_mut()
            .zip(&cfg.column_spacing)
        {
            *gap = (spacing.clamp(0.0, MAX_COLUMN_GAP_480) * 1.6).round() as i64;
        }
    }

    (column_widths_768, column_line_widths_768, combined_gaps_768)
}

const MAX_COLUMN_WIDTH_480: f32 = 480.0;
const MAX_COLUMN_GAP_480: f32 = 240.0;
const MAX_POSITION_480: f32 = 480.0;
const MAX_LIGHTING_WIDTH_480: f32 = 1024.0;

fn clamp_pos_480(v: f32) -> i64 {
    if v.is_finite() {
        v.clamp(0.0, MAX_POSITION_480).round() as i64
    } else {
        0
    }
}

fn list_at(list: &[f32], index: usize) -> Option<f32> {
    let val = list.get(index).copied()?;
    (val.is_finite() && val > 0.0).then_some(val.min(MAX_LIGHTING_WIDTH_480))
}

#[cfg(test)]
mod tests {
    use super::super::config::load_mania_skin_config;
    use super::*;
    use crate::render::canvas::Img;
    use crate::skin::{ManiaColumnAssets, SkinSprite};

    #[test]
    fn legacy_without_mania_section_uses_classic_columns_and_target() {
        let mut skin = Skin::default();
        skin.mania.columns.push(ManiaColumnAssets {
            key: Some(SkinSprite::new(Arc::new(Img::new(1, 1, [255; 4])), false)),
            ..Default::default()
        });
        for format in [OutputFormat::Gif, OutputFormat::Mp4] {
            let base = load_mania_skin_config(5, format);
            let (widths, lines, gaps) = merge_column_config(&skin, 5, &base);
            assert_eq!(widths, [48; 5]);
            assert_eq!(lines, [2; 6]);
            assert_eq!(gaps, [0; 6]);
            let resolved =
                ManiaResolvedSkin::resolve(&skin, 5, &base, format, Some((1280, 720)), true);
            assert_eq!(resolved.hit_y(), 603);
            assert_eq!(resolved.lighting_scales[0], [0.9375; 2]);
        }
    }

    #[test]
    fn ten_keys_only_reserve_explicit_spacing_between_columns() {
        let base = load_mania_skin_config(10, OutputFormat::Mp4);
        let mut skin = Skin::default();
        for split in [None, Some(true), Some(false)] {
            let cfg = skin.config.mania_keys.entry(10).or_default();
            cfg.split_stages = split;
            cfg.stage_separation = Some(40.);
            cfg.column_width = vec![45.; 10];
            cfg.column_line_width = vec![2.; 11];
            cfg.column_spacing = vec![0.; 9];
            cfg.column_spacing[1] = 5.;
            let (widths, _, gaps) = merge_column_config(&skin, 10, &base);
            let (widths, offsets, total) =
                super::super::animation::build_scaled_columns(&widths, &gaps, 1.25);
            assert_eq!(offsets[5], offsets[4] + widths[4]);
            assert_eq!(offsets[2] - offsets[1] - widths[1], 5);
            assert_eq!(total, 455);
        }
    }
}

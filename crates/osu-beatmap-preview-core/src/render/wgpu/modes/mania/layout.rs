//! Mania 皮肤布局合并, 坐标换算与按列打击时间轴.

use std::sync::Arc;

use crate::render::canvas::Rgba;
use crate::render::cpu::modes::mania::animation::{
    build_video_layout, compute_time_range, AnimationLayout,
};
use crate::render::cpu::modes::mania::skin::ManiaSkinConfig;
use crate::render::geometry::{scale_px, OutputFormat};
use crate::skin::{ManiaNoteBodyStyle, Skin};

const DEFAULT_ANIM_FPS: f64 = 60.0;
pub(crate) const LIGHTING_N_DURATION_MS: f64 = 200.0;
const PREVIEW_KEY_PRESS_MS: f64 = 80.0;

/// 合并外部 `skin.ini`, 项目配置与默认值后的 Mania 运行时布局与配色.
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
    pub note_flip_when_upside_down: bool,
    pub keys_under_notes: bool,
    pub judgement_line: bool,
    pub column_line_widths: Vec<i64>,
    pub column_colors: Vec<Rgba>,
    pub light_colors: Vec<Rgba>,
    pub column_line_color: Rgba,
    pub barline_color: Rgba,
    pub barline_height: f32,
    #[cfg(feature = "replay")]
    pub hold_color: Rgba,
    pub judgement_line_color: Rgba,
    pub note_body_styles: Vec<ManiaNoteBodyStyle>,
    pub width_for_note_height_scale: Option<f32>,
    pub lighting_n_widths: Vec<Option<f32>>,
    pub lighting_l_widths: Vec<Option<f32>>,
    pub light_fps: f64,
    pub anim_fps: f64,
    /// 480 高逻辑坐标到输出像素的比例.
    pub unit_scale: f32,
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
        let version = skin.config.version;

        let hit_position = ext
            .and_then(|c| c.hit_position)
            .filter(|v| v.is_finite())
            .map(|raw| (480.0 - (raw as f64).clamp(0.0, 480.0)) * 1.6)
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
            hit_position,
            combo_position,
            score_position,
            column_widths: column_widths_768,
            column_line_widths: combined_gaps_768,
        };

        let mut layout = build_video_layout(&merged_config, output_format);
        let raw_hit_pos = ext
            .and_then(|c| c.hit_position)
            .filter(|v| v.is_finite())
            .map(|v| (v as f64).clamp(0.0, 480.0));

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
                layout.scroll_length = ((layout.scroll_length as f64 * ratio).round() as i64).max(1);
            }
            layout.image_width = width.into();
            layout.image_height = height.into();
        }

        // 未配置皮肤 HitPosition 时才为 HUD 预留底部空间, 避免裁切皮肤按键底部或强行抬高判定线.
        if reserve_hud && raw_hit_pos.is_none() {
            let line = layout
                .hit_position_y
                .min(layout.playfield_height - scale_px(44.0, layout.render_scale));
            layout.scroll_length -= layout.hit_position_y - line;
            layout.scroll_length = layout.scroll_length.max(1);
            layout.hit_position_y = line;
            layout.playfield_height -= scale_px(24.0, layout.render_scale);
        }

        // skin.ini 的 HitPosition 为 480 坐标系下距顶部的距离, 基于最终 playfield_height 换算.
        if let Some(raw_hit_pos) = raw_hit_pos {
            let line = (raw_hit_pos / 480.0 * layout.playfield_height as f64).round() as i64;
            layout.scroll_length = (layout.scroll_length - (layout.hit_position_y - line)).max(1);
            layout.hit_position_y = line;
        }

        let unit_scale = (layout.playfield_height as f64 / 480.0) as f32;

        if let Some(start) = ext.and_then(|c| c.column_start).filter(|v| v.is_finite()) {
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
            .map(|&w| {
                if w <= 0 {
                    0
                } else {
                    scale_px(scale_px(w as f64, 0.5) as f64, layout.render_scale).max(1)
                }
            })
            .collect();

        let column_colors = (0..keys)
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
        let judgement_line_color = ext
            .and_then(|c| c.colour_judgement_line)
            .unwrap_or(layout.judgement_line_color);

        let default_body_style = if version.0 >= 2.5 {
            ManiaNoteBodyStyle::CascadeFromTop
        } else {
            ManiaNoteBodyStyle::Stretch
        };
        let note_body_styles = (0..keys)
            .map(|i| {
                ext.map_or(default_body_style, |c| {
                    c.effective_note_body_style(version, i as u8)
                })
            })
            .collect();

        let lighting_n_widths = (0..keys)
            .map(|i| ext.and_then(|c| list_at(&c.lighting_n_width, i)))
            .collect();
        let lighting_l_widths = (0..keys)
            .map(|i| ext.and_then(|c| list_at(&c.lighting_l_width, i)))
            .collect();

        let anim_fps = skin
            .config
            .general
            .animation_framerate
            .unwrap_or(DEFAULT_ANIM_FPS);
        let light_fps = ext
            .and_then(|c| c.light_frame_per_second)
            .filter(|fps| fps.is_finite() && *fps > 0.0)
            .unwrap_or(anim_fps);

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
            upside_down: ext.and_then(|c| c.upside_down).unwrap_or(false),
            key_flip_when_upside_down: ext
                .and_then(|c| c.key_flip_when_upside_down)
                .unwrap_or(true),
            note_flip_when_upside_down: ext
                .and_then(|c| c.note_flip_when_upside_down)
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
            hold_color: ext
                .and_then(|c| c.colour_hold)
                .unwrap_or([255, 191, 51, 255]),
            judgement_line_color,
            note_body_styles,
            width_for_note_height_scale: ext
                .and_then(|c| c.width_for_note_height_scale)
                .filter(|v| v.is_finite() && *v > 0.0)
                .map(|v| v.min(MAX_COLUMN_WIDTH_480)),
            lighting_n_widths,
            lighting_l_widths,
            light_fps,
            anim_fps,
            unit_scale,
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
            crate::render::cpu::modes::mania::constants::DEFAULT_SCROLL_SPEED,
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

    /// 将当前帧 y 坐标映射回 `ManiaHidden` 期望的 downscroll 坐标系.
    pub fn hidden_sample_y(&self, y: i64) -> i64 {
        if self.upside_down {
            let l = &self.layout;
            l.playfield_top + l.playfield_height - (y - l.playfield_top)
        } else {
            y
        }
    }
}

/// 按列索引的打击时间与长条区间, 支持 seek 时二分查询.
pub(crate) struct LaneActivity {
    hits: Vec<Vec<f64>>,
    holds: Vec<Vec<(f64, f64)>>,
    hold_max_end: Vec<Vec<f64>>,
}

impl LaneActivity {
    pub fn new(keys: usize) -> Self {
        Self {
            hits: vec![Vec::new(); keys],
            holds: vec![Vec::new(); keys],
            hold_max_end: vec![Vec::new(); keys],
        }
    }

    pub fn push_hit(&mut self, lane: usize, time_ms: f64) {
        if let Some(hits) = self.hits.get_mut(lane) {
            hits.push(time_ms);
        }
    }

    pub fn push_hold(&mut self, lane: usize, start_ms: f64, end_ms: f64) {
        if end_ms > start_ms {
            if let Some(holds) = self.holds.get_mut(lane) {
                holds.push((start_ms, end_ms));
            }
        }
    }

    pub fn finish(&mut self) {
        for hits in &mut self.hits {
            hits.sort_by(f64::total_cmp);
        }
        for (holds, max_ends) in self.holds.iter_mut().zip(&mut self.hold_max_end) {
            holds.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut max_end = f64::NEG_INFINITY;
            *max_ends = holds
                .iter()
                .map(|&(_, end)| {
                    max_end = max_end.max(end);
                    max_end
                })
                .collect();
        }
    }

    pub fn lane_count(&self) -> usize {
        self.hits.len()
    }

    pub fn latest_hit_age(&self, lane: usize, time_ms: f64) -> Option<f64> {
        let hits = self.hits.get(lane)?;
        let idx = hits.partition_point(|&ht| ht <= time_ms);
        (idx > 0).then(|| time_ms - hits[idx - 1])
    }

    pub fn active_hold_elapsed(&self, lane: usize, time_ms: f64) -> Option<f64> {
        let holds = self.holds.get(lane)?;
        let max_ends = self.hold_max_end.get(lane)?;
        let count = holds.partition_point(|&(start, _)| start <= time_ms);
        for i in (0..count).rev() {
            if max_ends[i] < time_ms {
                break;
            }
            let (start, end) = holds[i];
            if time_ms <= end {
                return Some(time_ms - start);
            }
        }
        None
    }

    /// 普通预览根据当前打击与长条区间推算按下掩码.
    pub fn pressed_mask(&self, time_ms: f64) -> u32 {
        let mut mask = 0u32;
        for lane in 0..self.hits.len().min(32) {
            let active = self.active_hold_elapsed(lane, time_ms).is_some()
                || self
                    .latest_hit_age(lane, time_ms)
                    .is_some_and(|age| age < PREVIEW_KEY_PRESS_MS);
            if active {
                mask |= 1u32 << lane;
            }
        }
        mask
    }
}

/// 合并外部皮肤的 `ColumnWidth`, `ColumnLineWidth` 与 `ColumnSpacing` 到 768 坐标系.
pub(crate) fn merge_column_config(
    skin: &Skin,
    key_count: i32,
    base_config: &ManiaSkinConfig,
) -> (Vec<i64>, Vec<i64>, Vec<i64>) {
    let keys = key_count.max(1) as usize;
    let ext = skin.config.mania_keys.get(&(key_count as u8));

    let column_widths_768 = ext
        .filter(|c| !c.column_width.is_empty())
        .map(|c| normalize_f32_to_768(&c.column_width, keys, MAX_COLUMN_WIDTH_480))
        .unwrap_or_else(|| base_config.column_widths.clone());

    let column_line_widths_768 = ext
        .filter(|c| !c.column_line_width.is_empty())
        .map(|c| normalize_f32_to_768(&c.column_line_width, keys + 1, MAX_COLUMN_GAP_480))
        .unwrap_or_else(|| base_config.column_line_widths.clone());

    let column_spacing_768 = ext
        .filter(|c| !c.column_spacing.is_empty() && keys > 1)
        .map(|c| normalize_f32_to_768(&c.column_spacing, keys - 1, MAX_COLUMN_GAP_480));

    // 把列间距并入内部列分隔宽以计算列偏移, 同时保留独立线宽用于绘制分隔线.
    let mut combined_gaps_768 = column_line_widths_768.clone();
    if let Some(spacing) = &column_spacing_768 {
        for (i, &gap) in spacing.iter().enumerate() {
            combined_gaps_768[i + 1] += gap;
        }
    }

    // 双舞台模式 (SplitStages) 在中间列之间加入 StageSeparation 间距.
    let split_stages = ext
        .and_then(|c| c.split_stages)
        .unwrap_or(keys >= 10 && keys.is_multiple_of(2));
    if split_stages && keys >= 2 && keys.is_multiple_of(2) {
        let sep_480 = ext
            .and_then(|c| c.stage_separation)
            .filter(|v| v.is_finite())
            .unwrap_or(40.0)
            .clamp(5.0, MAX_COLUMN_GAP_480);
        combined_gaps_768[keys / 2] += ((sep_480 as f64) * 1.6).round() as i64;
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

fn normalize_f32_to_768(raw: &[f32], count: usize, max_480: f32) -> Vec<i64> {
    let mut values: Vec<i64> = raw
        .iter()
        .map(|&v| {
            let clamped = if v.is_finite() {
                v.clamp(0.0, max_480)
            } else {
                0.0
            };
            ((clamped as f64) * 1.6).round() as i64
        })
        .collect();
    if values.is_empty() {
        values.push(0);
    }
    while values.len() < count {
        values.push(*values.last().unwrap());
    }
    values.truncate(count);
    values
}

fn list_at(list: &[f32], index: usize) -> Option<f32> {
    let val = list.get(index).or_else(|| list.last()).copied()?;
    (val.is_finite() && val > 0.0).then_some(val.min(MAX_LIGHTING_WIDTH_480))
}

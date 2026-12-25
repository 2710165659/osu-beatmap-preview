//! Mania 动画画布、列坐标和可见性遮罩。

use super::config::ManiaSkinConfig;
use crate::domain::models::ManiaHitObject;
use crate::domain::parser::round_half_even;
use crate::render::canvas::Rgba;
use crate::render::shared::mania::constants as mania_constants;
use crate::render::visibility::{Flashlight, FlashlightKind, ManiaHidden, VisibilityTimeline};

#[derive(Clone)]
pub struct AnimationLayout {
    /// 场地被等分时两个舞台起点的横向距离。单舞台不偏移。
    pub(crate) stage_stride: Option<i64>,
    pub segment_width: i64,
    pub playfield_height: i64,
    pub lane_area_width: i64,
    pub image_width: i64,
    pub image_height: i64,
    pub hit_position_y: i64,
    pub scroll_length: i64,
    pub note_head_height: i64,
    pub column_left_offsets: Vec<i64>,
    pub column_widths: Vec<i64>,
    pub playfield_left: i64,
    pub playfield_top: i64,
    pub left_panel_width: i64,
    pub note_side_padding: i64,
    pub sv_info_margin_left: i64,
    pub sv_label_inset: i64,
    pub sv_font_size: u32,
    pub sv_text_color: Rgba,
    pub render_scale: f64,
    /// 单帧内的舞台内容框；GIF 拼格在完整帧绘制后进行。
    /// 视频物件层的帧就是最终画布，底色只填这块区域，物件允许溢出到画布边缘。
    pub content: crate::render::geometry::PixelRect,
    pub lane_background: Rgba,
    pub column_background: Rgba,
    pub left_panel_background: Rgba,
    pub judgement_line_color: Rgba,
}

impl AnimationLayout {
    /// ManiaPlayfield 将画布等分，每个 Stage 在对应单元格居中。
    /// ColumnFlow 在每个舞台从第 0 列开始查宽度和间距，音符仍使用全局列号。
    pub(crate) fn arrange_dual_stages(&mut self) {
        let half = self.column_widths.len() / 2;
        let stride = self.image_width / 2;
        let width = self.column_left_offsets[half - 1] + self.column_widths[half - 1];
        let (left, right) = self.column_widths.split_at_mut(half);
        right.copy_from_slice(left);
        let (left, right) = self.column_left_offsets.split_at_mut(half);
        for (offset, &x) in right.iter_mut().zip(left.iter()) {
            *offset = x + stride;
        }
        self.stage_stride = Some(stride);
        self.lane_area_width = width + stride;
        self.segment_width = self.lane_area_width + 2 * self.left_panel_width;
        self.playfield_left = (self.image_width - self.segment_width) / 2;
        self.content.x = 0;
        self.content.width = self.image_width;
    }

    pub(crate) fn stage_offsets(&self) -> impl Iterator<Item = i64> {
        std::iter::once(0).chain(self.stage_stride)
    }

    pub(crate) fn stage_width(&self) -> i64 {
        self.lane_area_width - self.stage_stride.unwrap_or_default()
    }

    pub(crate) fn stage_bounds(&self, left: i64) -> impl Iterator<Item = (i64, i64)> {
        let width = self.stage_width() + 2 * self.left_panel_width;
        self.stage_offsets()
            .map(move |offset| (left + offset, left + offset + width))
    }

    // 默认舞台的侧板和轨道范围由同一份布局决定，CPU 和场景后端分别处理覆盖与混合。
    pub(crate) fn visit_background(&self, left: i64, mut rect: impl FnMut(i64, i64, Rgba)) {
        for (start, end) in self.stage_bounds(left) {
            rect(start, end - start, self.lane_background);
            rect(start, self.left_panel_width, self.left_panel_background);
            rect(
                end - self.left_panel_width,
                self.left_panel_width,
                self.left_panel_background,
            );
        }
        for (&offset, &width) in self.column_left_offsets.iter().zip(&self.column_widths) {
            rect(
                left + self.left_panel_width + offset,
                width,
                self.column_background,
            );
        }
    }
}

pub fn mania_visibility_timeline(
    objects: &[ManiaHitObject],
    breaks: &[crate::domain::models::BreakPeriod],
) -> VisibilityTimeline {
    let mut hit_times = Vec::with_capacity(objects.len() * 2);
    for object in objects {
        hit_times.push(object.start_time as f64);
        if object.is_long_note {
            hit_times.push(object.end_time as f64);
        }
    }
    VisibilityTimeline::new(hit_times, breaks)
}

pub fn mania_note_cover(
    timeline: &VisibilityTimeline,
    time: i64,
    layout: &AnimationLayout,
    fade_in: bool,
) -> ManiaHidden {
    let constructor = if fade_in {
        ManiaHidden::new_fade_in
    } else {
        ManiaHidden::new
    };
    constructor(
        timeline,
        time,
        layout.playfield_top,
        layout.playfield_top + layout.hit_position_y,
        layout.render_scale * 0.5,
    )
}

pub fn mania_flashlight(
    timeline: &VisibilityTimeline,
    time: i64,
    layout: &AnimationLayout,
    left: i64,
) -> Flashlight {
    Flashlight {
        center: [
            (left + layout.segment_width / 2) as f64,
            (layout.playfield_top + layout.playfield_height / 2) as f64,
        ],
        radius: 50.0
            * layout.render_scale
            * 0.5
            * timeline.flashlight_scale(FlashlightKind::Mania, time),
        band: true,
        dim: 0.0,
    }
}

pub fn build_layout(
    skin_config: &ManiaSkinConfig,
    output_format: crate::render::geometry::OutputFormat,
) -> AnimationLayout {
    let mut layout = base_layout(skin_config, output_format);
    if skin_config.stage_columns < skin_config.column_widths.len() {
        layout.arrange_dual_stages();
    }
    layout
}

fn base_layout(
    skin_config: &ManiaSkinConfig,
    output_format: crate::render::geometry::OutputFormat,
) -> AnimationLayout {
    let render_scale = crate::render::geometry::output_scale(
        crate::render::geometry::GameMode::Mania,
        output_format,
    );
    let (column_widths, column_left_offsets, lane_area_width) = build_scaled_columns(
        &skin_config.column_widths,
        &skin_config.column_line_widths,
        render_scale,
    );
    let left_panel_width = crate::render::geometry::scale_px(
        crate::render::geometry::scale_px(mania_constants::LEFT_PANEL_WIDTH as f64, 0.5) as f64,
        render_scale,
    );
    let note_side_padding = crate::render::geometry::scale_px(
        crate::render::geometry::scale_px(mania_constants::NOTE_SIDE_PADDING as f64, 0.5) as f64,
        render_scale,
    );
    let segment_width = left_panel_width * 2 + lane_area_width;
    let playfield_height = crate::render::geometry::scale_px(
        crate::render::geometry::MANIA_PLAYFIELD_HEIGHT,
        crate::render::geometry::output_scale(
            crate::render::geometry::GameMode::Mania,
            output_format,
        ),
    );
    let logical_hit_position = round_half_even(skin_config.hit_position * 0.5);
    let hit_position_y = playfield_height
        - crate::render::geometry::scale_px(logical_hit_position as f64, render_scale);
    let scroll_length = (hit_position_y
        - crate::render::geometry::scale_px(
            crate::render::geometry::scale_px(mania_constants::STAGE_TOP_PADDING as f64, 0.5)
                as f64,
            render_scale,
        ))
    .max(1);
    let average_column_width =
        column_widths.iter().sum::<i64>() as f64 / column_widths.len() as f64;
    // PNG 使用 38px 轨道和 15px 音符；GIF 音符高度随皮肤缩放。
    // 随列宽缩放，避免宽列中的音符显得被压扁。
    let note_head_height = round_half_even(
        mania_constants::NOTE_HEAD_HEIGHT as f64 * average_column_width
            / mania_constants::LANE_WIDTH as f64,
    )
    .max(1);
    let (
        image_width,
        image_height,
        playfield_left,
        playfield_top,
        sv_info_margin_left,
        sv_font_size,
        sv_text_color,
        unit_width,
    ) = if output_format == crate::render::geometry::OutputFormat::Gif {
        let sizing = mania_constants::gif::sizing();
        let info_left = if crate::config::current()
            .render
            .mania
            .gif
            .style
            .SHOW_SV_LABEL
        {
            sizing.INFO_MARGIN_LEFT
        } else {
            0
        };
        let unit_width = info_left + segment_width + sizing.INFO_MARGIN_RIGHT;
        let (frame_width, frame_height) =
            crate::render::geometry::preview_frame_size(crate::render::geometry::output_scale(
                crate::render::geometry::GameMode::Mania,
                output_format,
            ));
        // 宽键数皮肤保留原始轨道尺寸；完整帧至少容纳舞台，不在绘制后拉伸。
        let frame_width = frame_width.max(unit_width);
        (
            frame_width,
            frame_height,
            (frame_width - unit_width) / 2 + info_left,
            0,
            info_left,
            sizing.SV_TEXT_FONT_SIZE,
            mania_constants::gif::style::SV_TEXT_COLOR,
            unit_width,
        )
    } else {
        let sizing = mania_constants::mp4::sizing();
        let unit_width = sizing.INFO_MARGIN_LEFT + segment_width + sizing.INFO_MARGIN_RIGHT;
        (
            unit_width,
            playfield_height,
            sizing.INFO_MARGIN_LEFT,
            0,
            sizing.INFO_MARGIN_LEFT,
            sizing.SV_TEXT_FONT_SIZE,
            mania_constants::mp4::style::SV_TEXT_COLOR,
            unit_width,
        )
    };
    let (lane_background, column_background, left_panel_background, judgement_line_color) =
        match output_format {
            crate::render::geometry::OutputFormat::Gif => (
                mania_constants::gif::style::LANE_BACKGROUND,
                mania_constants::MANIA_COLUMN_BACKGROUND,
                mania_constants::gif::style::LEFT_PANEL_BACKGROUND,
                mania_constants::gif::style::JUDGEMENT_LINE_COLOR,
            ),
            crate::render::geometry::OutputFormat::Mp4 => {
                let config = &crate::config::current().render.mania.mp4;
                let column_background = with_alpha(
                    mania_constants::MANIA_COLUMN_BACKGROUND,
                    config.style.LANE_DARKEN_ALPHA,
                );
                (
                    column_background,
                    column_background,
                    mania_constants::MP4_LEFT_PANEL_BACKGROUND,
                    mania_constants::MP4_JUDGEMENT_LINE_COLOR,
                )
            }
            crate::render::geometry::OutputFormat::Png => unreachable!("PNG 不使用动画布局"),
        };
    AnimationLayout {
        stage_stride: None,
        segment_width,
        playfield_height,
        lane_area_width,
        image_width,
        image_height,
        hit_position_y,
        scroll_length,
        note_head_height,
        column_left_offsets,
        column_widths,
        playfield_left,
        playfield_top,
        left_panel_width,
        note_side_padding,
        sv_info_margin_left,
        sv_label_inset: crate::render::geometry::scale_px(3.0, render_scale),
        sv_font_size,
        sv_text_color,
        render_scale,
        content: crate::render::geometry::PixelRect {
            x: playfield_left - sv_info_margin_left,
            y: playfield_top,
            width: unit_width,
            height: playfield_height,
        },
        lane_background,
        column_background,
        left_panel_background,
        judgement_line_color,
    }
}

/// MP4 物件层布局：帧尺寸 = 视频画布，单段舞台按 [`video_canvas`] 居中。
///
/// 物件层与最终画布同尺寸后，音符只会在视频边界被裁剪，不会再被内容框切掉一半；
/// 键道宽度、滚动长度与音符尺寸完全沿用内容框布局，因此分辨率与物件大小都不变。
pub fn build_video_layout(
    skin_config: &ManiaSkinConfig,
    output_format: crate::render::geometry::OutputFormat,
) -> AnimationLayout {
    let layout = base_layout(skin_config, output_format);
    let content_width = layout.content.width;
    let content_height = layout.playfield_height;
    let canvas = crate::render::geometry::video_canvas(crate::render::geometry::PixelRect {
        x: 0,
        y: 0,
        width: content_width,
        height: content_height,
    });
    let mut layout = AnimationLayout {
        image_width: canvas.width as i64,
        image_height: canvas.height as i64,
        playfield_left: layout.playfield_left + canvas.origin_x,
        playfield_top: layout.playfield_top + canvas.origin_y,
        content: crate::render::geometry::PixelRect {
            x: canvas.origin_x,
            y: canvas.origin_y,
            width: content_width,
            height: content_height,
        },
        ..layout
    };
    if skin_config.stage_columns < skin_config.column_widths.len() {
        layout.arrange_dual_stages();
    }
    layout
}

/// 将 0..=1 的配置透明度转换为黑色轨道叠加层的 alpha 字节。
fn with_alpha(mut colour: Rgba, alpha: f64) -> Rgba {
    colour[3] = (alpha.clamp(0.0, 1.0) * 255.0).round() as u8;
    colour
}

pub fn build_scaled_columns(
    source_widths: &[i64],
    source_line_widths: &[i64],
    output_scale: f64,
) -> (Vec<i64>, Vec<i64>, i64) {
    // 皮肤宽度基于 2x 坐标，先固化为 1x 逻辑边界，再应用输出倍率。
    // 若直接按 0.5 * SCALE 缩放奇数宽度，误差会在每个时间列重复累积。
    let mut widths = Vec::with_capacity(source_widths.len());
    let mut offsets = Vec::with_capacity(source_widths.len());
    let mut cursor = source_line_widths.first().copied().unwrap_or(0).max(0);
    for (index, &source_width) in source_widths.iter().enumerate() {
        let logical_left = crate::render::geometry::scale_px(cursor as f64, 0.5);
        let left = crate::render::geometry::scale_px(logical_left as f64, output_scale);
        cursor += source_width.max(0);
        let logical_right = crate::render::geometry::scale_px(cursor as f64, 0.5);
        let right = crate::render::geometry::scale_px(logical_right as f64, output_scale);
        offsets.push(left);
        widths.push((right - left).max(1));
        if index + 1 < source_line_widths.len() {
            cursor += source_line_widths[index + 1].max(0);
        }
    }
    let logical_total = crate::render::geometry::scale_px(cursor as f64, 0.5);
    let total_width = crate::render::geometry::scale_px(logical_total as f64, output_scale).max(1);
    (widths, offsets, total_width)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lane_darken_alpha_is_converted_to_black_overlay_alpha() {
        assert_eq!(with_alpha([0, 0, 0, 255], 0.0), [0, 0, 0, 0]);
        assert_eq!(with_alpha([0, 0, 0, 255], 0.5), [0, 0, 0, 128]);
        assert_eq!(with_alpha([0, 0, 0, 255], 1.0), [0, 0, 0, 255]);
        assert_eq!(with_alpha([0, 0, 0, 255], -1.0), [0, 0, 0, 0]);
        assert_eq!(with_alpha([0, 0, 0, 255], 2.0), [0, 0, 0, 255]);
    }
}

//! osu!mania PNG 场景绘制：根据 CLI 传入的布局和对象绘制静态谱面图。

use crate::render::cpu::modes::mania::constants as mania_constants;

use crate::model::ManiaHitObject;
use crate::processing::parse::round_half_even;
use crate::processing::timeline::TimeAxis;
use crate::render::canvas::{Img, Rgba};
use crate::render::geometry::{output_scale, GameMode, OutputFormat, MANIA_PLAYFIELD_HEIGHT};
use crate::render::scene::SceneRect;
use crate::render::shared::draw::SkinnedImg;
use crate::render::shared::mania::notes::{NoteColors, NoteParts, NotePosition, NoteStyle};
use crate::render::text::{draw_text, text_size};
use crate::skin::Skin;

use super::{darken, format_sv_label};

#[cfg(feature = "replay")]
pub mod replay;

#[derive(Clone)]
pub struct TimingLine {
    pub time: i64,
    pub color: Rgba,
    pub show_label: bool,
    pub bpm_label: Option<String>,
}

pub struct ManiaPngLayout {
    pub column_count: i64,
    pub time_per_column: i64,
    pub column_height: i64,
    pub total_column_height: i64,
    pub lane_area_width: i64,
    pub column_width: i64,
    pub lane_widths: Vec<i64>,
    pub lane_left_offsets: Vec<i64>,
    pub top_buffer: i64,
    pub image_width: i64,
    pub image_height: i64,
    pub chart_start_time: i64,
    pub state_panel_width: i64,
}

fn png_column_left(column_index: i64, layout: &ManiaPngLayout) -> i64 {
    let mania_png_sizing = mania_constants::png::sizing();
    mania_png_sizing.PAGE_MARGIN_LEFT
        + mania_png_sizing.INFO_MARGIN_LEFT
        + column_index
            * (mania_png_sizing.INFO_MARGIN_LEFT
                + layout.column_width
                + mania_png_sizing.INFO_MARGIN_RIGHT
                + mania_png_sizing.COLUMN_GAP
                + layout.state_panel_width)
}

fn png_chart_top() -> i64 {
    let mania_png_sizing = mania_constants::png::sizing();
    mania_png_sizing.PAGE_MARGIN_TOP + mania_png_sizing.INFO_MARGIN_TOP
}

fn draw_column_background(
    image: &mut Img,
    key_count: i32,
    column_index: i64,
    layout: &ManiaPngLayout,
) {
    let mania_png_sizing = mania_constants::png::sizing();
    let column_left = png_column_left(column_index, layout);
    let chart_top = png_chart_top();
    let lane_area_left = column_left + mania_png_sizing.LEFT_PANEL_WIDTH;

    image.set_rect_size(
        column_left,
        chart_top,
        mania_png_sizing.LEFT_PANEL_WIDTH,
        layout.total_column_height,
        mania_constants::png::style::LEFT_PANEL_BACKGROUND,
    );

    for lane_index in 0..key_count as i64 {
        let lane_left = lane_area_left
            + layout.lane_left_offsets[lane_index as usize]
            + lane_index * mania_png_sizing.LANE_GAP;
        let lane_right = lane_left + layout.lane_widths[lane_index as usize];
        image.set_rect_size(
            lane_left,
            chart_top,
            lane_right - lane_left,
            layout.total_column_height,
            mania_constants::png::style::LANE_BACKGROUND,
        );
        if lane_index > 0 {
            let separator_width = crate::render::geometry::scale_stroke_px(
                1.0,
                crate::render::geometry::output_scale(
                    crate::render::geometry::GameMode::Mania,
                    crate::render::geometry::OutputFormat::Png,
                ),
            );
            image.set_rect_size(
                lane_left,
                chart_top,
                separator_width,
                layout.total_column_height,
                mania_constants::png::style::LANE_SEPARATOR,
            );
        }
    }
}

fn draw_timing_line(
    image: &mut Img,
    timing_line: &TimingLine,
    layout: &ManiaPngLayout,
    time_axis: TimeAxis,
) {
    let mania_png_sizing = mania_constants::png::sizing();
    let column_index =
        (timing_line.time.div_euclid(layout.time_per_column)).min(layout.column_count - 1);
    let local_time = timing_line.time - column_index * layout.time_per_column;
    let column_left = png_column_left(column_index, layout);
    let lane_area_left = column_left + mania_png_sizing.LEFT_PANEL_WIDTH;
    let chart_top = png_chart_top() + layout.top_buffer;
    let y = chart_top + layout.column_height
        - round_half_even(
            local_time as f64
                * crate::config::current()
                    .render
                    .mania
                    .png
                    .sizing
                    .PIXELS_PER_MS,
        );

    let line_height = crate::render::geometry::scale_stroke_px(
        1.0,
        crate::render::geometry::output_scale(
            crate::render::geometry::GameMode::Mania,
            crate::render::geometry::OutputFormat::Png,
        ),
    );
    image.set_rect_size(
        lane_area_left,
        y,
        layout.lane_area_width,
        line_height,
        timing_line.color,
    );

    if timing_line.show_label {
        let label = crate::render::text::format_seconds_tenths(
            time_axis.to_display(timing_line.time + layout.chart_start_time),
        );
        let (_, label_height) = text_size(&label, mania_png_sizing.TIME_LABEL_FONT_SIZE);
        let text_mid_y = label_height as f64 / 2.0;
        // 右侧信息区从轨道右边缘开始左对齐，避免长文本被推回轨道内部。
        let text_gap = crate::render::geometry::scale_px(
            4.0,
            crate::render::geometry::output_scale(
                crate::render::geometry::GameMode::Mania,
                crate::render::geometry::OutputFormat::Png,
            ),
        );
        let label_x = column_left + layout.column_width + text_gap;
        let label_y = (chart_top as f64).max(y as f64 - text_mid_y).floor() as i64;
        draw_text(
            image,
            label_x,
            label_y,
            &label,
            mania_png_sizing.TIME_LABEL_FONT_SIZE,
            mania_constants::png::style::RULER_TEXT_COLOR,
        );

        if let Some(ref bpm_label) = timing_line.bpm_label {
            let (_, bpm_h) = text_size(bpm_label, mania_png_sizing.TIME_LABEL_FONT_SIZE);
            let bpm_x = column_left + layout.column_width + text_gap;
            let bpm_gap = crate::render::geometry::scale_px(
                3.0,
                crate::render::geometry::output_scale(
                    crate::render::geometry::GameMode::Mania,
                    crate::render::geometry::OutputFormat::Png,
                ),
            );
            let bpm_y = (label_y + label_height as i64 + bpm_gap)
                .min(mania_png_sizing.PAGE_MARGIN_TOP + layout.total_column_height - bpm_h as i64);
            draw_text(
                image,
                bpm_x,
                bpm_y,
                bpm_label,
                mania_png_sizing.TIME_LABEL_FONT_SIZE,
                mania_constants::png::style::RULER_TEXT_COLOR,
            );
        }
    }
}

/// 合并外部皮肤中适用于长图的列宽与列间距参数，不引入实时舞台偏移。
pub fn merge_png_skin_columns(
    skin: &Skin,
    key_count: i32,
    base_config: &super::skin::ManiaSkinConfig,
) -> (Vec<i64>, Vec<i64>) {
    let (widths, _, gaps) =
        crate::render::shared::mania::layout::merge_column_config(skin, key_count, base_config);
    (widths, gaps)
}

fn draw_png_objects(
    image: &mut Img,
    objects: &[ManiaHitObject],
    palette: &[Rgba],
    layout: &ManiaPngLayout,
    skin: Option<&Skin>,
) {
    let sizing = mania_constants::png::sizing();
    let styles = skin.map(|skin| {
        let scale = output_scale(GameMode::Mania, OutputFormat::Png);
        let unit_scale = (MANIA_PLAYFIELD_HEIGHT * scale / 480.0) as f32;
        NoteStyle::for_columns(
            skin,
            &layout.lane_widths,
            unit_scale,
            false,
            sizing.NOTE_HEAD_HEIGHT,
            sizing.NOTE_SIDE_PADDING,
        )
    });
    let first = png_column_left(0, layout);
    let notes = ChartNotes {
        sizing,
        layout,
        palette,
        skin: skin.zip(styles.as_deref()),
        first,
        stride: png_column_left(1, layout) - first,
        top: png_chart_top(),
        pixels_per_ms: crate::config::current()
            .render
            .mania
            .png
            .sizing
            .PIXELS_PER_MS,
    };
    let mut canvas = SkinnedImg::chart(image);
    for object in objects {
        notes.draw(&mut canvas, object);
    }
}

struct ChartNotes<'a> {
    sizing: mania_constants::png::Sizing,
    layout: &'a ManiaPngLayout,
    palette: &'a [Rgba],
    skin: Option<(&'a Skin, &'a [NoteStyle])>,
    first: i64,
    stride: i64,
    top: i64,
    pixels_per_ms: f64,
}

impl ChartNotes<'_> {
    fn draw(&self, canvas: &mut SkinnedImg<'_>, hit_object: &ManiaHitObject) {
        let mania_png_sizing = self.sizing;
        let layout = self.layout;
        let palette = self.palette;
        let start_column =
            (hit_object.start_time.div_euclid(layout.time_per_column)).min(layout.column_count - 1);
        let end_column =
            (hit_object.end_time.div_euclid(layout.time_per_column)).min(layout.column_count - 1);
        let lane = (hit_object.lane.max(0) as usize).min(palette.len() - 1);
        let lane_color = palette[lane];
        let hold_color = darken(lane_color, 0.5);
        let skinned = self.skin.map(|(skin, styles)| {
            let parts = NoteParts::new(
                skin.mania.columns.get(lane),
                hit_object.is_long_note,
                0.0,
                60.0,
                0.0,
            );
            (&styles[lane], parts)
        });

        for column_index in start_column..=end_column {
            let column_left = self.first + column_index * self.stride;
            let lane_area_left = column_left + mania_png_sizing.LEFT_PANEL_WIDTH;
            let chart_top = self.top;
            let chart_axis_top = chart_top + layout.top_buffer;
            let chart_bottom = chart_axis_top + layout.column_height;
            let col_x = lane_area_left
                + layout.lane_left_offsets[lane]
                + lane as i64 * mania_png_sizing.LANE_GAP;
            let column_time = column_index * layout.time_per_column;
            let y_at = |time: i64| {
                chart_bottom - round_half_even((time - column_time) as f64 * self.pixels_per_ms)
            };
            if let Some((style, parts)) = &skinned {
                // 跨列长条使用完整起止时间，换列只改变裁剪窗口。顶部留白仅容纳本列的端点。
                let top = if column_index == end_column {
                    chart_top
                } else {
                    chart_axis_top
                };
                let clip = SceneRect {
                    x: col_x as f32,
                    y: top as f32,
                    width: layout.lane_widths[lane] as f32,
                    height: (chart_bottom - top) as f32,
                };
                let start = y_at(hit_object.start_time);
                style.draw(
                    canvas,
                    clip,
                    parts,
                    NotePosition {
                        start,
                        head: (column_index == start_column).then_some(start),
                        tail: y_at(hit_object.end_time),
                    },
                    NoteColors {
                        tint: [255; 4],
                        head: lane_color,
                        body: hold_color,
                    },
                    |_, a| a,
                );
                continue;
            }
            let lane_left = col_x + mania_png_sizing.NOTE_SIDE_PADDING;
            let lane_right =
                lane_left + layout.lane_widths[lane] - mania_png_sizing.NOTE_SIDE_PADDING * 2;
            let segment_start = hit_object
                .start_time
                .max(column_index * layout.time_per_column);
            let segment_end = hit_object
                .end_time
                .min((column_index + 1) * layout.time_per_column);
            let y_start = y_at(segment_start);
            let y_end = y_at(segment_end);
            if hit_object.is_long_note {
                let body_top =
                    chart_top.max(y_end.min(y_start - mania_png_sizing.NOTE_HEAD_HEIGHT));
                let body_bottom = chart_bottom.min(y_start);
                if body_top < body_bottom {
                    canvas.image.set_rect_size(
                        lane_left,
                        body_top,
                        lane_right - lane_left,
                        body_bottom - body_top,
                        hold_color,
                    );
                }
            }
            if !hit_object.is_long_note || column_index == start_column {
                let head_top = chart_top.max(y_start - mania_png_sizing.NOTE_HEAD_HEIGHT);
                let head_bottom = chart_bottom.min(y_start);
                if head_top < head_bottom {
                    canvas.image.set_rect_size(
                        lane_left,
                        head_top,
                        lane_right - lane_left,
                        head_bottom - head_top,
                        lane_color,
                    );
                }
            }
        }
    }
}

fn draw_sv_indicator(image: &mut Img, sv_change: (i64, f64), layout: &ManiaPngLayout) {
    let mania_png_sizing = mania_constants::png::sizing();
    let (time, sv) = sv_change;
    let column_index = (time.div_euclid(layout.time_per_column)).min(layout.column_count - 1);
    let local_time = time - column_index * layout.time_per_column;
    let column_left = png_column_left(column_index, layout);
    let chart_top = png_chart_top() + layout.top_buffer;
    let y = chart_top + layout.column_height
        - round_half_even(
            local_time as f64
                * crate::config::current()
                    .render
                    .mania
                    .png
                    .sizing
                    .PIXELS_PER_MS,
        );

    let label = format_sv_label(sv);
    let (label_width, label_height) = text_size(&label, mania_png_sizing.SV_TEXT_FONT_SIZE);
    let text_mid_y = label_height as f64 / 2.0;
    let label_gap = crate::render::geometry::scale_px(
        1.0,
        crate::render::geometry::output_scale(
            crate::render::geometry::GameMode::Mania,
            crate::render::geometry::OutputFormat::Png,
        ),
    );
    let label_x = (column_left - label_gap - label_width as i64).max(0);
    let label_y = (chart_top as f64).max(y as f64 - text_mid_y).floor() as i64;
    draw_text(
        image,
        label_x,
        label_y,
        &label,
        mania_png_sizing.SV_TEXT_FONT_SIZE,
        mania_constants::png::style::SV_TEXT_COLOR,
    );
}

/// 按 `ManiaPngLayout` 绘制整张 mania 静态谱面图。
#[allow(clippy::too_many_arguments)]
pub fn render_mania_png_scene(
    layout: &ManiaPngLayout,
    key_count: i32,
    palette: &[Rgba],
    hit_objects: &[ManiaHitObject],
    timing_lines: &[TimingLine],
    sv_changes: &[(i64, f64)],
    time_axis: TimeAxis,
) -> Img {
    render_mania_png_scene_with_skin(
        layout,
        key_count,
        palette,
        hit_objects,
        timing_lines,
        sv_changes,
        time_axis,
        None,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn render_mania_png_scene_with_skin(
    layout: &ManiaPngLayout,
    key_count: i32,
    palette: &[Rgba],
    hit_objects: &[ManiaHitObject],
    timing_lines: &[TimingLine],
    sv_changes: &[(i64, f64)],
    time_axis: TimeAxis,
    skin: Option<&Skin>,
) -> Img {
    let mut image = render_background(layout, key_count, timing_lines, sv_changes, time_axis);

    draw_png_objects(&mut image, hit_objects, palette, layout, skin);

    image
}

fn render_background(
    layout: &ManiaPngLayout,
    key_count: i32,
    timing_lines: &[TimingLine],
    sv_changes: &[(i64, f64)],
    time_axis: TimeAxis,
) -> Img {
    let mut image = Img::new(
        layout.image_width as u32,
        layout.image_height as u32,
        mania_constants::png::style::IMAGE_BACKGROUND,
    );

    for column_index in 0..layout.column_count {
        draw_column_background(&mut image, key_count, column_index, layout);
    }

    let mut last_label_time: Option<i64> = None;
    for timing_line in timing_lines {
        let mut tl = timing_line.clone();
        if tl.show_label {
            if let Some(prev) = last_label_time {
                if (tl.time - prev).abs()
                    < crate::config::current()
                        .render
                        .mania
                        .png
                        .style
                        .TIME_LABEL_MIN_INTERVAL_MS
                {
                    tl.show_label = false;
                }
            }
            if tl.show_label {
                last_label_time = Some(tl.time);
            }
        }
        draw_timing_line(&mut image, &tl, layout, time_axis);
    }

    for sv_change in sv_changes {
        draw_sv_indicator(&mut image, *sv_change, layout);
    }

    image
}

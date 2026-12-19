//! 各模式共用的节奏标签与小节线生成。

use crate::domain::models::TimingPoint;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MeasureLine {
    pub time: f64,
}

/// 按 osu! 的 `BarLineGenerator` 生成每个红线区段的小节线。
pub fn generate_measure_lines(
    timing_points: &[TimingPoint],
    first_hit_time: i64,
    last_hit_time: i64,
) -> Vec<MeasureLine> {
    let redlines: Vec<&TimingPoint> = timing_points
        .iter()
        .filter(|point| point.uninherited)
        .collect();
    if redlines.is_empty() {
        return Vec::new();
    }

    let generation_start = first_hit_time.min(0) as f64;
    let last_hit_time = last_hit_time as f64 + 1.0;
    let mut lines = Vec::new();

    for (index, point) in redlines.iter().enumerate() {
        let meter = point.meter.max(1) as f64;
        let bar_length = point.beat_length * meter;
        if !bar_length.is_finite() || bar_length <= 0.0 {
            continue;
        }

        let end_time = redlines
            .get(index + 1)
            .map(|next| next.time)
            .unwrap_or(last_hit_time + bar_length);
        let mut time = if point.time > generation_start {
            point.time
        } else {
            point.time + ((generation_start - point.time) / bar_length).ceil() * bar_length
        };
        if point.omit_first_bar_line {
            time += bar_length;
        }

        // 损坏谱面的极端拍长不能让预览生成无限数量的物件。
        while time < end_time && lines.len() < 100_000 {
            let rounded = time.round();
            if (time - rounded).abs() <= 1e-7 {
                time = rounded;
            }
            lines.push(MeasureLine { time });
            time += bar_length;
        }
    }

    lines
}

/// 返回指定时间生效的非继承 BPM；首条红线之前的静音段沿用首条红线 BPM。
pub fn bpm_at(timing_points: &[TimingPoint], time: i64) -> Option<f64> {
    let mut first = None;
    let mut active = None;

    for point in timing_points.iter().filter(|point| {
        point.uninherited && point.beat_length.is_finite() && point.beat_length > 0.0
    }) {
        let bpm = 60_000.0 / point.beat_length;
        first.get_or_insert(bpm);
        if point.time <= time as f64 {
            active = Some(bpm);
        } else {
            break;
        }
    }

    active.or(first)
}

pub fn format_bpm(bpm: f64) -> String {
    if (bpm - bpm.round()).abs() < 0.05 {
        format!("{:.0} BPM", bpm)
    } else {
        format!("{:.1} BPM", bpm)
    }
}

/// 背景视频在两端各用 500ms 淡入淡出，短视频取两者的较低可见度。
pub const VIDEO_FADE_MS: i64 = 500;

pub fn video_visibility_alpha(video_ms: i64, duration_ms: i64) -> f64 {
    if video_ms < 0 || video_ms >= duration_ms.max(1) {
        return 0.0;
    }
    let fade_in = video_ms as f64 / VIDEO_FADE_MS as f64;
    let fade_out = (duration_ms - video_ms) as f64 / VIDEO_FADE_MS as f64;
    fade_in.min(fade_out).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn point(time: f64, beat_length: f64) -> TimingPoint {
        TimingPoint {
            time,
            beat_length,
            meter: 4,
            uninherited: true,
            kiai_mode: false,
            omit_first_bar_line: false,
            sample_set: 0,
            sample_index: 0,
            sample_volume: 100,
        }
    }

    #[test]
    fn bpm_lookup_carries_first_redline_through_leading_silence() {
        let points = [point(1_000.0, 500.0), point(3_000.0, 250.0)];
        assert_eq!(bpm_at(&points, 0), Some(120.0));
        assert_eq!(bpm_at(&points, 2_000), Some(120.0));
        assert_eq!(bpm_at(&points, 3_000), Some(240.0));
    }

    #[test]
    fn bpm_format_keeps_meaningful_fraction() {
        assert_eq!(format_bpm(180.0), "180 BPM");
        assert_eq!(format_bpm(179.94), "179.9 BPM");
    }
}

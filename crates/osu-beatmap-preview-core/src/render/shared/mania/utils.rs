//! mania 共享辅助函数：键数解析、模组应用、SV 变化、轨道配色和时间工具。

use crate::domain::errors::PreviewError;
use crate::domain::models::{Beatmap, ManiaHitObject, TimingPoint};
use crate::domain::parser::round_half_even;
pub use crate::domain::rulesets::mania::columns_per_stage;
use crate::render::canvas::Rgba;
use std::collections::BTreeMap;

const MAX_KEY_COUNT: i32 = 18;

pub fn lane_palette(key_count: i32) -> Vec<Rgba> {
    use super::constants::style::{
        MANIA_COLOR_B, MANIA_COLOR_G, MANIA_COLOR_R, MANIA_COLOR_W, MANIA_COLOR_Y,
    };

    let (w, b, g, y, r) = (
        MANIA_COLOR_W,
        MANIA_COLOR_B,
        MANIA_COLOR_G,
        MANIA_COLOR_Y,
        MANIA_COLOR_R,
    );
    match key_count {
        1 => vec![w],
        2 => vec![w, w],
        3 => vec![w, b, w],
        4 => vec![w, b, b, w],
        5 => vec![w, g, y, g, w],
        6 => vec![w, g, w, w, g, w],
        7 => vec![w, g, w, y, w, g, w],
        8 => vec![b, w, g, w, w, g, w, b],
        9 => vec![b, w, g, w, y, w, g, w, b],
        10 => vec![b, w, g, w, y, y, w, g, w, b],
        11 => vec![b, w, g, w, y, r, y, w, g, w, b],
        12 => vec![y, b, w, g, w, y, y, w, g, w, b, y],
        13 => vec![y, b, w, g, w, y, r, y, w, g, w, b, y],
        14 => vec![w, y, b, w, g, w, y, y, w, g, w, b, y, w],
        15 => vec![w, y, b, w, g, w, y, r, y, w, g, w, b, y, w],
        16 => vec![g, w, y, b, w, g, w, y, y, w, g, w, b, y, w, g],
        17 => vec![g, w, y, b, w, g, w, y, r, y, w, g, w, b, y, w, g],
        18 => vec![b, g, w, y, b, w, g, w, y, y, w, g, w, b, y, w, g, b],
        _ => unreachable!("key count clamped to [1, 18]"),
    }
}

pub fn darken(color: Rgba, ratio: f64) -> Rgba {
    [
        (color[0] as f64 * (1.0 - ratio)) as u8,
        (color[1] as f64 * (1.0 - ratio)) as u8,
        (color[2] as f64 * (1.0 - ratio)) as u8,
        255,
    ]
}

pub fn resolve_key_count(beatmap: &Beatmap) -> Result<i32, PreviewError> {
    let cs = beatmap
        .difficulty
        .get_f64("CircleSize")
        .ok_or_else(|| PreviewError::new("beatmap difficulty missing CircleSize"))?;
    Ok((cs.trunc() as i32).clamp(1, MAX_KEY_COUNT))
}

pub fn mania_objects(beatmap: &Beatmap) -> Vec<ManiaHitObject> {
    beatmap
        .hit_objects
        .as_mania()
        .map(|v| v.to_vec())
        .unwrap_or_default()
}

pub fn is_native_mania(beatmap: &Beatmap) -> bool {
    let source_mode = beatmap
        .general
        .get("PreviewSourceMode")
        .or_else(|| beatmap.general.get("Mode"))
        .unwrap_or("3");
    source_mode.trim() == "3"
}

pub fn beat_length_at(time: i64, timing_points: &[TimingPoint]) -> f64 {
    let mut beat_length = timing_points.first().map_or(500.0, |p| p.beat_length);
    for point in timing_points {
        if point.time > time as f64 {
            break;
        }
        if point.uninherited {
            beat_length = point.beat_length;
        }
    }
    beat_length
}

/// IN 模组：将同轨相邻音符间隔转换为长按，并丢弃最后一个音符。
pub fn apply_inverse_mod(
    hit_objects: &[ManiaHitObject],
    timing_points: &[TimingPoint],
) -> Vec<ManiaHitObject> {
    if hit_objects.is_empty() {
        return Vec::new();
    }
    let mut by_lane: BTreeMap<i32, Vec<ManiaHitObject>> = BTreeMap::new();
    for ho in hit_objects {
        by_lane.entry(ho.lane).or_default().push(ho.clone());
    }

    let mut result: Vec<ManiaHitObject> = Vec::new();
    for (lane, mut lane_objects) in by_lane {
        lane_objects.sort_by_key(|ho| (ho.start_time, ho.end_time));
        for pair in lane_objects.windows(2) {
            let (current, next_object) = (&pair[0], &pair[1]);
            let gap = (next_object.start_time - current.start_time) as f64;
            let beat_length = beat_length_at(next_object.start_time, timing_points);
            let duration = (gap / 2.0).max(gap - beat_length / 4.0);
            let end_time = current
                .start_time
                .max(round_half_even(current.start_time as f64 + duration));
            result.push(ManiaHitObject {
                lane,
                start_time: current.start_time,
                end_time,
                is_long_note: end_time > current.start_time,
                samples: current.samples.clone(),
            });
        }
    }
    result.sort_by_key(|ho| (ho.start_time, ho.end_time, ho.lane));
    result
}

/// HO 模组：长按变为头部单点，普通音符保持不变。
pub fn apply_hold_off_mod(hit_objects: &[ManiaHitObject]) -> Vec<ManiaHitObject> {
    let mut result: Vec<ManiaHitObject> = hit_objects
        .iter()
        .map(|ho| ManiaHitObject {
            lane: ho.lane,
            start_time: ho.start_time,
            end_time: ho.start_time,
            is_long_note: false,
            samples: ho.samples.clone(),
        })
        .collect();
    result.sort_by_key(|ho| (ho.start_time, ho.end_time, ho.lane));
    result
}

/// MR 按最终键数翻转整个键盘（包括 DS 转谱），仅改变轨道，不改变音符时间和类型。
pub fn apply_mirror_mod(hit_objects: &mut [ManiaHitObject], key_count: i32) {
    for ho in hit_objects {
        ho.lane = key_count - 1 - ho.lane;
    }
}

pub fn build_sv_changes(timing_points: &[TimingPoint], chart_end_time: i64) -> Vec<(i64, f64)> {
    let mut changes: Vec<(i64, f64)> = Vec::new();
    let mut prev_sv: Option<f64> = None;
    for point in timing_points {
        if point.uninherited
            || !matches!(
                point.beat_length.partial_cmp(&0.0),
                Some(std::cmp::Ordering::Less)
            )
            || point.time < 0.0
            || point.time > chart_end_time as f64
        {
            continue;
        }
        let sv = -100.0 / point.beat_length;
        if prev_sv.is_none_or(|prev| (sv - prev).abs() > 0.001) {
            changes.push((point.time.trunc() as i64, sv));
            prev_sv = Some(sv);
        }
    }
    changes
}

pub fn format_sv_label(sv: f64) -> String {
    let rounded = (sv * 10.0).round() / 10.0;
    if sv == rounded {
        format!("{sv:.1}x")
    } else {
        format!("{sv:.2}x")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mirror_reverses_lanes_and_preserves_note_data() {
        for key_count in 1..=MAX_KEY_COUNT {
            let original: Vec<_> = (0..key_count)
                .map(|lane| ManiaHitObject {
                    lane,
                    start_time: lane as i64 * 100,
                    end_time: lane as i64 * 100 + if lane % 2 == 0 { 0 } else { 500 },
                    is_long_note: lane % 2 != 0,
                    samples: Vec::new(),
                })
                .collect();
            let mut mirrored = original.clone();
            apply_mirror_mod(&mut mirrored, key_count);
            for (before, after) in original.iter().zip(&mirrored) {
                assert_eq!(after.lane, key_count - 1 - before.lane);
                assert_eq!(after.start_time, before.start_time);
                assert_eq!(after.end_time, before.end_time);
                assert_eq!(after.is_long_note, before.is_long_note);
            }
            apply_mirror_mod(&mut mirrored, key_count);
            assert!(original
                .iter()
                .zip(&mirrored)
                .all(|(a, b)| a.lane == b.lane));
        }
        apply_mirror_mod(&mut [], 4);
    }
}

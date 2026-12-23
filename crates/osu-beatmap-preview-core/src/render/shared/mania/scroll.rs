//! Mania 速度变化、滚动距离与可见区间的换算。
use super::animation::AnimationLayout;
use crate::domain::models::{Beatmap, ManiaHitObject, TimingPoint};
use crate::domain::parser::round_half_even;
use crate::render::shared::mania::constants;
/// 将谱面时间映射为连续滚动距离，同时处理 BPM 和 SV 变化。
pub struct ScrollMap {
    starts: Vec<f64>,
    positions: Vec<f64>,
    multipliers: Vec<f64>,
}

impl ScrollMap {
    pub(crate) fn barlines(&self, beatmap: &Beatmap, objects: &[ManiaHitObject]) -> Vec<f64> {
        let Some(first) = objects.first() else {
            return Vec::new();
        };
        let last = objects
            .iter()
            .map(|o| o.end_time)
            .max()
            .unwrap_or(first.start_time);
        crate::render::timing::generate_measure_lines(
            &beatmap.timing_points,
            first.start_time,
            last,
        )
        .into_iter()
        .map(|line| self.position_at(line.time))
        .collect()
    }

    pub fn position_at(&self, time: f64) -> f64 {
        let index = self
            .starts
            .partition_point(|s| *s <= time)
            .saturating_sub(1);
        self.positions[index] + (time - self.starts[index]) * self.multipliers[index]
    }
}

/// 对应 DrawableManiaRuleset.updateTimeRange()：根据 HitPosition 调整 33 速基础窗口。
pub fn compute_time_range(speed_multiplier: f64, hit_position: f64, scroll_speed: f64) -> f64 {
    let hit_position_scale = (constants::FRAME_HEIGHT as f64 - hit_position)
        / (constants::FRAME_HEIGHT as f64 - constants::DEFAULT_HIT_POSITION_FROM_BOTTOM);
    (constants::BASE_TIME_RANGE_MS / scroll_speed * hit_position_scale * speed_multiplier).max(1.0)
}

pub fn build_scroll_map(
    beatmap: &Beatmap,
    hit_objects: &[ManiaHitObject],
    constant: bool,
    allow_sv: bool,
) -> ScrollMap {
    if constant {
        return ScrollMap {
            starts: vec![0.0],
            positions: vec![0.0],
            multipliers: vec![1.0],
        };
    }

    let timing_points = &beatmap.timing_points;
    let mut starts: Vec<f64> = Vec::new();
    let mut multipliers: Vec<f64> = Vec::new();
    let base_beat_length = most_common_beat_length(timing_points, hit_objects);
    let mut current_beat_length = base_beat_length;
    let mut current_scroll_speed;

    for point in timing_points {
        if point.uninherited {
            current_beat_length = point.beat_length;
            current_scroll_speed = 1.0;
        } else if allow_sv && point.beat_length < 0.0 {
            // 绿线 beat_length 为负；osu! 使用 -100 / beat_length 编码 SV。
            current_scroll_speed = -100.0 / point.beat_length;
        } else {
            continue;
        }
        starts.push(point.time);
        multipliers.push(current_scroll_speed * base_beat_length / current_beat_length);
    }

    if starts.is_empty() {
        starts.push(0.0);
        multipliers.push(1.0);
    } else if starts[0] > 0.0 {
        starts.insert(0, 0.0);
        multipliers.insert(0, multipliers[0]);
    }

    let mut positions = vec![0.0];
    for index in 1..starts.len() {
        positions.push(
            positions[index - 1] + (starts[index] - starts[index - 1]) * multipliers[index - 1],
        );
    }
    ScrollMap {
        starts,
        positions,
        multipliers,
    }
}

fn most_common_beat_length(timing_points: &[TimingPoint], hit_objects: &[ManiaHitObject]) -> f64 {
    let red_lines: Vec<&TimingPoint> = timing_points
        .iter()
        .filter(|p| p.uninherited && p.beat_length > 0.0)
        .collect();
    if red_lines.is_empty() {
        return 500.0;
    }

    let last_time = if hit_objects.is_empty() {
        red_lines.last().unwrap().time
    } else {
        hit_objects.iter().map(|ho| ho.end_time).max().unwrap() as f64
    };

    let mut buckets: Vec<(i64, f64)> = Vec::new();
    for (index, point) in red_lines.iter().enumerate() {
        let duration = if point.time > last_time {
            0.0
        } else {
            let current_time = if index == 0 { 0.0 } else { point.time };
            let next_time = if index == red_lines.len() - 1 {
                last_time
            } else {
                red_lines[index + 1].time
            };
            (next_time - current_time).max(0.0)
        };

        let key = round_half_even(point.beat_length * 1000.0);
        match buckets.iter_mut().find(|(k, _)| *k == key) {
            Some((_, total)) => *total += duration,
            None => buckets.push((key, duration)),
        }
    }

    let mut most_common = buckets[0];
    for &bucket in &buckets[1..] {
        if bucket.1 > most_common.1 {
            most_common = bucket;
        }
    }
    let most_common = most_common.0 as f64 / 1000.0;
    let min_beat_length = red_lines
        .iter()
        .map(|p| p.beat_length)
        .fold(f64::MAX, f64::min);
    let max_beat_length = red_lines
        .iter()
        .map(|p| p.beat_length)
        .fold(f64::MIN, f64::max);
    most_common.min(max_beat_length).max(min_beat_length)
}

/// 滚动距离窗口 `[lo, hi]`，窗口外不可能有可见音符；用它二分查找预计算的
/// `pos_start` 数组，避免每帧扫描全部音符。
///
/// 单位是滚动距离（position_at）而非谱面时间：可变 SV 下时间与位置非线性，基于
/// 时间的窗口会丢弃屏幕内音符。`lo`/`hi` 覆盖游戏区域并额外留出 `note_head_height`，
/// 下界再减去 `max_hold_position`（距离空间中最宽的长按主体），保证 `end_time` 仍
/// 在屏幕内的长按不被截断。`draw_gif_hit_object` 内部仍做 y 裁剪保证像素精度。
#[inline]
pub fn visible_pos_window(
    snapshot_pos: f64,
    layout: &AnimationLayout,
    pixels_per_scroll_unit: f64,
    max_hold_position: f64,
) -> (f64, f64) {
    // 最远可见的未来音符头位于 y = playfield_top - note_head_height。
    // 即判定线上方距离为 hit_position_y + note_head_height。
    let future_dist =
        (layout.hit_position_y + layout.note_head_height) as f64 / pixels_per_scroll_unit;
    // 最远可见的过去音符位于 y = playfield_bottom + note_head_height，
    // 即 distance = -(playfield_height - hit_position_y + note_head_height)。
    let past_dist = (layout.playfield_height - layout.hit_position_y + layout.note_head_height)
        as f64
        / pixels_per_scroll_unit;
    (
        snapshot_pos - past_dist - max_hold_position,
        snapshot_pos + future_dist,
    )
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    pub(crate) fn variable_sv_map() -> ScrollMap {
        ScrollMap {
            starts: vec![0.0, 1_000.0, 2_000.0, 4_000.0],
            positions: vec![0.0, 1_000.0, 1_250.0, 5_250.0],
            multipliers: vec![1.0, 0.25, 2.0, 0.5],
        }
    }
}

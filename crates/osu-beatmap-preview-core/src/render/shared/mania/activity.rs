//! 按键、长按和打击光效共用的按列时间轴。
use crate::domain::models::ManiaHitObject;
pub(crate) const FADE_IN_MS: f64 = 80.0;
pub(crate) const FADE_OUT_MS: f64 = 120.0;
const STAGE_FADE_MS: f64 = 250.0;
// ManiaAutoGenerator 的点按松键延迟与 LegacyKeyArea 的抬键显示延迟是两个时钟。
const PREVIEW_KEY_PRESS_MS: f64 = 20.0;

/// 按列索引的打击时间与长条区间，支持 seek 时二分查询。
pub(crate) struct LaneActivity {
    hits: Vec<Vec<f64>>,
    tails: Vec<Vec<f64>>,
    releases: Vec<Vec<f64>>,
    holds: Vec<Vec<(f64, f64)>>,
    hold_max_end: Vec<Vec<f64>>,
}

impl LaneActivity {
    pub fn preview(hit_objects: &[ManiaHitObject], key_count: i32) -> Self {
        let lanes = key_count.max(1) as usize;
        let mut activity = LaneActivity::new(lanes);
        let mut next_start = vec![f64::INFINITY; lanes];
        // 同列下一次打击可能早于正常松键，按 lazer 自动游玩的规则提前释放。
        for obj in hit_objects.iter().rev() {
            let lane = (obj.lane.max(0) as usize).min(lanes - 1);
            let start = obj.start_time as f64;
            let end = obj.end_time as f64;
            activity.push_hit(lane, start);
            let release = if obj.is_long_note && end > start {
                activity.push_hold(lane, start, end);
                activity.tails[lane].push(end);
                end
            } else {
                let delay = if obj.is_long_note {
                    1.0
                } else {
                    PREVIEW_KEY_PRESS_MS
                };
                let gap = next_start[lane] - start;
                start + if gap <= delay { gap * 0.9 } else { delay }
            };
            activity.releases[lane].push(release);
            next_start[lane] = start;
        }
        activity.finish();
        activity
    }

    pub fn new(keys: usize) -> Self {
        Self {
            hits: vec![Vec::new(); keys],
            tails: vec![Vec::new(); keys],
            releases: vec![Vec::new(); keys],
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
        for hits in self
            .hits
            .iter_mut()
            .chain(&mut self.releases)
            .chain(&mut self.tails)
        {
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

    #[cfg(feature = "replay")]
    pub fn record_releases(&mut self, frames: &[crate::replay::ReplayFrame]) {
        let mut previous = 0;
        for frame in frames {
            let mut released = previous & !frame.keys;
            while released != 0 {
                if let Some(times) = self.releases.get_mut(released.trailing_zeros() as usize) {
                    times.push(frame.time_ms as f64);
                }
                released &= released - 1;
            }
            previous = frame.keys;
        }
    }

    fn release_age(&self, lane: usize, time: f64) -> f64 {
        let releases = &self.releases[lane];
        let end = releases.partition_point(|&t| t <= time);
        releases[..end].last().map_or(f64::INFINITY, |t| time - t)
    }

    pub fn stage_intensity(&self, lane: usize, time: f64, pressed: bool) -> f32 {
        if pressed {
            return 1.0;
        }
        (1.0 - self.release_age(lane, time) / STAGE_FADE_MS).max(0.0) as f32
    }

    // 列背景灯松键立即开始收缩，按键贴图单独保持到 Legacy 爆闪达到峰值。
    pub fn key_image_mask(&self, time: f64, pressed: u32) -> u32 {
        let mut mask = pressed;
        for lane in 0..self.lane_count().min(32) {
            if self.release_age(lane, time) < FADE_IN_MS {
                mask |= 1 << lane;
            }
        }
        mask
    }

    // 每次判定独立播放，同列连打不能截断前一次闪光。
    pub fn hit_ages(&self, lane: usize, time: f64) -> impl Iterator<Item = f64> + '_ {
        [&self.hits[lane], &self.tails[lane]]
            .into_iter()
            .flat_map(move |hits| {
                let start = hits.partition_point(|&t| t <= time - FADE_IN_MS - FADE_OUT_MS);
                let end = hits.partition_point(|&t| t <= time);
                hits[start..end].iter().map(move |t| time - t)
            })
    }

    pub fn hold_lights(&self, lane: usize, time: f64) -> impl Iterator<Item = (f64, f64)> + '_ {
        let holds = &self.holds[lane];
        let first = self.hold_max_end[lane].partition_point(|&end| end + FADE_OUT_MS <= time);
        let last = holds.partition_point(|&(start, _)| start <= time);
        holds[first..last].iter().filter_map(move |&(start, end)| {
            (time < end + FADE_OUT_MS).then_some((time - start, end - start))
        })
    }

    #[cfg(feature = "replay")]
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

    /// 普通预览根据当前打击与长条区间推算按下掩码。
    pub fn pressed_mask(&self, time_ms: f64) -> u32 {
        let mut mask = 0u32;
        for lane in 0..self.hits.len().min(32) {
            let starts = self.hits[lane].partition_point(|&t| t <= time_ms);
            let ends = self.releases[lane].partition_point(|&t| t <= time_ms);
            if starts > ends {
                mask |= 1u32 << lane;
            }
        }
        mask
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_releases_drive_column_fade_before_the_key_image_changes() {
        let tap = |start_time| ManiaHitObject {
            start_time,
            ..Default::default()
        };
        let hold = ManiaHitObject {
            lane: 1,
            end_time: 1300,
            is_long_note: true,
            ..tap(1000)
        };
        let activity = LaneActivity::preview(&[tap(1000), hold, tap(1010)], 2);
        assert_eq!(activity.pressed_mask(1009.), 0b10);
        assert_eq!(activity.pressed_mask(1010.), 0b11);
        assert_eq!(activity.pressed_mask(1030.), 0b10);
        assert_eq!(activity.key_image_mask(1109., 0b10), 0b11);
        assert_eq!(activity.key_image_mask(1110., 0b10), 0b10);
        assert_eq!(activity.pressed_mask(1300.), 0);
        assert_eq!(activity.key_image_mask(1379., 0), 0b10);
        assert_eq!(activity.key_image_mask(1380., 0), 0);
    }
}

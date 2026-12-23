//! 按键、长按和打击光效共用的按列时间轴。
use crate::domain::models::ManiaHitObject;
pub(crate) const LIGHTING_N_DURATION_MS: f64 = 200.0;
const PREVIEW_KEY_PRESS_MS: f64 = 80.0;

/// 按列索引的打击时间与长条区间，支持 seek 时二分查询。
pub(crate) struct LaneActivity {
    hits: Vec<Vec<f64>>,
    holds: Vec<Vec<(f64, f64)>>,
    hold_max_end: Vec<Vec<f64>>,
}

impl LaneActivity {
    pub fn preview(hit_objects: &[ManiaHitObject], key_count: i32) -> Self {
        let lanes = key_count.max(1) as usize;
        let mut activity = LaneActivity::new(lanes);
        for obj in hit_objects {
            let lane = (obj.lane.max(0) as usize).min(lanes - 1);
            activity.push_hit(lane, obj.start_time as f64);
            if obj.is_long_note {
                activity.push_hold(lane, obj.start_time as f64, obj.end_time as f64);
            }
        }
        activity.finish();
        activity
    }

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

    /// 普通预览根据当前打击与长条区间推算按下掩码。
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

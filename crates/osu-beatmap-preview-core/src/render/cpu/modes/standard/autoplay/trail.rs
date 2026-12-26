//! 根据贴图显示宽度重建连续拖影的间距和生成时间。

use super::{lerp, Frame};
use std::sync::{Arc, Mutex};

const MAX_PARTS: usize = 2048;

// 只缓存每个输入帧最后发出的点，避免细小贴图展开为整谱数百万个精灵。
// 热切换贴图宽度后重建；绘制使用不可变快照，不在锁内提交绘制命令。
#[derive(Default)]
pub(super) struct TrailCache(Mutex<Option<Arc<Trail>>>);

struct Trail {
    interval: f64,
    avoid_cursor: bool,
    anchors: Vec<[f64; 2]>,
}

impl TrailCache {
    pub(super) fn visit(
        &self,
        frames: &[Frame],
        interval: f64,
        now: f64,
        duration: f64,
        avoid_cursor: bool,
        mut draw: impl FnMut([f64; 2], f64),
    ) {
        if frames.len() < 2 || !interval.is_finite() || interval <= 0.0 {
            return;
        }
        let gap = usize::from(avoid_cursor);
        let trail = {
            let mut cached = self.0.lock().unwrap();
            if cached
                .as_ref()
                .is_none_or(|v| v.interval != interval || v.avoid_cursor != avoid_cursor)
            {
                let mut anchor = frames[0].position;
                let anchors = frames
                    .iter()
                    .map(|frame| {
                        let (count, step) = parts(anchor, frame.position, interval, gap);
                        if count > 0 {
                            anchor = advance(anchor, step, count);
                        }
                        anchor
                    })
                    .collect();
                *cached = Some(Arc::new(Trail {
                    interval,
                    avoid_cursor,
                    anchors,
                }));
            }
            Arc::clone(cached.as_ref().unwrap())
        };
        let first = frames.partition_point(|f| f.time <= now - duration).max(1);
        let end = frames
            .partition_point(|f| f.time <= now)
            .saturating_add(1)
            .min(frames.len());
        let mut remaining = MAX_PARTS;
        // 加法混合无需排序。倒序只保留最近的 2048 个点，与 lazer 环形缓冲一致。
        for i in (first..end).rev() {
            let from = frames[i - 1];
            let to = frames[i];
            let span = to.time - from.time;
            if span <= 0.0 || from.time >= now {
                continue;
            }
            let fraction = ((now - from.time) / span).min(1.0);
            let position = lerp(from.position, to.position, fraction);
            let anchor = trail.anchors[i - 1];
            let (count, step) = parts(anchor, position, interval, gap);
            if count == 0 {
                continue;
            }
            let distance = (position[0] - anchor[0]).hypot(position[1] - anchor[1]);
            let prior = (from.position[0] - anchor[0]).hypot(from.position[1] - anchor[1]);
            for n in (count.saturating_sub(remaining)..count).rev() {
                // Legacy 距主光标至少留一个点距，淡出从实际发出时刻开始。
                let progress = (((n as f64 + 1.0 + gap as f64) * interval - prior)
                    / (distance - prior))
                    .clamp(0.0, 1.0);
                let born = from.time + span * fraction * progress;
                if born <= now - duration {
                    return;
                }
                draw(advance(anchor, step, n + 1), born);
                remaining -= 1;
            }
            if remaining == 0 {
                break;
            }
        }
    }
}

fn parts(from: [f64; 2], to: [f64; 2], interval: f64, gap: usize) -> (usize, [f64; 2]) {
    let delta = [to[0] - from[0], to[1] - from[1]];
    let distance = delta[0].hypot(delta[1]);
    if !distance.is_finite() || distance <= (1 + gap) as f64 * interval {
        return (0, [0.0; 2]);
    }
    let count = ((distance / interval).ceil() as usize).saturating_sub(1 + gap);
    (count, delta.map(|v| v * (interval / distance)))
}

fn advance(from: [f64; 2], step: [f64; 2], count: usize) -> [f64; 2] {
    std::array::from_fn(|i| from[i] + step[i] * count as f64)
}

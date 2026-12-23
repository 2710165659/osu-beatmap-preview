//! Standard 共用的滑条球、接近圈、折返箭头和休息段动画。

use crate::domain::shared::slider_path::{path_position_at, SliderPath};
use crate::model::{BreakPeriod, StandardHitObject};
use crate::render::cpu::modes::standard::alpha::slider_path_progress;
use crate::render::cpu::modes::standard::{constants::*, context::*};

pub(crate) struct ApproachCircle {
    pub center: (f64, f64),
    pub diameter: f64,
    pub opacity: f64,
}

pub(crate) fn approach_circle(
    context: &RenderContext,
    id: usize,
    time: i64,
) -> Option<ApproachCircle> {
    let object = &context.hit_objects[id];
    if context.settings.hidden || time >= object.start_time {
        return None;
    }
    let elapsed = (time - (object.start_time - context.settings.preempt_ms)) as f64;
    let progress = (elapsed / context.settings.preempt_ms as f64).clamp(0.0, 1.0);
    let opacity = 0.9 * (elapsed / (context.settings.fade_in_ms * 2.0).max(1.0)).min(1.0);
    if opacity <= 0.0 {
        return None;
    }
    let world = stacked_position(object, &context.settings);
    Some(ApproachCircle {
        center: to_frame_point(world.0, world.1, &context.frame_layout),
        diameter: context.frame_circle_diameter as f64 * (4.0 - 3.0 * progress),
        opacity,
    })
}

pub(crate) fn reverse_arrow_opacity(
    object: &StandardHitObject,
    time: i64,
    repeat: i64,
    snake_start: f64,
    snake_end: f64,
    opacity: f64,
) -> f64 {
    let position = if repeat % 2 == 1 { 1.0 } else { 0.0 };
    if !(snake_start - 0.001 <= position && position <= snake_end + 0.001) {
        return 0.0;
    }
    let duration = (object.end_time - object.start_time) as f64;
    let spans = object.slider_repeats.max(1) as f64;
    let fade = 300.0_f64.min(duration / spans) / duration.max(1.0);
    let factor = if time < object.start_time {
        if repeat == 1 {
            1.0
        } else {
            0.0
        }
    } else {
        let traversal = (time - object.start_time) as f64
            / (object.end_time - object.start_time).max(1) as f64
            * spans;
        if traversal < (repeat - 1) as f64 || traversal >= repeat as f64 {
            0.0
        } else if traversal > repeat as f64 - fade {
            ((repeat as f64 - traversal) / fade).max(0.0)
        } else {
            1.0
        }
    };
    opacity * factor
}

pub(crate) fn break_alpha(period: &BreakPeriod, time: i64) -> f64 {
    if period.end_time - period.start_time < BREAK_MIN_DURATION_MS
        || !(period.start_time..=period.end_time).contains(&time)
    {
        return 0.0;
    }
    if time < period.start_time + BREAK_FADE_DURATION_MS {
        return (time - period.start_time) as f64 / BREAK_FADE_DURATION_MS as f64;
    }
    if time > period.end_time - BREAK_FADE_DURATION_MS {
        return (period.end_time - time) as f64 / BREAK_FADE_DURATION_MS as f64;
    }
    1.0
}

pub(crate) fn break_remaining_ratio(period: &BreakPeriod, time: i64) -> f64 {
    let duration = period.end_time - BREAK_FADE_DURATION_MS - period.start_time;
    if duration <= 0 {
        return 0.0;
    }
    ((period.end_time - BREAK_FADE_DURATION_MS - time) as f64 / duration as f64).clamp(0.0, 1.0)
}

pub fn alpha_to_byte(alpha: f64) -> u8 {
    py_round(alpha * 255.0).clamp(0, 255) as u8
}

/// 按 lazer `DrawableSliderBall.UpdateProgress` 的算法取滑条球当前的朝向。
///
/// `completion` 是滑条整体进度（0..1，从物件开始时间算起），路径进度必须经
/// [`slider_path_progress`] 折算，折返段才会自动反向。
/// 返回箭头应指向的屏幕角度（度，y 轴向下、顺时针为正）；方向向量长度小于
/// 0.01 时无法可靠求角（急折返或极短滑条），返回 `None` 由调用方跳过绘制。
pub fn slider_ball_arrow_angle(path: &SliderPath, span_count: i64, completion: f64) -> Option<f64> {
    if path.points.len() < 2 || !path.total_length.is_finite() || path.total_length <= 0.0 {
        return None;
    }
    let spans = span_count.max(1);
    // 游戏中取 0.1 个世界像素的采样距离；这里按路径长度归一化，坐标系缩放会约掉。
    let check = (0.1 / path.total_length).clamp(1e-6, 0.5);
    let position = |completion: f64| {
        path_position_at(
            path,
            slider_path_progress(spans, completion.clamp(0.0, 1.0)),
        )
    };
    let before = position((1.0 - check).min(completion));
    let after = position((completion + check).min(1.0));
    let (dx, dy) = (after.0 - before.0, after.1 - before.1);
    (dx.hypot(dy) >= 0.01).then(|| dy.atan2(dx).to_degrees())
}

/// 滑条球与跟随圈共用同一次路径采样。
pub(crate) struct SliderBall<'a> {
    path: &'a SliderPath,
    pub repeats: i64,
    pub completion: f64,
    pub center: (f64, f64),
    pub elapsed_ms: f64,
    pub color: [u8; 3],
    pub alpha: u8,
}

impl<'a> SliderBall<'a> {
    pub fn at(
        object: &StandardHitObject,
        path: &'a SliderPath,
        time: i64,
        color: [u8; 3],
        alpha: f64,
    ) -> Option<Self> {
        if !(object.start_time..=object.end_time).contains(&time) || alpha <= 0.0 {
            return None;
        }
        let repeats = object.slider_repeats.max(1) as i64;
        let elapsed_ms = (time - object.start_time) as f64;
        let completion = elapsed_ms / (object.end_time - object.start_time).max(1) as f64;
        let center = path_position_at(path, slider_path_progress(repeats, completion));
        Some(Self {
            path,
            repeats,
            completion,
            center,
            elapsed_ms,
            color,
            alpha: alpha_to_byte(alpha),
        })
    }

    pub fn point(&self) -> [f32; 2] {
        [self.center.0 as f32, self.center.1 as f32]
    }

    pub fn angle_degrees(&self) -> Option<f64> {
        slider_ball_arrow_angle(self.path, self.repeats, self.completion)
    }
}

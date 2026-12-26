//! Legacy 光标的休息段与 Kiai 星屑。按发射时刻取样，跳转和并行渲染使用同一随机序列。

use super::{legacy::STABLE_SCALE, AutoplayCursor};
use crate::render::shared::standard::visibility::ObjectVisibility;
use crate::{
    domain::{
        models::{Beatmap, StandardHitObject},
        shared::legacy_random::stateless_next_int,
    },
    render::{shared::draw::OverlayCanvas, skin::centered, visibility::KiaiTimeline},
    skin::Skin,
};

struct Period {
    start: f64,
    end: f64,
    object: Option<usize>,
}

pub(crate) struct Sources {
    visible: ObjectVisibility,
    periods: Vec<Period>,
    kiai: KiaiTimeline,
}

impl Sources {
    pub(crate) fn new(beatmap: &Beatmap, objects: &[StandardHitObject]) -> Self {
        let kiai = KiaiTimeline::new(&beatmap.timing_points);
        let mut periods: Vec<_> = beatmap
            .break_periods
            .iter()
            .map(|period| Period {
                start: period.start_time as f64,
                end: period.end_time as f64,
                object: None,
            })
            .collect();
        for (id, object) in objects.iter().enumerate() {
            if object.hit_type & (2 | 8) != 0 && kiai.is_active_at(object.start_time) {
                periods.push(Period {
                    start: object.start_time as f64,
                    end: object.end_time as f64,
                    object: Some(id),
                });
            }
        }
        let visible = ObjectVisibility::new(periods.iter().enumerate().map(|(id, period)| {
            (
                period.start as i64,
                (period.end as i64).saturating_add(1000),
                id,
            )
        }));
        Self {
            periods,
            kiai,
            visible,
        }
    }

    pub(super) fn draw(
        &self,
        target: &mut impl OverlayCanvas,
        skin: &Skin,
        path: &AutoplayCursor,
        time: f64,
        scale: f64,
        tracking: impl Fn(usize, f64) -> bool,
    ) {
        let Some(star) = skin
            .common
            .cursor_particles
            .as_ref()
            .filter(|s| !s.transparent)
        else {
            return;
        };
        let colour = skin
            .config
            .colours
            .star_break_additive
            .unwrap_or([255, 182, 193, 255]);
        for id in self.visible.at(time as i64) {
            let period = &self.periods[id];
            let frequency = if period.object.is_some() { 60 } else { 20 };
            let interval = 1000.0 / f64::from(frequency);
            let first = ((time - 1000.0 - period.start) / interval).ceil().max(0.0);
            for offset in 0..=frequency {
                let born = period.start + (first + f64::from(offset)) * interval;
                if born > time || born >= period.end {
                    break;
                }
                if period
                    .object
                    .is_some_and(|id| !self.kiai.is_active_at(born as i64) || !tracking(id, born))
                {
                    continue;
                }
                let Some(position) = path.position_at_f64(born) else {
                    continue;
                };
                let age = time - born;
                let rand = |series| {
                    stateless_next_int(1 << 24, (born * 1000.0) as i64, series) as f64
                        / (1 << 24) as f64
                };
                let progress = age / (300.0 + 700.0 * rand(0));
                if progress >= 1.0 {
                    continue;
                }
                let actions = if period.object.is_none() {
                    path.frames[..path.frames.partition_point(|f| f.time <= born)]
                        .last()
                        .map_or(0, |f| f.actions)
                } else {
                    0
                };
                let (vx, vy) = match actions {
                    1 => (-460.0 * rand(1), 80.0 * rand(2) - 40.0),
                    2 => (460.0 * rand(1), 80.0 * rand(2) - 40.0),
                    3 => (920.0 * rand(1) - 460.0, 320.0 * rand(2) - 160.0),
                    _ => (0.0, 0.0),
                };
                // 取 16ms 内的位移估算鼠标速度，再按 lazer 的 40 倍系数叠加。
                let prev = path.position_at_f64(born - 16.0).unwrap_or(position);
                let t = age / 1000.0;
                let velocity = [vx * scale, (vy + 240.0 * t) * scale];
                let center = std::array::from_fn(|i| {
                    (position[i] + (velocity[i] + (position[i] - prev[i]) * 2.5) * t) as f32
                });
                let factor = scale / STABLE_SCALE * (1.0 + (2.0 * rand(3) - 1.0) * progress);
                let mut spec = centered(center, star.logical_size().map(|v| v * factor as f32));
                spec.rotation =
                    (2.0 - 4.0 * (rand(4) * (1.0 - progress) + rand(5) * progress)) as f32;
                spec.color = colour;
                spec.color[3] = (f64::from(colour[3]) * (1.0 - progress)).round() as u8;
                spec.additive = true;
                target.skin_sprite(star, spec);
            }
        }
    }
}

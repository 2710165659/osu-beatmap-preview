//! 按谱面时间求 Taiko 外框、音符闪光和轨道光晕，支持并行取帧和跳转。

use crate::domain::models::TimingPoint;

#[derive(Clone, Copy)]
struct Tempo {
    start: f64,
    length: f64,
}

impl Tempo {
    // BeatSyncedContainer 对极短的拍长按二倍递增，外框仍使用红线原始拍长。
    fn interval(self) -> f64 {
        let mut interval = self.length;
        while interval < 50.0 {
            interval *= 2.0;
        }
        interval
    }
}

fn tempo_at(tempos: &[Tempo], time: f64) -> Tempo {
    let end = tempos.partition_point(|t| t.start <= time);
    tempos.get(end.saturating_sub(1)).copied().unwrap_or(Tempo {
        start: 0.0,
        length: 1000.0,
    })
}

#[derive(Clone, Copy, Default)]
struct Glow {
    bar: f64,
    target: f64,
}

struct KiaiChange {
    time: f64,
    active: bool,
    from: Glow,
}

impl KiaiChange {
    fn glow_at(&self, time: f64) -> Glow {
        let elapsed = (time - self.time).max(0.0);
        let fade = |from: f64, enter: f64, exit: f64| {
            if self.active {
                (from + elapsed / enter).min(1.0)
            } else {
                (from - elapsed / exit).max(0.0)
            }
        };
        Glow {
            bar: fade(self.from.bar, 200.0, 200.0),
            target: fade(self.from.target, 100.0, 600.0),
        }
    }
}

pub struct BeatTimeline {
    tempos: Vec<Tempo>,
    changes: Vec<KiaiChange>,
}

impl BeatTimeline {
    pub fn new(points: &[TimingPoint]) -> Self {
        let tempos: Vec<_> = points
            .iter()
            .filter(|p| {
                p.uninherited
                    && p.time.is_finite()
                    && p.beat_length.is_finite()
                    && p.beat_length > 0.0
            })
            .map(|p| Tempo {
                start: p.time,
                length: p.beat_length,
            })
            .collect();
        let mut changes: Vec<KiaiChange> = Vec::new();
        // 红线和绿线都能切换 Kiai，lazer 在下一拍采样。同一拍前多次切换以最后一次为准。
        for point in points.iter().filter(|p| p.time.is_finite()) {
            if point.kiai_mode == changes.last().is_some_and(|c| c.active) {
                continue;
            }
            let tempo = tempo_at(&tempos, point.time);
            let interval = tempo.interval();
            let next = tempos.partition_point(|t| t.start <= point.time);
            let beat = ((point.time - tempo.start) / interval - 1e-9).ceil();
            let time = (tempo.start + beat * interval)
                .max(point.time)
                .min(tempos.get(next).map_or(f64::INFINITY, |t| t.start));
            if changes.last().is_some_and(|c| c.time == time) {
                changes.pop();
                continue;
            }
            let from = changes
                .last()
                .map_or_else(Glow::default, |c| c.glow_at(time));
            changes.push(KiaiChange {
                time,
                active: point.kiai_mode,
                from,
            });
        }
        Self { tempos, changes }
    }

    fn change_at(&self, time: f64) -> Option<&KiaiChange> {
        let end = self.changes.partition_point(|c| c.time <= time + 1e-7);
        self.changes[..end].last()
    }

    fn flash(&self, time: f64, legacy: bool) -> f64 {
        if !self.change_at(time).is_some_and(|c| c.active) {
            return 0.0;
        }
        let tempo = tempo_at(&self.tempos, time);
        let interval = tempo.interval();
        // 小数拍长累积的舍入误差可能使整拍落在上一个周期的末端。
        let phase = (time - tempo.start) / interval;
        let elapsed = (phase - (phase + 1e-9).floor()).max(0.0) * interval;
        let (opacity, duration) = if legacy {
            (0.30, (tempo.length - 80.0).max(80.0))
        } else {
            (0.15, tempo.length * 0.75)
        };
        opacity * (1.0 - ((elapsed / duration).min(1.0) * std::f64::consts::FRAC_PI_2).sin())
    }

    pub fn frame(&self, time: i64, combo: usize, last_hit: Option<f64>) -> TaikoFrame<'_> {
        let now = time as f64;
        let change = self.change_at(now);
        let glow = change.map_or_else(Glow::default, |c| c.glow_at(now));
        let pulse = last_hit
            .filter(|&hit| self.change_at(hit).is_some_and(|c| c.active))
            .map_or(0.0, |hit| {
                (1.0 - (now - hit) / 80.0).clamp(0.0, 1.0).powi(2)
            });
        TaikoFrame {
            time,
            combo,
            tempos: &self.tempos,
            bar_alpha: glow.bar,
            target_alpha: glow.target,
            target_scale: 0.8 + 0.15 * pulse,
            legacy_flash: self.flash(now, true),
            // ArgonCirclePiece 在拍点前 80 ms 触发。
            default_flash: self.flash(now + 80.0, false),
        }
    }
}

#[derive(Clone, Copy, Default)]
pub struct TaikoFrame<'a> {
    pub time: i64,
    combo: usize,
    tempos: &'a [Tempo],
    pub(crate) bar_alpha: f64,
    pub(crate) target_alpha: f64,
    pub(crate) target_scale: f64,
    pub(crate) legacy_flash: f64,
    pub(crate) default_flash: f64,
}

impl TaikoFrame<'_> {
    pub(crate) fn still(time: i64) -> Self {
        Self {
            time,
            ..Self::default()
        }
    }

    pub(crate) fn overlay_index(self, start_time: f64) -> usize {
        let multiplier = match self.combo {
            0..50 => return 0,
            50..150 => 1.0,
            _ => 2.0,
        };
        // LegacyCirclePiece 锚定物件起始红线，即使物件尚在下一段 BPM 中也不跟随当前红线。
        let tempo = tempo_at(self.tempos, start_time);
        let step = tempo.length / multiplier;
        usize::from((self.time as f64 - tempo.start).abs() % (2.0 * step) < step)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn point(time: f64, length: f64, kiai_mode: bool) -> TimingPoint {
        TimingPoint {
            time,
            beat_length: length,
            uninherited: length > 0.0,
            kiai_mode,
            meter: 4,
            omit_first_bar_line: false,
            sample_set: 0,
            sample_index: 0,
            sample_volume: 100,
        }
    }

    #[test]
    fn overlay_follows_combo_and_the_objects_timing_point() {
        let beats = BeatTimeline::new(&[point(0.0, 500.0, false), point(1350.0, 200.0, false)]);
        for (time, combo, start, index) in [
            (1000, 49, 1100, 0),
            (1000, 50, 1100, 1),
            (1250, 149, 1300, 1),
            (1250, 150, 1300, 0),
            (1250, 150, 1400, 0),
            (1251, 150, 1400, 1),
            (1251, 0, 1400, 0),
            (500, 50, 1000, 0),
        ] {
            assert_eq!(
                beats.frame(time, combo, None).overlay_index(start as f64),
                index,
                "{time}ms / {combo}x / {start}ms"
            );
        }
    }

    #[test]
    fn kiai_samples_green_lines_on_beats_and_seeks_across_fades() {
        let beats = BeatTimeline::new(&[
            point(0.0, 500.0, false),
            point(120.0, -50.0, true),
            point(1100.0, -100.0, false),
        ]);
        let at = |time| beats.frame(time, 0, None);
        assert_eq!(at(419).default_flash, 0.0);
        assert_eq!(at(420).default_flash, 0.15);
        assert_eq!(at(499).legacy_flash, 0.0);
        assert_eq!(at(500).legacy_flash, 0.3);
        assert_eq!(at(920).legacy_flash, 0.0);
        assert_eq!(at(1000).legacy_flash, 0.3);
        assert_eq!(at(1500).legacy_flash, 0.0);
        assert_eq!(at(1800).bar_alpha, 0.0);
        assert_eq!(at(1800).target_alpha, 0.5);
        assert_eq!(at(600).bar_alpha, 0.5);
        assert_eq!(at(600).target_alpha, 1.0);
        assert!((beats.frame(640, 0, Some(600.0)).target_scale - 0.8375).abs() < 1e-6);
    }

    #[test]
    fn kiai_restarts_on_a_new_red_line_and_honours_the_last_effect() {
        let beats = BeatTimeline::new(&[
            point(0.0, 500.0, false),
            point(50.0, -50.0, true),
            point(200.0, -100.0, false),
            point(630.0, 1000.0 / 3.0, true),
            point(1630.0, -50.0, false),
        ]);
        assert_eq!(beats.frame(500, 0, None).legacy_flash, 0.0);
        assert_eq!(beats.frame(630, 0, None).legacy_flash, 0.3);
        assert_eq!(beats.frame(1630, 0, None).legacy_flash, 0.0);
    }
}

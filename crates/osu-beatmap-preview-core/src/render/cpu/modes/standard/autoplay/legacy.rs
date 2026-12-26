//! Legacy 光标、固定中层与两种拖影。按轨迹重建采样点，支持乱序导出和实时换肤。

use super::AutoplayCursor;
use crate::render::{shared::draw::OverlayCanvas, skin::centered};
use crate::skin::Skin;

// NonPlayfieldSprite 和 LegacyCursorTrail 在 @2x 逻辑尺寸之外还会除以此倍率。
pub(super) const STABLE_SCALE: f64 = 1.6;

impl AutoplayCursor {
    pub(super) fn legacy_expansion_at(&self, time: f64) -> f64 {
        let Some(click) = self.click_at(time) else {
            return 1.0;
        };
        let t = ((time - click.time) / 100.0).clamp(0.0, 1.0);
        let to = if click.pressed { 1.3 } else { 1.0 };
        click.legacy_from + (to - click.legacy_from) * t * (2.0 - t)
    }
}

pub(super) struct Cursor<'a> {
    path: &'a AutoplayCursor,
    skin: &'a Skin,
    scale: f64,
    time: f64,
    rotation: f32,
}

impl<'a> Cursor<'a> {
    pub(super) fn new(path: &'a AutoplayCursor, skin: &'a Skin, time: f64) -> Self {
        let rotation = if skin.common.cursor.is_some() && skin.config.general.cursor_rotate {
            (time.rem_euclid(10000.0) * std::f64::consts::TAU / 10000.0) as f32
        } else {
            0.0
        };
        Self {
            path,
            skin,
            scale: path.scale / STABLE_SCALE,
            time,
            rotation,
        }
    }

    pub(super) fn has_cursor(&self) -> bool {
        self.skin.common.cursor.is_some()
    }

    pub(super) fn has_trail(&self) -> bool {
        self.skin.common.cursor_trail.is_some()
    }

    pub(super) fn expansion(&self, time: f64) -> f64 {
        if !self.skin.config.general.cursor_expand {
            1.0
        } else if self.has_cursor() {
            self.path.legacy_expansion_at(time)
        } else {
            self.path.expansion_at(time)
        }
    }

    pub(super) fn draw(&self, target: &mut impl OverlayCanvas, position: [f32; 2]) {
        let assets = &self.skin.common;
        for (sprite, middle) in [(&assets.cursor, false), (&assets.cursor_middle, true)] {
            let Some(sprite) = sprite else { continue };
            let scale = self.scale
                * if middle {
                    1.0
                } else {
                    self.expansion(self.time)
                };
            let mut spec = centered(position, sprite.logical_size().map(|v| v * scale as f32));
            if !self.skin.config.general.cursor_centre {
                spec.origin = [0.0; 2];
            }
            if !middle {
                spec.rotation = self.rotation;
            }
            target.skin_sprite(sprite, spec);
        }
    }

    pub(super) fn draw_trail(&self, target: &mut impl OverlayCanvas) {
        let Some(sprite) = &self.skin.common.cursor_trail else {
            return;
        };
        if sprite.transparent {
            return;
        }
        let general = &self.skin.config.general;
        let continuous = self.skin.common.cursor_middle.is_some();
        let duration = if continuous { 500.0 } else { 150.0 } * self.path.rate;
        let size = sprite.logical_size().map(|v| f64::from(v) * self.scale);
        let draw = |position: [f64; 2], born: f64| {
            let alpha = (1.0 - (self.time - born) / duration).clamp(0.0, 1.0);
            let expansion = self.expansion(born);
            let mut spec = centered(
                position.map(|v| v as f32),
                size.map(|v| (v * expansion) as f32),
            );
            if !continuous && !general.cursor_centre {
                spec.origin = [0.0; 2];
            }
            if general.cursor_trail_rotate {
                spec.rotation = self.rotation;
            }
            spec.color[3] = (255.0 * alpha).round() as u8;
            spec.additive = continuous;
            target.skin_sprite(sprite, spec);
        };
        if continuous {
            let interval = size[0] / 2.5 / self.path.user_size.max(1.0);
            self.path
                .trail
                .visit(&self.path.frames, interval, self.time, duration, true, draw);
        } else {
            // 对齐实际时间的 60 Hz 时钟，静止时也生成拖影。
            let step = self.path.rate * 1000.0 / 60.0;
            let tick = (self.time * 60.0 / (1000.0 * self.path.rate)).floor();
            let mut draw = draw;
            for offset in (0..9).rev() {
                let born = ((tick - f64::from(offset)) * step).min(self.time);
                if let Some(position) = self.path.position_at_f64(born) {
                    draw(position, born);
                }
            }
        }
    }
}

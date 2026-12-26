//! 按回放连击变化的时间求值，跳转或并行导出不依赖上一帧。
use super::{hud_text, GameplayTimeline, HudVisuals, OverlayCanvas};
use crate::render::skin::digits::{draw_digits, TextAlign};

struct Change {
    time: f64,
    previous: u32,
    value: u32,
}

pub(super) struct ComboAnimation(Vec<Change>);

impl ComboAnimation {
    pub(super) fn new(gameplay: &GameplayTimeline) -> Self {
        let mut previous = gameplay.initial.combo;
        let mut changes = Vec::new();
        for &(time, ref state) in &gameplay.checkpoints {
            if state.combo != previous {
                changes.push(Change {
                    time,
                    previous,
                    value: state.combo,
                });
                previous = state.combo;
            }
        }
        Self(changes)
    }

    fn at(&self, time: f64) -> Option<&Change> {
        let count = self.0.partition_point(|change| change.time <= time);
        self.0[..count].last()
    }
}

pub(super) fn draw(
    target: &mut impl OverlayCanvas,
    combo: u32,
    visuals: &HudVisuals,
    height: i64,
    scale: f64,
    time: f64,
) {
    let mania = visuals.combo_center.is_some();
    let anchor = visuals.combo_center.unwrap_or_else(|| {
        [
            (12.0 * scale).round() as i64,
            height - (8.0 * scale).round() as i64,
        ]
    });
    let format_count = |value: u32| {
        if mania {
            value.to_string()
        } else {
            format!("{value}x")
        }
    };
    if let Some(skin) = target.skin().cloned() {
        let fonts = &skin.config.fonts;
        let align = if mania {
            TextAlign::Center
        } else {
            TextAlign::BottomLeft
        };
        let mut layer = |value, stretch: [f32; 2], color: [u8; 4], additive| {
            let text = format_count(value);
            for (digits, overlap) in [
                (&skin.common.combo_digits, fonts.combo_overlap),
                (&skin.common.score_digits, fonts.score_overlap),
            ] {
                if draw_digits(
                    target,
                    digits,
                    &text,
                    overlap,
                    anchor.map(|v| v as f32),
                    align,
                    stretch.map(|s| s * visuals.combo_skin_scale),
                    color,
                    additive,
                )
                .is_some()
                {
                    return true;
                }
            }
            false
        };
        if let Some(change) = visuals.combo.at(time) {
            let age = (time - change.time) as f32;
            if combo == 0 {
                if mania && age < 200.0 {
                    let mut color = visuals.combo_break_color;
                    color[3] = (color[3] as f32 * 0.8 * (1.0 - age / 200.0)).round() as u8;
                    layer(change.previous, [1.0 + 3.0 * age / 200.0; 2], color, true);
                }
                let rolling = change.previous.saturating_sub((age / 20.0).round() as u32);
                if rolling == 0 {
                    return;
                }
                let alpha = if mania {
                    1.0 - 0.5 * (age / 300.0).min(1.0)
                } else {
                    1.0
                };
                if layer(
                    rolling,
                    [1.0; 2],
                    [255, 255, 255, (255.0 * alpha).round() as u8],
                    false,
                ) {
                    return;
                }
            } else if change.value == change.previous + 1 && age < 300.0 {
                if mania {
                    // 长按不改变字色，只有断连时额外叠加 ColourBreak。
                    let sy = 1.0 + 0.4 * (1.0 - age / 300.0).powi(2);
                    if layer(combo, [1.0, sy], [255; 4], false) {
                        return;
                    }
                } else {
                    let fade = 1.0 - age / 300.0;
                    let pop = layer(
                        combo,
                        [1.0 + 0.56 * fade; 2],
                        [255, 255, 255, (153.0 * fade).round() as u8],
                        true,
                    );
                    let value = if age < 160.0 { change.previous } else { combo };
                    let pulse = (1.0 - ((age - 210.0) / 50.0).abs()).max(0.0);
                    if pop
                        && (value == 0
                            || layer(value, [1.0 + 0.1 * pulse.powi(2); 2], [255; 4], false))
                    {
                        return;
                    }
                }
            }
        }
        if combo == 0 || layer(combo, [1.0; 2], [255; 4], false) {
            return;
        }
    }
    if mania && combo == 0 {
        return;
    }
    let label = hud_text(
        visuals,
        &format_count(combo),
        if mania { 38.0 } else { 36.0 },
        [255; 4],
        scale,
    );
    let [x, y] = anchor;
    if mania {
        target.shared_sprite(&label, x - label.w as i64 / 2, y - label.h as i64 / 2);
    } else {
        target.shared_sprite(&label, x, y - label.h as i64);
    }
}

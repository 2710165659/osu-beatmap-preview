//! Standard 物件的颜色、渐变和滑条横截面，供 CPU 和 WGPU 共用。

use crate::render::cpu::modes::standard::constants::{ARGON_BORDER_RATIO, ARGON_SLIDER_BODY_ALPHA};
use crate::render::Rgba;
use crate::skin::Skin;

/// osu-framework 的 Color4.Darken 只缩放 RGB 分量。
pub fn darken(color: [u8; 3], amount: f64) -> [u8; 3] {
    color.map(|channel| (channel as f64 / (1.0 + amount)).round() as u8)
}

pub(crate) fn rgba([r, g, b]: [u8; 3], alpha: u8) -> Rgba {
    [r, g, b, alpha]
}

pub(crate) struct ArgonCircle {
    pub border: f64,
    pub gradient_width: f64,
    pub outer_radius: f64,
    pub inner_radius: f64,
    pub fill: [u8; 3],
    pub outer: [[u8; 3]; 2],
    pub inner: [[u8; 3]; 2],
}

impl ArgonCircle {
    pub fn new(diameter: f64, color: [u8; 3]) -> Self {
        let border = diameter * ARGON_BORDER_RATIO;
        let gradient_width = 2.5 * border;
        let outer_radius = diameter / 2.0 - 2.0 * border;
        Self {
            border,
            gradient_width,
            outer_radius,
            inner_radius: outer_radius - gradient_width,
            fill: darken(color, 4.0),
            outer: [color, darken(color, 0.1)],
            inner: [darken(color, 0.5), darken(color, 0.6)],
        }
    }
}

pub(crate) fn ball_gradient(color: [u8; 3]) -> [[u8; 3]; 2] {
    [color, darken(color, 0.5)]
}

pub(crate) fn slider_colors(
    skin: Option<&Skin>,
    color: [u8; 3],
    alpha: u8,
    traceable: bool,
) -> (Rgba, Rgba) {
    if traceable {
        return (rgba(color, alpha), [0; 4]);
    }
    let (border, track, opacity) = if let Some(skin) = skin {
        let colours = &skin.config.colours;
        (
            colours.slider_border.unwrap_or([255; 4]),
            colours.slider_track_override.unwrap_or(rgba(color, 255)),
            0.7,
        )
    } else {
        (
            rgba(color, alpha),
            rgba(darken(color, 4.0), 255),
            ARGON_SLIDER_BODY_ALPHA,
        )
    };
    // 先量化基础图层，再乘物件淡入淡出系数，与 CPU 完整路径缓存一致。
    let body_alpha = ((opacity * 255.0).round() * alpha as f64 / 255.0).round() as u8;
    (
        [border[0], border[1], border[2], alpha],
        [track[0], track[1], track[2], body_alpha],
    )
}

/// 从路径中心向外依次为轨道、边框和可选阴影。两个分界均相对于含阴影的半径。
pub struct SliderProfile {
    pub radius: f32,
    pub inner: f32,
    pub outer: f32,
    pub border: Rgba,
    pub edge: Rgba,
    pub center: Rgba,
    pub shadow_alpha: u8,
}

impl SliderProfile {
    pub fn new(width: f32, inner_width: f32, border: Rgba, body: Rgba, legacy: bool) -> Self {
        let outer = if legacy { 59.0 / 64.0 } else { 1.0 };
        let mut profile = Self {
            radius: width * 0.5 / outer,
            inner: (inner_width / width).clamp(0.0, 1.0) * outer,
            outer,
            border,
            edge: body,
            center: body,
            shadow_alpha: 0,
        };
        if legacy {
            // LegacySliderBody 在 sRGB 中插值。即使底色为黑，中心也有白色高光。
            let [r, g, b, alpha] = body;
            let light = [r, g, b].map(|c| (c as f32 * 1.125 + 255.0 * 0.25).round() as u8);
            profile.edge = rgba(darken([r, g, b], 0.1), alpha);
            profile.center = rgba(light, alpha);
            profile.shadow_alpha = (border[3] as f32 * 0.25).round() as u8;
        }
        profile
    }

    pub(crate) fn sample(&self, distance: f32) -> Rgba {
        if distance > self.outer {
            let fade = (1.0 - distance) / (1.0 - self.outer);
            return [0, 0, 0, (self.shadow_alpha as f32 * fade).round() as u8];
        }
        if distance >= self.inner {
            return self.border;
        }
        let t = distance / self.inner;
        std::array::from_fn(|i| {
            let start = self.center[i] as f32;
            (start + (self.edge[i] as f32 - start) * t).round() as u8
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slider_colors_use_accent_when_skin_has_no_override() {
        let accent = [150, 230, 255];
        let skin = Skin::default();
        assert_eq!(
            slider_colors(None, accent, 255, false),
            ([150, 230, 255, 255], [30, 46, 51, 250])
        );
        assert_eq!(
            slider_colors(Some(&skin), accent, 255, false),
            ([255; 4], [150, 230, 255, 179])
        );
        for source in [None, Some(&skin)] {
            assert_eq!(
                slider_colors(source, accent, 128, true),
                ([150, 230, 255, 128], [0; 4])
            );
        }
    }
}

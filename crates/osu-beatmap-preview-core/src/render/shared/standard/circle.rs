//! Standard 打击圈和滑条头的命中时间轴与皮肤分层。

use super::appearance::rgba;
use crate::render::cpu::modes::standard::{
    alpha,
    context::{RenderContext, RenderSettings},
    slider::alpha_to_byte,
};
use crate::render::shared::draw::OverlayCanvas;
use crate::render::skin::centered;
use crate::skin::{Skin, SkinSprite};

pub(crate) const CIRCLE_BASE_DIAMETER: f32 = 128.0;
pub(crate) fn circle_scale(context: &RenderContext) -> f32 {
    context.frame_circle_diameter as f32 / CIRCLE_BASE_DIAMETER
}

pub(crate) fn scaled_size(sprite: &SkinSprite, scale: f32) -> [f32; 2] {
    sprite.logical_size().map(|v| v * scale)
}

fn circle_base(skin: Option<&Skin>, slider: bool) -> Option<&SkinSprite> {
    let std = &skin?.standard;
    if slider {
        std.slider_start_circle.as_ref().or(std.hit_circle.as_ref())
    } else {
        std.hit_circle.as_ref()
    }
}

#[derive(Clone, Copy)]
pub(crate) struct HeadState {
    pub opacity: f64,
    // 只有成功命中才启动皮肤动画，回放保留判定的小数毫秒。
    pub hit_age: Option<f64>,
}

impl HeadState {
    pub fn preview(start: i64, time: i64, settings: &RenderSettings) -> Self {
        let opacity = if settings.hidden && !settings.hidden_only_approach && !settings.traceable {
            alpha::hidden_object_alpha(start, start, time, settings)
        } else {
            alpha::normal_object_alpha(start, time.max(start), time, settings)
        };
        Self {
            opacity,
            hit_age: (time >= start).then_some(time as f64 - start as f64),
        }
    }
}

/// 静态底图与内置数字各自复用后端的位图缓存或几何命令。
pub(crate) enum DefaultLayer {
    Base,
    Number { scale: f32 },
}

pub(crate) fn draw<C: OverlayCanvas>(
    canvas: &mut C,
    context: &RenderContext,
    skin: Option<&Skin>,
    id: usize,
    center: (f64, f64),
    state: HeadState,
    mut fallback: impl FnMut(&mut C, DefaultLayer, f64),
) {
    if state.opacity <= 0.0 {
        return;
    }
    let slider = context.hit_objects[id].hit_type & 2 != 0;
    let combo = context.combo_info[id];
    let color = combo.color_for_skin(skin);
    let scale = circle_scale(context);
    let point = [center.0 as f32, center.1 as f32];
    let base = circle_base(skin, slider);
    let opacity = if let Some(age) = state.hit_age {
        let duration = context.settings.post_hit_fade_ms;
        if duration <= 0 {
            return;
        }
        state.opacity * (1.0 - age / duration as f64).max(0.0)
    } else {
        state.opacity
    };
    let alpha = alpha_to_byte(opacity);
    if alpha == 0 {
        return;
    }
    if let Some(base) = base {
        let mut spec = centered(point, scaled_size(base, scale));
        spec.color = rgba(color, alpha);
        canvas.skin_sprite(base, spec);
    } else {
        fallback(canvas, DefaultLayer::Base, opacity);
    }
    let overlay = skin.and_then(|skin| {
        let std = &skin.standard;
        if slider {
            std.slider_start_circle_overlay
                .as_ref()
                .or(std.hit_circle_overlay.as_ref())
        } else {
            std.hit_circle_overlay.as_ref()
        }
    });
    let above = skin.is_none_or(|s| s.config.general.hit_circle_overlay_above_number);
    let draw_overlay = |canvas: &mut C| {
        if let Some(overlay) = overlay {
            let mut spec = centered(point, scaled_size(overlay, scale));
            spec.color[3] = alpha;
            canvas.skin_sprite(overlay, spec);
        }
    };
    if !above {
        draw_overlay(canvas);
    }
    if !skin.is_some_and(|skin| draw_digits_skin(canvas, scale, skin, combo.number, center, alpha))
    {
        fallback(canvas, DefaultLayer::Number { scale: 1.0 }, opacity);
    }
    if above {
        draw_overlay(canvas);
    }
}

fn draw_digits_skin(
    scene: &mut impl OverlayCanvas,
    scale: f32,
    skin: &Skin,
    number: u32,
    center: (f64, f64),
    alpha: u8,
) -> bool {
    let mut digits = [0u8; 10];
    let mut count = 0usize;
    let mut value = number;
    loop {
        digits[count] = (value % 10) as u8;
        count += 1;
        value /= 10;
        if value == 0 {
            break;
        }
    }

    let scale = scale * 0.8;
    let mut glyphs: [Option<(&SkinSprite, [f32; 2])>; 10] = [None; 10];
    let mut total_width = 0.0f32;
    for index in 0..count {
        let digit = digits[count - 1 - index] as usize;
        let Some(sprite) = skin.standard.hit_circle_digits[digit].as_ref() else {
            return false;
        };
        let size = scaled_size(sprite, scale);
        total_width += size[0];
        glyphs[index] = Some((sprite, size));
    }

    let overlap = skin.config.fonts.hit_circle_overlap as f32 * scale;
    total_width -= overlap * (count.saturating_sub(1)) as f32;
    let mut x = center.0 as f32 - total_width * 0.5;
    let y = center.1 as f32;
    for (sprite, size) in glyphs[..count].iter().flatten().copied() {
        let mut spec = centered([x + size[0] * 0.5, y], size);
        spec.color = [255, 255, 255, alpha];
        scene.skin_sprite(sprite, spec);
        x += size[0] - overlap;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::processing::timeline::TimeAxis;
    use crate::render::cpu::modes::standard::context::{
        build_render_context, build_visible_indexes_by_snapshot, standard_objects,
    };
    use crate::render::geometry::OutputFormat;
    use std::sync::Arc;

    fn context(format: OutputFormat) -> RenderContext {
        let beatmap = crate::parse_beatmap_bytes(b"osu file format v14\n[General]\nMode:0\n[Difficulty]\nCircleSize:5\nSliderMultiplier:1.4\n[TimingPoints]\n0,500,4,1,0,100,1,0\n[HitObjects]\n256,192,1000,1,0\n100,100,2000,2,0,L|120:100,1,20\n").unwrap();
        build_render_context(
            &beatmap,
            standard_objects(&beatmap).unwrap(),
            None,
            TimeAxis::new(0),
            format,
        )
    }

    #[test]
    fn short_slider_head_outlives_the_slider_body() {
        let mut config = crate::config::CoreConfig::default();
        config.render.standard.mp4.style.POST_HIT_FADE_MS = 640;
        crate::config::with_config(Arc::new(config), || {
            let ctx = context(OutputFormat::Mp4);
            let groups =
                build_visible_indexes_by_snapshot(&ctx.hit_objects, &[2500, 2641], &ctx.settings);
            assert!(groups[0].contains(&1));
            assert!(!groups[1].contains(&1));
        });
    }
}

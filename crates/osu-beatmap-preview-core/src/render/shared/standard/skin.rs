//! Standard 的接近圈、引导点和滑条贴图绘制。
use super::animation::{alpha_to_byte, SliderBall};
pub(crate) use super::spinner::draw_spinner_skin;

use crate::render::cpu::modes::standard::context::RenderContext;
use crate::render::shared::draw::OverlayCanvas;
use crate::render::shared::standard::circle::{circle_scale, scaled_size, CIRCLE_BASE_DIAMETER};
use crate::render::skin::centered;
use crate::skin::{Skin, SkinAnimationMode};

const DEFAULT_FPS: f64 = 60.0;

fn animation_fps(skin: &Skin) -> f64 {
    skin.config
        .general
        .animation_framerate
        .unwrap_or(DEFAULT_FPS)
}

pub(crate) fn draw_approach_skin(
    scene: &mut impl OverlayCanvas,
    skin: &Skin,
    center: (f64, f64),
    diameter: f64,
    color: [u8; 3],
    opacity: f64,
) -> bool {
    let Some(sprite) = skin.standard.approach_circle.as_ref() else {
        return false;
    };
    let scale = diameter as f32 / CIRCLE_BASE_DIAMETER;
    let mut spec = centered(
        [center.0 as f32, center.1 as f32],
        scaled_size(sprite, scale),
    );
    spec.color = [color[0], color[1], color[2], alpha_to_byte(opacity)];
    scene.skin_sprite(sprite, spec);
    true
}

pub(crate) fn draw_slider_end_skin(
    scene: &mut impl OverlayCanvas,
    context: &RenderContext,
    skin: &Skin,
    tail: [f32; 2],
    color: [u8; 3],
    alpha: u8,
) {
    let scale = circle_scale(context);
    if let Some(end_circle) = skin.standard.slider_end_circle.as_ref() {
        let mut base = centered(tail, scaled_size(end_circle, scale));
        base.color = [color[0], color[1], color[2], alpha];
        scene.skin_sprite(end_circle, base);
    }
    if let Some(overlay) = skin.standard.slider_end_circle_overlay.as_ref() {
        let mut spec = centered(tail, scaled_size(overlay, scale));
        spec.color = [255, 255, 255, alpha];
        scene.skin_sprite(overlay, spec);
    }
}

pub(crate) fn draw_tick_skin(
    scene: &mut impl OverlayCanvas,
    context: &RenderContext,
    skin: &Skin,
    center: (f64, f64),
    alpha: u8,
) -> bool {
    let Some(sprite) = skin.standard.slider_score_point.as_ref() else {
        return false;
    };
    let mut spec = centered(
        [center.0 as f32, center.1 as f32],
        scaled_size(sprite, circle_scale(context)),
    );
    spec.color = [255, 255, 255, alpha];
    scene.skin_sprite(sprite, spec);
    true
}

pub(crate) fn draw_reverse_arrow_skin(
    scene: &mut impl OverlayCanvas,
    context: &RenderContext,
    skin: &Skin,
    center: (f64, f64),
    angle: f64,
    alpha: u8,
) -> bool {
    let Some(sprite) = skin.standard.reverse_arrow.as_ref() else {
        return false;
    };
    let mut spec = centered(
        [center.0 as f32, center.1 as f32],
        scaled_size(sprite, circle_scale(context)),
    );
    spec.rotation = angle as f32;
    spec.color = [255, 255, 255, alpha];
    scene.skin_sprite(sprite, spec);
    true
}

pub(crate) fn draw_slider_follow_skin(
    scene: &mut impl OverlayCanvas,
    context: &RenderContext,
    skin: &Skin,
    point: [f32; 2],
    elapsed_ms: f64,
    alpha: u8,
) -> bool {
    let Some(anim) = skin.standard.slider_follow_circle.as_ref() else {
        return false;
    };
    if let Some(frame) = anim.frame_at(elapsed_ms, animation_fps(skin), SkinAnimationMode::Loop) {
        let mut spec = centered(point, scaled_size(frame, circle_scale(context)));
        spec.color = [255, 255, 255, alpha];
        scene.skin_sprite(frame, spec);
    }
    true
}

pub(crate) fn draw_slider_ball_skin(
    scene: &mut impl OverlayCanvas,
    context: &RenderContext,
    skin: &Skin,
    ball: &SliderBall<'_>,
) -> bool {
    let point = ball.point();
    let elapsed_ms = ball.elapsed_ms;
    let alpha = ball.alpha;
    let color = ball.color;
    let Some(anim) = skin.standard.slider_ball.as_ref() else {
        return false;
    };
    let scale = circle_scale(context);
    if let Some(nd) = skin.standard.slider_ball_nd.as_ref() {
        let mut spec = centered(point, scaled_size(nd, scale));
        spec.color = [255, 255, 255, alpha];
        scene.skin_sprite(nd, spec);
    }

    let frame = match skin
        .config
        .general
        .slider_ball_frames
        .filter(|&n| n > 0 && (n as usize) < anim.frames().len())
    {
        Some(limit) => {
            let fps = animation_fps(skin);
            let index = if fps.is_finite() && fps > 0.0 {
                ((elapsed_ms.max(0.0) / 1000.0) * fps).floor() as usize % limit as usize
            } else {
                0
            };
            anim.frames().get(index)
        }
        None => anim.frame_at(elapsed_ms, animation_fps(skin), SkinAnimationMode::Loop),
    };
    if let Some(frame) = frame {
        let repeats = ball.repeats;
        let completion = ball.completion;
        let span_index =
            ((completion.clamp(0.0, 1.0) * repeats as f64).floor() as i64).min(repeats - 1);
        let flip_y = skin.config.general.slider_ball_flip && span_index % 2 == 1;
        let mut size = scaled_size(frame, scale);
        if flip_y {
            size[1] = -size[1];
        }
        let tint = if skin.config.general.allow_slider_ball_tint {
            [color[0], color[1], color[2], alpha]
        } else if let Some(ball) = skin.config.colours.slider_ball {
            [ball[0], ball[1], ball[2], alpha]
        } else {
            [255, 255, 255, alpha]
        };
        let mut spec = centered(point, size);
        spec.rotation = ball.angle_degrees().unwrap_or_default().to_radians() as f32;
        spec.color = tint;
        scene.skin_sprite(frame, spec);
    }

    if let Some(spec_sprite) = skin.standard.slider_ball_spec.as_ref() {
        let mut spec = centered(point, scaled_size(spec_sprite, scale));
        spec.color = [255, 255, 255, alpha];
        spec.additive = true;
        scene.skin_sprite(spec_sprite, spec);
    }
    true
}

pub(crate) fn draw_follow_point_skin(
    scene: &mut impl OverlayCanvas,
    context: &RenderContext,
    skin: &Skin,
    center: (f64, f64),
    point: &crate::render::cpu::modes::standard::follow_points::FollowPoint,
    time: i64,
    state: (f64, f64),
) -> bool {
    let (opacity, progress) = state;
    let alpha = alpha_to_byte(opacity);
    let elapsed_ms = (time as f64 - point.fade_in_time).max(0.0);
    let Some(anim) = skin.standard.follow_point.as_ref() else {
        return false;
    };
    if let Some(frame) = anim.frame_at(elapsed_ms, animation_fps(skin), SkinAnimationMode::Loop) {
        let scale = context.frame_layout.scale as f32 * (1.5 - 0.5 * progress as f32);
        let mut spec = centered(
            [center.0 as f32, center.1 as f32],
            scaled_size(frame, scale),
        );
        spec.rotation = point.rotation.to_radians() as f32;
        spec.color = [255, 255, 255, alpha];
        scene.skin_sprite(frame, spec);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::shared::slider_path::build_path;
    use crate::processing::timeline::TimeAxis;
    use crate::render::cpu::modes::standard::context::{build_render_context, standard_objects};
    use crate::render::geometry::OutputFormat;
    use crate::render::scene::{DrawCommand, FrameSceneBuilder};
    use crate::render::Img;
    use crate::skin::{SkinAnimation, SkinSprite};
    use std::sync::Arc;

    #[test]
    fn vertical_ball_faces_the_current_span_in_radians() {
        let beatmap = crate::parse_beatmap_bytes(
            b"osu file format v14\n\
           [General]\nMode:0\n\
           [Difficulty]\nCircleSize:4\nSliderMultiplier:1\n\
           [TimingPoints]\n0,500,4,1,0,100,1,0\n\
           [HitObjects]\n100,100,1000,2,0,L|100:200,2,100\n",
        )
        .unwrap();
        let context = build_render_context(
            &beatmap,
            standard_objects(&beatmap).unwrap(),
            None,
            TimeAxis::new(0),
            OutputFormat::Mp4,
        );
        let mut skin = Skin::default();
        skin.standard.slider_ball = Some(SkinAnimation::single(SkinSprite::new(
            Arc::new(Img::new(64, 32, [255; 4])),
            false,
        )));
        let path = build_path(&[(100., 100.), (100., 200.)]);
        for (time, sign) in [(1250, 1.), (1750, -1.)] {
            let ball = SliderBall::at(&context.hit_objects[0], &path, time, [255; 3], 1.).unwrap();
            let mut scene = FrameSceneBuilder::new(256, 256, time);
            assert!(draw_slider_ball_skin(&mut scene, &context, &skin, &ball));
            let scene = scene.finish();
            let [DrawCommand::TransformedSprite { rotation, .. }] = scene.commands.as_ref() else {
                panic!("应只绘制滑条球贴图");
            };
            assert!((*rotation - sign * std::f32::consts::FRAC_PI_2).abs() < 1e-6);
        }
    }
}

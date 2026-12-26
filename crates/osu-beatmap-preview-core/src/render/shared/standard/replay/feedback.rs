//! 按物件位置分层绘制 Legacy 与 Argon PRO 判定。
//! 粒子随机量由事件 ID 固定，seek、并行导出和 FPS 改变不会重新抽样。
use super::overlay::OverlayCanvas;
use super::*;
use crate::gameplay::events::{EventKind, HitResult};
use crate::render::shared::replay::feedback::{self, FeedbackVisuals};

/// 官方 DrawableOsuJudgement 使用物件中心和 CS 缩放，主滑条判定固定在尾端。
fn judgement_position(
    object: &crate::replay::preparation::standard::PreparedObject,
    sample_time: f64,
    nested: bool,
) -> [f32; 2] {
    if object.source.hit_type & 8 != 0 {
        [256.0, 192.0]
    } else if nested || sample_time <= object.source.start_time as f64 {
        object.position_at(sample_time)
    } else {
        object.position_at(object.end)
    }
}

pub(super) fn draw_underlay(
    image: &mut impl OverlayCanvas,
    context: &RenderContext,
    prepared: &PreparedStandard,
    gameplay: &GameplayTimeline,
    time: f64,
) {
    let Some(skin) = context.custom_skin.as_deref() else {
        return;
    };
    let std = &skin.standard;
    if std.particle_50.is_none() && std.particle_100.is_none() && std.particle_300.is_none() {
        return;
    }
    let scale = context.frame_layout.scale * f64::from(prepared.radius) / 64.0;
    for event in gameplay.events_between(time - legacy::LIFETIME, time) {
        if event.kind != EventKind::Judgement {
            continue;
        }
        let Some(judgement) = legacy::Judgement::new(skin, event, time) else {
            continue;
        };
        if judgement.particle.is_none() {
            continue;
        }
        let Some(object) = prepared.objects.get(event.object_id) else {
            continue;
        };
        let [x, y] = judgement_position(object, event.sample_time, event.node_id.is_some());
        let (x, y) = to_frame_point(x.into(), y.into(), &context.frame_layout);
        judgement.draw_underlay(image, [x, y], scale);
    }
}

pub(super) fn draw(
    image: &mut impl OverlayCanvas,
    context: &RenderContext,
    prepared: &PreparedStandard,
    gameplay: &GameplayTimeline,
    visuals: &FeedbackVisuals,
    time: f64,
) {
    // 判定属于 playfield 坐标系，尺寸随当前格式的布局倍率变化。
    let scale = context.frame_layout.scale * f64::from(prepared.radius) / 64.0;
    let skin = image.skin().cloned();
    for event in gameplay.events_between(time - legacy::LIFETIME, time) {
        if event.kind != EventKind::Judgement || event.object_id >= prepared.objects.len() {
            continue;
        }
        let age = time - event.time;
        // Argon 的滑条嵌套漏判是直径 12 的实心圆，不能套用主物件的 MISS 文字。
        if matches!(
            event.result,
            HitResult::LargeTickMiss | HitResult::SmallTickMiss | HitResult::IgnoreMiss
        ) {
            let object = &prepared.objects[event.object_id];
            // CL 滑条头没有 node_id，但同样使用漏点圆；转盘奖励漏判不生成视觉反馈。
            if object.path.is_some()
                && (event.node_id.is_some() || event.result == HitResult::LargeTickMiss)
            {
                let position = judgement_position(object, event.sample_time, true);
                let (x, y) = to_frame_point(
                    f64::from(position[0]),
                    f64::from(position[1]),
                    &context.frame_layout,
                );
                if let Some(judgement) = skin
                    .as_deref()
                    .and_then(|s| legacy::Judgement::new(s, event, time))
                {
                    judgement.draw_overlay(image, [x, y], scale);
                    continue;
                }
                if age >= 600.0 {
                    continue;
                }
                let expansion = 1.0 + 0.4 * (1.0 - (age / 150.0).clamp(0.0, 1.0)).powi(2);
                image.additive_transformed(
                    &visuals.tick_misses[usize::from(event.result != HitResult::IgnoreMiss)],
                    [x, y],
                    expansion,
                    0.0,
                    1.0 - age / 600.0,
                );
            }
            continue;
        }
        let object = &prepared.objects[event.object_id];
        let position = judgement_position(object, event.sample_time, event.node_id.is_some());
        let (x, y) = to_frame_point(
            position[0] as f64,
            position[1] as f64,
            &context.frame_layout,
        );
        if let Some(judgement) = skin
            .as_deref()
            .and_then(|s| legacy::Judgement::new(s, event, time))
        {
            judgement.draw_overlay(image, [x, y], scale);
        } else {
            feedback::draw_judgement(image, visuals, event.result, event.id, [x, y], scale, age);
        }
    }
}

pub(super) fn draw_lighting(
    target: &mut impl ReplayDrawTarget,
    context: &RenderContext,
    prepared: &PreparedStandard,
    gameplay: &GameplayTimeline,
    time: f64,
) {
    if !context.settings.hit_lighting {
        return;
    }
    for event in gameplay.events_between(time - super::super::circle::LIGHTING_MS as f64, time) {
        if event.kind != EventKind::Judgement
            || event.node_id.is_some()
            || !matches!(
                event.result,
                HitResult::Meh | HitResult::Ok | HitResult::Great
            )
        {
            continue;
        }
        let Some(object) = prepared.objects.get(event.object_id) else {
            continue;
        };
        let [x, y] = judgement_position(object, event.sample_time, false);
        let center = to_frame_point(f64::from(x), f64::from(y), &context.frame_layout);
        target.lighting(event.object_id, center, time - event.time);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::processing::timeline::TimeAxis;
    use crate::render::{
        geometry::OutputFormat,
        scene::{DrawCommand, FrameSceneBuilder},
    };
    use std::sync::Arc;

    #[test]
    fn slider_head_nodes_and_parent_use_their_object_positions() {
        let (_, prepared) = fixture(5);
        let object = &prepared.objects[0];
        let start = object.source.start_time as f64;
        assert_eq!(judgement_position(object, start, false), object.position);
        assert_eq!(
            judgement_position(object, start + object.span / 2.0, true),
            object.position_at(start + object.span / 2.0)
        );
        assert_eq!(
            judgement_position(object, object.end, false),
            object.position_at(object.end)
        );
        assert_ne!(object.position, object.position_at(object.end));
    }

    #[test]
    fn gpu_feedback_reuses_textures_for_scale_rotation_fade_and_seek() {
        let (context, _) = fixture(5);
        let visuals = FeedbackVisuals::new(
            context.frame_layout.scale * context.settings.object_scale,
            None,
        );
        let sprite = &visuals.labels[3];
        for (scale, rotation, alpha) in [(1.6, 0.0, 1.0), (1.0, 20.0, 0.5), (1.6, 0.0, 1.0)] {
            let mut scene = FrameSceneBuilder::new(100, 100, 0);
            scene.additive_transformed(sprite, [40.0, 50.0], scale, rotation, alpha);
            let scene = scene.finish();
            assert_eq!(scene.resources.len(), 1);
            assert!(Arc::ptr_eq(
                scene.resources.values().next().unwrap(),
                sprite
            ));
            let DrawCommand::TransformedSprite {
                position,
                origin,
                size,
                rotation: actual,
                additive,
                ..
            } = scene.commands[0]
            else {
                panic!("判定动画必须使用 GPU 变换");
            };
            assert_eq!(position, [40.0, 50.0]);
            assert_eq!(origin, [0.5; 2]);
            assert_eq!(
                size,
                [
                    (sprite.w as f64 * scale) as f32,
                    (sprite.h as f64 * scale) as f32
                ]
            );
            assert_eq!(actual, rotation.to_radians() as f32);
            assert!(additive);
        }
    }

    #[test]
    fn pro_hides_great_on_both_targets_and_keeps_other_judgements_at_the_note() {
        for scale in [0.75, 1.0, 1.5] {
            let visuals = FeedbackVisuals::new(scale, None);
            for (result, label_index) in [
                (HitResult::Great, 0),
                (HitResult::Ok, 1),
                (HitResult::Meh, 2),
                (HitResult::Miss, 3),
            ] {
                for age in [100.0, 400.0, 100.0] {
                    let position = [150.0, 150.0];
                    let mut scene = FrameSceneBuilder::new(300, 300, age as i64);
                    let mut image = Img::new(300, 300, [0; 4]);
                    feedback::draw_judgement(
                        &mut scene, &visuals, result, 10, position, scale, age,
                    );
                    feedback::draw_judgement(
                        &mut image, &visuals, result, 10, position, scale, age,
                    );
                    let scene = scene.finish();
                    if result == HitResult::Great {
                        assert!(scene.commands.is_empty());
                        assert!(image.data.iter().all(|byte| *byte == 0));
                        continue;
                    }
                    assert!(image.data.chunks_exact(4).any(|pixel| pixel[3] > 0));
                    let actual = scene
                        .commands
                        .iter()
                        .find_map(|command| match command {
                            DrawCommand::TransformedSprite {
                                resource, position, ..
                            } if Arc::ptr_eq(
                                &scene.resources[resource],
                                &visuals.labels[label_index],
                            ) =>
                            {
                                Some(*position)
                            }
                            _ => None,
                        })
                        .expect("非 Great 判定仍须显示文字");
                    assert_eq!(actual[0], position[0] as f32);
                    if result == HitResult::Miss {
                        assert!(actual[1] > position[1] as f32, "Miss 从物件位置向下坠落");
                    } else {
                        assert_eq!(actual[1], position[1] as f32);
                    }
                }
            }
        }
    }

    #[test]
    fn feedback_size_tracks_cs_and_current_output_scale() {
        let (context, _) = fixture(5);
        let normal = FeedbackVisuals::new(
            context.frame_layout.scale * context.settings.object_scale,
            None,
        );
        let (small_context, _) = fixture(8);
        let small = FeedbackVisuals::new(
            small_context.frame_layout.scale * small_context.settings.object_scale,
            None,
        );
        assert!(small.labels[1].h < normal.labels[1].h);
        let mut context = context;
        context.frame_layout.scale *= 2.0;
        let double = FeedbackVisuals::new(
            context.frame_layout.scale * context.settings.object_scale,
            None,
        );
        assert!(double.rings[1][0].w > normal.rings[1][0].w);
    }

    fn fixture(cs: u8) -> (RenderContext, PreparedStandard) {
        let raw = format!("osu file format v14\n[General]\nMode:0\n[Difficulty]\nCircleSize:{cs}\nSliderMultiplier:1.4\n[TimingPoints]\n0,500,4,1,0,100,1,0\n[HitObjects]\n100,100,1000,2,0,L|300:100,1,200\n");
        let beatmap = crate::parse_beatmap_bytes(raw.as_bytes()).unwrap();
        let prepared = crate::replay::preparation::standard::prepare(&beatmap).unwrap();
        let context =
            build_replay_context(&beatmap, &prepared, TimeAxis::new(1000), OutputFormat::Mp4);
        (context, prepared)
    }
}

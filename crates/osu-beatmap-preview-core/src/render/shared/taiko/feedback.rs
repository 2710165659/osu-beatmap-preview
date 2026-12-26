//! Taiko 的 Legacy 爆光位于音符后方，Argon PRO 判定文字作为前景回退。
use crate::gameplay::events::HitResult;
use crate::render::shared::replay::{feedback::FeedbackVisuals, overlay::OverlayCanvas};
use crate::render::skin::centered;
use crate::skin::{Skin, SkinAnimationMode};

pub(super) fn draw_judgement(
    target: &mut impl OverlayCanvas,
    visuals: &FeedbackVisuals,
    result: HitResult,
    event_id: usize,
    position: [f64; 2],
    lane_height: i64,
    age: f64,
) -> bool {
    let scale = lane_height as f64 / crate::render::cpu::modes::taiko::constants::TAIKO_BASE_HEIGHT;
    // TaikoArgonSkinTransformer 对 PRO 的 Great 返回空组件，文字和环形粒子一并隐藏。
    // 命中物件的飞行动画由独立绘制流程处理，不受判定组件可见性影响。
    let (label, small, large, travel) = match result {
        HitResult::Ok => (1, 4, 0, 34.8),
        HitResult::Meh => (2, 3, 0, 17.4),
        HitResult::Miss => (3, 0, 0, 0.0),
        _ => return false,
    };
    let duration = 800.0;
    if !(0.0..duration).contains(&age) {
        return false;
    }

    let parent_alpha = 1.0 - out_quint(age / duration);
    if small + large > 0 {
        let alpha = parent_alpha * (1.0 - out_quint(age / 1000.0));
        let mut seed = event_id as u64;
        for index in 0..small + large {
            let angle = random(&mut seed) * std::f64::consts::TAU;
            let distance = travel * (0.5 + random(&mut seed) * 0.5) * scale;
            let offset = distance * (0.6 + 0.4 * out_quint(age / 600.0));
            target.additive_transformed(
                &visuals.rings[label][usize::from(index >= small)],
                [
                    position[0] + angle.cos() * offset,
                    position[1] + angle.sin() * offset,
                ],
                1.0,
                0.0,
                alpha,
            );
        }
    }

    let (text_position, expansion, rotation) = if result == HitResult::Miss {
        let progress = (age / 100.0).clamp(0.0, 1.0);
        (
            [
                position[0],
                position[1] + 100.0 * scale * (age / duration).powi(5),
            ],
            1.6 - 0.6 * progress.powi(2),
            40.0 * (age / duration).powi(5),
        )
    } else {
        let rise = 0.6 + 0.4 * out_quint(age / duration);
        (
            [position[0], position[1] - rise * lane_height as f64],
            1.0 + 0.4 * out_quint(age / duration),
            0.0,
        )
    };
    target.additive_transformed(
        &visuals.labels[label],
        text_position,
        expansion,
        rotation,
        parent_alpha,
    );
    true
}

pub(super) fn explosion(skin: &Skin, result: HitResult) -> Option<&crate::skin::SkinAnimation> {
    match result {
        HitResult::Great => skin.taiko.hit_300.as_ref(),
        HitResult::Ok => skin.taiko.hit_100.as_ref(),
        HitResult::Miss => skin.taiko.hit_0.as_ref(),
        _ => None,
    }
}

pub(super) fn draw_explosion(
    target: &mut impl OverlayCanvas,
    skin: &Skin,
    result: HitResult,
    second_age: Option<f64>,
    position: [f32; 2],
    scale: f32,
    age: f64,
) {
    let Some(normal) = explosion(skin, result) else {
        return;
    };
    let strong = match result {
        HitResult::Great => skin.taiko.hit_300k.as_ref(),
        HitResult::Ok => skin.taiko.hit_100k.as_ref(),
        _ => None,
    };
    let alpha = (age / 120.0).min((300.0 - age) / 180.0);
    if alpha <= 0.0 {
        return;
    }
    let zoom = if normal.frames().len() > 1 {
        1.0
    } else if age < 96.0 {
        0.6 + 0.5 * age / 96.0
    } else if age < 144.0 {
        1.1 - 0.2 * (age - 96.0) / 48.0
    } else {
        0.9 + 0.1 * ((age - 144.0) / 24.0).min(1.0)
    };
    let mut draw = |anim: &crate::skin::SkinAnimation, opacity: f64| {
        if opacity <= 0.0 {
            return;
        }
        if let Some(sprite) = anim.frame_at_fps(age, 60.0, SkinAnimationMode::HoldLast) {
            let mut spec = centered(
                position,
                sprite.logical_size().map(|v| v * scale * zoom as f32),
            );
            spec.color[3] = (alpha * opacity * 255.0).round() as u8;
            target.skin_sprite(sprite, spec);
        }
    };
    // 两张贴图从第一击同时计时，只有实际命中的第二击触发交叉淡化。
    if let (Some(strong), Some(elapsed)) = (strong, second_age) {
        let mix = out_quint(elapsed / 50.0);
        draw(normal, 1.0 - mix);
        draw(strong, mix);
    } else {
        draw(normal, 1.0);
    }
}

fn out_quint(t: f64) -> f64 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(5)
}

fn random(seed: &mut u64) -> f64 {
    *seed = seed.wrapping_add(0x9e3779b97f4a7c15);
    let mut value = *seed;
    value = (value ^ (value >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94d049bb133111eb);
    ((value ^ (value >> 31)) >> 11) as f64 / (1_u64 << 53) as f64
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::{
        scene::{DrawCommand, FrameSceneBuilder},
        shared::replay::feedback::FeedbackVisuals,
    };
    use std::sync::Arc;

    #[test]
    fn taiko_pro_results_use_game_particle_counts_and_text_motion() {
        let visuals = FeedbackVisuals::new_taiko(1.0, None);
        let position = [120.0, 200.0];
        let lane_height = 200;
        for (result, expected_count) in [
            (HitResult::Ok, 5),
            (HitResult::Meh, 4),
            (HitResult::Miss, 1),
        ] {
            let mut scene = FrameSceneBuilder::new(300, 300, 0);
            assert!(draw_judgement(
                &mut scene,
                &visuals,
                result,
                10,
                position,
                lane_height,
                0.0,
            ));
            let scene = scene.finish();
            assert_eq!(scene.commands.len(), expected_count);
            let label = &visuals.labels[match result {
                HitResult::Ok => 1,
                HitResult::Meh => 2,
                HitResult::Miss => 3,
                _ => unreachable!(),
            }];
            let command = scene
                .commands
                .iter()
                .find(|command| matches!(command, DrawCommand::TransformedSprite { resource, .. } if Arc::ptr_eq(&scene.resources[resource], label)))
                .unwrap();
            let DrawCommand::TransformedSprite {
                position: actual, ..
            } = command
            else {
                unreachable!();
            };
            let expected_y = if result != HitResult::Miss {
                position[1] - lane_height as f64 * 0.6
            } else {
                position[1]
            };
            assert_eq!(*actual, [position[0] as f32, expected_y as f32]);
        }

        let mut scene = FrameSceneBuilder::new(300, 300, 50);
        draw_judgement(
            &mut scene,
            &visuals,
            HitResult::Miss,
            11,
            position,
            lane_height,
            50.0,
        );
        let scene = scene.finish();
        assert!(scene.commands.iter().any(|command| matches!(
            command,
            DrawCommand::TransformedSprite { resource, position: actual, rotation, .. }
                if Arc::ptr_eq(&scene.resources[resource], &visuals.labels[3])
                    && actual[1] > position[1] as f32
                    && *rotation > 0.0
        )));
    }

    #[test]
    fn taiko_pro_great_has_no_text_or_judgement_particles_on_either_target() {
        use crate::render::canvas::Img;

        for scale in [0.75, 1.0, 1.5] {
            let visuals = FeedbackVisuals::new_taiko(scale, None);
            for age in [0.0, 100.0, 400.0, 799.0] {
                let mut scene = FrameSceneBuilder::new(300, 300, age as i64);
                let mut image = Img::new(300, 300, [0; 4]);
                assert!(!draw_judgement(
                    &mut scene,
                    &visuals,
                    HitResult::Great,
                    10,
                    [120.0, 200.0],
                    (200.0 * scale) as i64,
                    age,
                ));
                assert!(!draw_judgement(
                    &mut image,
                    &visuals,
                    HitResult::Great,
                    10,
                    [120.0, 200.0],
                    (200.0 * scale) as i64,
                    age,
                ));
                assert!(scene.finish().commands.is_empty());
                assert!(image.data.iter().all(|byte| *byte == 0));
            }
        }
    }

    #[test]
    fn legacy_strong_sprite_crossfades_only_after_the_second_hit() {
        use crate::{
            render::Img,
            skin::{SkinAnimation, SkinSprite},
        };
        let sprite = || SkinSprite::new(Arc::new(Img::new(32, 32, [255; 4])), false);
        let mut skin = Skin::default();
        let normal = sprite();
        let strong = sprite();
        skin.taiko.hit_300 = Some(SkinAnimation::single(normal.clone()));
        skin.taiko.hit_300k = Some(SkinAnimation::single(strong.clone()));
        for (age, second, expected) in [
            (120.0, None, vec![false]),
            (40.0, Some(10.0), vec![false, true]),
            (120.0, Some(90.0), vec![true]),
            (300.0, None, vec![]),
        ] {
            let mut builder = FrameSceneBuilder::new(200, 200, age as i64);
            draw_explosion(
                &mut builder,
                &skin,
                HitResult::Great,
                second,
                [100.0; 2],
                1.0,
                age,
            );
            let scene = builder.finish();
            let actual: Vec<_> = scene
                .commands
                .iter()
                .filter_map(|cmd| match cmd {
                    DrawCommand::TransformedSprite { resource, .. } => {
                        Some(Arc::ptr_eq(&scene.resources[resource], &strong.image))
                    }
                    _ => None,
                })
                .collect();
            assert_eq!(actual, expected);
        }
    }
}

//! Legacy 判定按绝对时间采样。粒子版的主体位于物件后方，短暂的叠影位于前方。
use crate::{
    gameplay::events::{GameplayEvent, HitResult},
    render::{
        shared::{draw::OverlayCanvas, replay::feedback::random},
        skin::centered,
    },
    skin::{Skin, SkinAnimationMode, SkinSprite},
};

pub(super) const LIFETIME: f64 = 1100.0;

pub(super) struct Judgement<'a> {
    sprite: &'a SkinSprite,
    pub particle: Option<&'a SkinSprite>,
    result: HitResult,
    animated: bool,
    move_miss: bool,
    seed: u64,
    age: f64,
}

impl<'a> Judgement<'a> {
    pub fn new(skin: &'a Skin, event: &GameplayEvent, time: f64) -> Option<Self> {
        let std = &skin.standard;
        let common = &skin.common;
        let (animation, particle) = match event.result {
            HitResult::Great => (&common.hit_300, std.particle_300.as_ref()),
            HitResult::Ok => (&common.hit_100, std.particle_100.as_ref()),
            HitResult::Meh => (&common.hit_50, std.particle_50.as_ref()),
            HitResult::Miss => (&common.hit_0, None),
            HitResult::LargeTickMiss | HitResult::SmallTickMiss => (&std.tick_miss, None),
            HitResult::IgnoreMiss => (&std.end_miss, None),
            _ => return None,
        };
        let animation = animation.as_ref()?;
        let age = time - event.time;
        Some(Self {
            sprite: animation.frame_at_fps(age, 60.0, SkinAnimationMode::HoldLast)?,
            particle,
            result: event.result,
            animated: animation.frames().len() > 1,
            move_miss: skin.config.version.0 > 1.0,
            seed: event.id as u64,
            age,
        })
    }

    fn opacity(&self) -> f64 {
        let tick = !self.animated && !self.result.is_hit() && self.result != HitResult::Miss;
        let delay = if tick { 250.0 } else { 500.0 };
        (self.age / 120.0)
            .min(1.0 - (self.age - delay) / 600.0)
            .clamp(0.0, 1.0)
    }

    pub fn draw_underlay(&self, target: &mut impl OverlayCanvas, position: [f64; 2], scale: f64) {
        let Some(particle) = self.particle else {
            return;
        };
        let alpha = self.opacity();
        if alpha <= 0.0 {
            return;
        }
        if !particle.transparent {
            let mut seed = self.seed;
            let elapsed = self.age + 100.0;
            let size = particle.logical_size().map(|s| s * scale as f32);
            for _ in 0..150 {
                let distance = 70.0 * random(&mut seed) * scale;
                let progress = elapsed / (1600.0 * (1.0 + 2.0 * random(&mut seed)) / 3.0);
                let angle = std::f64::consts::TAU * random(&mut seed);
                if progress >= 1.0 {
                    continue;
                }
                let (sin, cos) = angle.sin_cos();
                let offset = distance * progress;
                let mut spec = centered(
                    [
                        (position[0] + sin * offset) as f32,
                        (position[1] + cos * offset) as f32,
                    ],
                    size,
                );
                spec.additive = true;
                spec.color[3] =
                    (255.0 * alpha * (1.0 - elapsed / 1600.0) * (1.0 - progress)).round() as u8;
                target.skin_sprite(particle, spec);
            }
        }
        let zoom = if self.animated {
            1.0
        } else {
            0.9 + 0.15 * self.age / LIFETIME
        };
        let mut spec = centered(
            position.map(|p| p as f32),
            self.sprite
                .logical_size()
                .map(|s| s * (scale * zoom) as f32),
        );
        spec.color[3] = (alpha * 255.0).round() as u8;
        target.skin_sprite(self.sprite, spec);
    }

    pub fn draw_overlay(
        &self,
        target: &mut impl OverlayCanvas,
        mut position: [f64; 2],
        scale: f64,
    ) {
        let age = self.age;
        let additive = self.particle.is_some();
        let mut alpha = self.opacity();
        if additive {
            alpha *= if age < 40.0 {
                0.5 * (1.0 - ((40.0 - age) / 56.0).powi(2))
            } else {
                0.5 * (1.0 - (age - 40.0) / 300.0)
            };
        }
        if alpha <= 0.0 || self.sprite.transparent {
            return;
        }
        let mut rotation = 0.0;
        let zoom = if self.animated && !additive {
            // 多帧素材自身包含缩放、旋转和位移，不再叠加单帧变换。
            1.0
        } else if !self.result.is_hit() {
            let miss = self.result == HitResult::Miss;
            if miss {
                let mut seed = self.seed;
                let tilt = (random(&mut seed) * 2.0 - 1.0) * 8.6_f64.to_radians();
                rotation =
                    tilt * ((age / 120.0).min(1.0) + ((age - 120.0).max(0.0) / 980.0).powi(2));
                if self.move_miss {
                    position[1] += (-5.0 + 80.0 * (age / LIFETIME).powi(2)) * scale;
                }
            }
            1.0 + (if miss { 0.6 } else { 0.2 }) * (1.0 - (age / 100.0).min(1.0).powi(2))
        } else if age < 96.0 {
            0.6 + 0.5 * age / 96.0
        } else if age < 120.0 {
            1.1
        } else if age < 144.0 {
            1.1 - 0.2 * (age - 120.0) / 24.0
        } else {
            0.95 + (if additive { 0.10 } else { 0.05 }) * ((age - 144.0) / 24.0).min(1.0)
        };
        let mut spec = centered(
            position.map(|p| p as f32),
            self.sprite
                .logical_size()
                .map(|s| s * (scale * zoom) as f32),
        );
        spec.rotation = rotation as f32;
        spec.additive = additive;
        spec.color[3] = (255.0 * alpha).round() as u8;
        target.skin_sprite(self.sprite, spec);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        gameplay::events::EventKind,
        render::{
            scene::{DrawCommand, FrameSceneBuilder},
            Img,
        },
        skin::SkinAnimation,
    };
    use std::sync::Arc;

    #[test]
    fn animated_miss_has_fixed_frame_rate_no_extra_transform_and_a_transparent_end() {
        let mut skin = Skin::default();
        let sprite = |color| SkinSprite::new(Arc::new(Img::new(60, 24, color)), true);
        let visible = sprite([255; 4]);
        skin.common.hit_0 = Some(SkinAnimation::new(
            vec![sprite([0; 4]), visible.clone(), sprite([0; 4])],
            Some(11.0),
        ));
        let event = GameplayEvent {
            id: 1,
            time: 1000.0,
            object_id: 0,
            node_id: None,
            result: HitResult::Miss,
            maximum: HitResult::Great,
            kind: EventKind::Judgement,
            error: None,
            position: None,
            sample_time: 1000.0,
        };
        for age in [20, 300, 20] {
            let mut scene = FrameSceneBuilder::new(128, 128, age);
            let judgement = Judgement::new(&skin, &event, 1000.0 + age as f64).unwrap();
            judgement.draw_overlay(&mut scene, [60.0; 2], 1.25);
            let scene = scene.finish();
            if age == 300 {
                assert!(scene.commands.is_empty());
                continue;
            }
            assert!(
                matches!(scene.commands.as_ref(),[DrawCommand::TransformedSprite{resource,position,size,rotation,color,..}]
                if Arc::ptr_eq(&scene.resources[resource],&visible.image) && *position==[60.0;2] && *size==[37.5,15.0] && *rotation==0.0 && color[3]==43)
            );
        }
    }
}

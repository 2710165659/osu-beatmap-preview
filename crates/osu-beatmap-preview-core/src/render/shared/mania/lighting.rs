//! Legacy 的列背景灯、单点爆闪与长条持续光效。时间来自谱面或回放，支持任意跳转。
use super::{
    activity::{LaneActivity, FADE_IN_MS, FADE_OUT_MS},
    layout::ManiaResolvedSkin,
};
use crate::{
    render::{shared::draw::OverlayCanvas, skin::centered},
    skin::{Skin, SkinAnimation, SkinSprite},
};

// LegacyHitExplosion 和 LegacyBodyPiece 对帧时长有独立规定，不使用全局 AnimationFramerate。
fn frame(anim: &SkinAnimation, age: f64, looping: bool) -> &SkinSprite {
    let frames = anim.frames();
    let count = frames.len() as f64;
    let period = 170.0_f64.max(count * (1000.0 / 60.0));
    // 先按完整周期取余，避免长按时在循环边界因单帧时长取整而多停一帧。
    let elapsed = if looping { age.rem_euclid(period) } else { age };
    let index = (elapsed * count / period) as usize;
    &frames[index.min(frames.len() - 1)]
}

fn opacity(age: f64, duration: f64) -> u8 {
    let peak = (age.min(duration) / FADE_IN_MS).clamp(0.0, 1.0);
    let fade = ((age - duration) / FADE_OUT_MS).clamp(0.0, 1.0);
    (255.0 * peak * (1.0 - fade)).round() as u8
}

pub(super) fn draw_hits(
    scene: &mut impl OverlayCanvas,
    skin: &Skin,
    resolved: &ManiaResolvedSkin,
    activity: &LaneActivity,
    time: f64,
) -> bool {
    if skin.mania.lighting_n.is_none() && skin.mania.lighting_l.is_none() {
        return false;
    }
    let l = &resolved.layout;
    for lane in 0..activity.lane_count() {
        let x = (l.playfield_left + l.left_panel_width + l.column_left_offsets[lane]) as f32
            + l.column_widths[lane] as f32 * 0.5;
        let center = [x, resolved.hit_y() as f32];
        let [normal, hold] = resolved.lighting_scales[lane];
        let mut draw = |sprite: &SkinSprite, scale, alpha| {
            if alpha == 0 {
                return;
            }
            let mut spec = centered(center, sprite.logical_size().map(|v| v * scale));
            spec.color[3] = alpha;
            spec.additive = true;
            scene.skin_sprite(sprite, spec);
        };
        // 每列先绘制判定爆闪的代理层，再绘制按住长条时动态加入的光效。
        if let Some(anim) = &skin.mania.lighting_n {
            for age in activity.hit_ages(lane, time) {
                draw(frame(anim, age, false), normal, opacity(age, FADE_IN_MS));
            }
        }
        if let Some(anim) = &skin.mania.lighting_l {
            for (age, duration) in activity.hold_lights(lane, time) {
                draw(frame(anim, age, true), hold, opacity(age, duration));
            }
        }
    }
    true
}

pub(crate) fn draw_column_lights(
    scene: &mut impl OverlayCanvas,
    skin: &Skin,
    resolved: &ManiaResolvedSkin,
    activity: &LaneActivity,
    time: f64,
    pressed: u32,
) {
    let Some(anim) = &skin.mania.stage_light else {
        return;
    };
    let l = &resolved.layout;
    let frames = anim.frames();
    let index = (time * resolved.light_fps / 1000.0)
        .floor()
        .rem_euclid(frames.len() as f64) as usize;
    let sprite = &frames[index];
    let height = sprite.logical_size()[1] * l.playfield_height as f32 / 768.0;
    let offset = resolved.light_position.unwrap_or(413.0) * resolved.unit_scale;
    let (y, direction) = if resolved.upside_down {
        ((l.playfield_top + l.playfield_height) as f32 - offset, -1.0)
    } else {
        (l.playfield_top as f32 + offset, 1.0)
    };
    for (lane, &width) in l.column_widths.iter().enumerate() {
        let intensity = activity.stage_intensity(lane, time, pressed & (1 << lane) != 0);
        if intensity == 0.0 {
            continue;
        }
        let x = (l.playfield_left + l.left_panel_width + l.column_left_offsets[lane]) as f32
            + width as f32 / 2.0;
        let mut spec = centered([x, y], [width as f32, height * direction * intensity]);
        spec.origin[1] = 1.0;
        spec.color = resolved.light_colors[lane];
        let alpha = if spec.color[3] == 0 {
            255
        } else {
            spec.color[3]
        };
        spec.color[3] = (f32::from(alpha) * intensity).round() as u8;
        scene.skin_sprite(sprite, spec);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        model::ManiaHitObject,
        render::{
            canvas::Img,
            geometry::OutputFormat,
            scene::{DrawCommand, FrameSceneBuilder},
            shared::mania::{config::load_mania_skin_config, stage::StageFrame},
        },
        skin::{ManiaColumnAssets, SkinVersion},
    };
    use std::sync::Arc;

    fn sprite(height: u32) -> SkinSprite {
        SkinSprite::new(Arc::new(Img::new(480, height, [255; 4])), true)
    }

    fn resolve(skin: &Skin, height: u32) -> ManiaResolvedSkin {
        let format = OutputFormat::Mp4;
        ManiaResolvedSkin::resolve(
            skin,
            1,
            &load_mania_skin_config(1, format),
            format,
            Some((1280, height)),
            false,
        )
    }

    #[test]
    fn explosion_size_depends_on_version_column_and_texture_density() {
        let mut skin = Skin::default();
        let cfg = skin.config.mania_keys.entry(1).or_default();
        cfg.column_width = vec![45.0];
        cfg.lighting_n_width = vec![55.0];
        cfg.lighting_l_width = vec![0.0];
        let width = sprite(2).logical_size()[0];
        for (version, height, expected) in [
            (2.4, 768, [240., 240.]),
            (2.5, 768, [440., 360.]),
            (2.5, 480, [275., 225.]),
        ] {
            skin.config.version = SkinVersion(version);
            let scales = resolve(&skin, height).lighting_scales[0];
            assert_eq!(scales.map(|s| (s * width).round()), expected);
        }
    }

    #[test]
    fn normal_and_hold_lights_have_independent_frames_and_retrigger_on_release() {
        let mut skin = Skin::default();
        let animation = SkinAnimation::new(vec![sprite(20), sprite(40), sprite(60)], Some(1.0));
        skin.mania.lighting_n = Some(animation.clone());
        skin.mania.lighting_l = Some(animation);
        let resolved = resolve(&skin, 768);
        let activity = LaneActivity::preview(
            &[ManiaHitObject {
                start_time: 1000,
                end_time: 1400,
                is_long_note: true,
                ..Default::default()
            }],
            1,
        );
        let lights = |time| {
            let mut canvas = FrameSceneBuilder::new(1280, 768, time);
            assert!(draw_hits(
                &mut canvas,
                &skin,
                &resolved,
                &activity,
                time as f64
            ));
            canvas
                .finish()
                .commands
                .iter()
                .filter_map(|cmd| match cmd {
                    DrawCommand::TransformedSprite {
                        size,
                        color,
                        additive: true,
                        ..
                    } => Some((size[1] as i32, color[3])),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        assert!(lights(1000).is_empty());
        assert_eq!(lights(1080), [(20, 255), (20, 255)]);
        assert_eq!(lights(1170), [(30, 64), (10, 255)]);
        assert_eq!(lights(1200), [(10, 255)]);
        assert_eq!(lights(1460), [(20, 191), (30, 128)]);
        assert!(lights(1600).is_empty());
        assert_eq!(lights(1040), [(10, 128), (10, 128)]);
    }

    #[test]
    fn fast_repeats_keep_both_flashes_but_only_one_column_light() {
        let activity = LaneActivity::preview(
            &[1000, 1100].map(|start_time| ManiaHitObject {
                start_time,
                ..Default::default()
            }),
            1,
        );
        assert_eq!(activity.hit_ages(0, 1140.).collect::<Vec<_>>(), [140., 40.]);
        assert_eq!(activity.stage_intensity(0, 1140., true), 1.);
        assert_eq!(activity.stage_intensity(0, 1245., false), 0.5);
        assert_eq!(activity.stage_intensity(0, 1370., false), 0.);
        assert_eq!(activity.hit_ages(0, 1020.).collect::<Vec<_>>(), [20.]);
    }

    #[test]
    fn legacy_hold_uses_six_frames_per_cycle_even_after_seeking() {
        let animation = SkinAnimation::new((1..=6).map(|i| sprite(i * 2)).collect(), None);
        let height = |age| frame(&animation, age, true).logical_size()[1] as u32;
        for (age, expected) in [(169., 6), (170., 1), (3400., 1), (29., 2), (85., 4)] {
            assert_eq!(height(age), expected);
        }
    }

    #[test]
    fn column_light_is_behind_keys_and_notes_but_explosion_is_above_stage() {
        let mut skin = Skin::default();
        skin.mania.stage_light = Some(SkinAnimation::single(sprite(20)));
        skin.mania.columns.push(ManiaColumnAssets {
            key: Some(sprite(40)),
            ..Default::default()
        });
        skin.mania.stage_bottom = Some(sprite(50));
        skin.mania.lighting_n = Some(SkinAnimation::single(sprite(100)));
        let activity = LaneActivity::preview(&[ManiaHitObject::default()], 1);
        for (under, middle) in [(true, [20, 30]), (false, [30, 20])] {
            let mut resolved = resolve(&skin, 768);
            resolved.keys_under_notes = under;
            let stage = StageFrame {
                skin: &skin,
                resolved: &resolved,
                palette: &[],
                time_ms: 20.,
                hidden: None,
                activity: Some(&activity),
                show_hit_flash: true,
            };
            let mut scene = FrameSceneBuilder::new(1280, 768, 40);
            stage.draw_underlay(&mut scene, None, &[], 0., 1.);
            stage.draw(&mut scene, None, |canvas| {
                canvas.skin_sprite(&sprite(60), centered([100., 100.], [30., 30.]));
            });
            let order: Vec<_> = scene
                .finish()
                .commands
                .iter()
                .filter_map(|cmd| match cmd {
                    DrawCommand::TransformedSprite { size, additive, .. } => {
                        Some((size[1] as i32, *additive))
                    }
                    _ => None,
                })
                .collect();
            assert_eq!(
                order,
                [
                    (10, false),
                    (middle[0], false),
                    (middle[1], false),
                    (40, false),
                    (50, true)
                ]
            );
        }
    }
}

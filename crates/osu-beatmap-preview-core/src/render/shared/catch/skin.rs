//! Catch 水果、水滴与香蕉的贴图选择、尺寸和叠层顺序。
use crate::render::cpu::modes::catch::{
    constants::OBJECT_RADIUS,
    objects::{ObjType, RenderObject},
};
use crate::render::scene::SpriteSpec;
use crate::skin::{Skin, SkinSprite};
/// 按物件类型与来源序号选择皮肤底图和叠层，底图缺失时保留程序绘制。
fn catch_object_sprites<'a>(
    skin: &'a Skin,
    object: &RenderObject,
) -> Option<(&'a SkinSprite, Option<&'a SkinSprite>)> {
    let assets = &skin.catch;
    match object.object_type {
        ObjType::Fruit => {
            let (base, overlay) = match object.source_id % 4 {
                0 => (&assets.fruit_pear, &assets.fruit_pear_overlay),
                1 => (&assets.fruit_grapes, &assets.fruit_grapes_overlay),
                2 => (&assets.fruit_apple, &assets.fruit_apple_overlay),
                _ => (&assets.fruit_orange, &assets.fruit_orange_overlay),
            };
            base.as_ref().map(|sprite| (sprite, overlay.as_ref()))
        }
        ObjType::Droplet => assets
            .fruit_drop
            .as_ref()
            .map(|sprite| (sprite, assets.fruit_drop_overlay.as_ref())),
        ObjType::TinyDroplet => assets.fruit_drop.as_ref().map(|sprite| (sprite, None)),
        ObjType::Banana => assets
            .fruit_bananas
            .as_ref()
            .map(|sprite| (sprite, assets.fruit_bananas_overlay.as_ref())),
    }
}

fn hyper_dash_fruit_color(skin: &Skin) -> [u8; 3] {
    skin.config
        .catch
        .hyper_dash_fruit
        .or(skin.config.catch.hyper_dash)
        .map(|color| [color[0], color[1], color[2]])
        .unwrap_or(crate::config::current().skin.HYPER_DASH)
}

/// 使用皮肤贴图绘制 Catch 物件，返回 true 时跳过默认绘制。
pub(crate) fn draw_catch_object_skin(
    skin: &Skin,
    object: &RenderObject,
    position: [f64; 2],
    diameter: f64,
    alpha: u8,
    mut emit: impl FnMut(&SkinSprite, SpriteSpec),
) -> bool {
    if alpha == 0 {
        return true;
    }
    let Some((base, overlay)) = catch_object_sprites(skin, object) else {
        return false;
    };
    let center = position.map(|value| value as f32);
    let sprite_scale = (diameter / (OBJECT_RADIUS * 2.0)) as f32;
    let base_logical = base.logical_size();
    let base_size = [
        base_logical[0] * sprite_scale,
        base_logical[1] * sprite_scale,
    ];

    if object.hyper_dash
        && matches!(
            object.object_type,
            ObjType::Fruit | ObjType::Droplet | ObjType::TinyDroplet
        )
    {
        let hyper = hyper_dash_fruit_color(skin);
        let mut glow =
            crate::render::skin::centered(center, [base_size[0] * 1.15, base_size[1] * 1.15]);
        glow.color = [hyper[0], hyper[1], hyper[2], alpha];
        glow.additive = true;
        emit(base, glow);
    }

    let mut base_spec = crate::render::skin::centered(center, base_size);
    base_spec.color = [object.color[0], object.color[1], object.color[2], alpha];
    emit(base, base_spec);

    if let Some(overlay) = overlay {
        let overlay_logical = overlay.logical_size();
        let overlay_size = [
            overlay_logical[0] * sprite_scale,
            overlay_logical[1] * sprite_scale,
        ];
        let mut overlay_spec = crate::render::skin::centered(center, overlay_size);
        overlay_spec.color = [255, 255, 255, alpha];
        emit(overlay, overlay_spec);
    }
    true
}

/// Classic 接取光从盘面向上展开，缺少内嵌光束时复用小型渐变纹理。
#[cfg(feature = "replay")]
pub(super) fn draw_lighting(
    target: &mut impl crate::render::shared::draw::OverlayCanvas,
    assets: &crate::skin::CatchSkinAssets,
    object: &RenderObject,
    center: [f32; 2],
    unit: f32,
    age: f32,
    combo: u32,
) {
    static GLOW: std::sync::LazyLock<SkinSprite> = std::sync::LazyLock::new(|| {
        let mut image = crate::render::Img::new(64, 32, [255; 4]);
        for (i, pixel) in image.data.chunks_exact_mut(4).enumerate() {
            let x = (i % 64) as f32 / 63.0;
            let y = ((i / 64) as f32 - 15.5) / 16.0;
            pixel[3] = (160.0 * (1.0 - x).powi(2) * (1.0 - y.abs()).powi(2)) as u8;
        }
        SkinSprite::new(std::sync::Arc::new(image), false)
    });
    let mut beam = |asset: Option<&SkinSprite>, stretch: [f32; 2], alpha: f32| {
        let sprite = asset.unwrap_or(&GLOW);
        let [w, h] = sprite.logical_size();
        let mut spec =
            crate::render::skin::centered(center, [w * stretch[0] * unit, h * stretch[1] * unit]);
        spec.origin = [0.0, 0.5];
        spec.rotation = -std::f32::consts::FRAC_PI_2;
        spec.additive = true;
        let [r, g, b] = object.color;
        spec.color = [r, g, b, (alpha * 255.0).round() as u8];
        target.skin_sprite(sprite, spec);
    };
    if age < 300.0 && !matches!(object.object_type, ObjType::Droplet | ObjType::TinyDroplet) {
        let progress = 1.0 - (1.0 - (age / 160.0).min(1.0)).powi(2);
        let length = (combo as f32 / 200.0).clamp(0.35, 1.125);
        let end = if assets.explosion_2.is_some() {
            16.0
        } else {
            2.0
        };
        beam(
            assets.explosion_2.as_ref(),
            [1.0 + (end * length - 1.0) * progress, 0.9 + 0.2 * progress],
            1.0 - age / 300.0,
        );
    }
    let progress = 1.0 - (1.0 - (age / 500.0).min(1.0)).powi(2);
    beam(
        assets.explosion_1.as_ref(),
        [0.9, 1.0 + 0.3 * progress],
        1.0 - age / 700.0,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::{cpu::modes::catch::objects::build_fruit_object, skin::draw_cpu, Img};
    use std::sync::Arc;

    #[test]
    fn fruit_uses_tinted_base_and_independent_overlay_at_half_scale() {
        let mut skin = Skin::default();
        let fruit = build_fruit_object(100., 1000, [128, 60, 180], None);
        let sprite = |image| SkinSprite::new(Arc::new(image), true);
        let mut image = Img::new(48, 48, [0; 4]);
        let mut overlay = Img::new(64, 64, [0; 4]);
        overlay.set_rect_size(0, 0, 64, 16, [255; 4]);
        skin.catch.fruit_pear_overlay = Some(sprite(overlay));
        let draw = |skin: &Skin, image: &mut Img| {
            draw_catch_object_skin(
                skin,
                &fruit,
                [24.; 2],
                OBJECT_RADIUS,
                255,
                |sprite, spec| draw_cpu(image, sprite, spec, None),
            )
        };
        assert!(!draw(&skin, &mut image));
        skin.catch.fruit_pear = Some(sprite(Img::new(64, 64, [255; 4])));
        assert!(draw(&skin, &mut image));
        assert_eq!(image.get(24, 24), [128, 60, 180, 255]);
        assert_eq!(image.get(24, 17), [255; 4]);
        assert_eq!(image.get(24, 15), [0; 4]);
    }
}

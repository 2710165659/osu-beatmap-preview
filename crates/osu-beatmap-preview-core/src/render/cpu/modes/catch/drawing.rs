//! PNG、GIF 与 MP4 共用的经典 osu!catch 物件绘制。
//!
//! 这里保持 nonebot-plugin-osubot 既有预览样式：水果与水滴使用带白色
//! 内边框的实心圆，hyperdash 使用彩色外环，香蕉使用空心圆环。

use crate::render::canvas::Img;
use crate::render::scene::{FrameSceneBuilder, SpriteSpec};
use crate::skin::{Skin, SkinSprite};

use super::constants::OBJECT_RADIUS;
use super::objects::{ObjType, RenderObject};

const WHITE: [u8; 4] = [255, 255, 255, 255];

fn rgba(color: [u8; 3]) -> [u8; 4] {
    [color[0], color[1], color[2], 255]
}

fn draw_classic_fruit(
    image: &mut Img,
    cx: f64,
    cy: f64,
    diameter: f64,
    color: [u8; 3],
    hyper_dash: bool,
) {
    let radius = diameter / 2.0;
    if hyper_dash {
        let color = crate::config::current().skin.HYPER_DASH;
        image.stroke_circle_aa(cx, cy, radius * 1.6, radius * 0.6, rgba(color));
    }
    image.fill_circle_aa(cx, cy, radius, rgba(color));
    image.stroke_circle_aa(cx, cy, radius, radius * 0.2, WHITE);
}

fn draw_classic_banana(image: &mut Img, cx: f64, cy: f64, diameter: f64, color: [u8; 3]) {
    let radius = diameter / 2.0;
    image.stroke_circle_aa(cx, cy, radius, radius * 0.2, rgba(color));
}

pub fn draw_catch_object(image: &mut Img, object: &RenderObject, cx: f64, cy: f64, diameter: f64) {
    match object.object_type {
        ObjType::Fruit | ObjType::Droplet | ObjType::TinyDroplet => {
            draw_classic_fruit(image, cx, cy, diameter, object.color, object.hyper_dash)
        }
        ObjType::Banana => draw_classic_banana(image, cx, cy, diameter, object.color),
    }
}

/// 整个物件只应用一次透明度，避免白色边框与本体重叠时叠加 alpha。
pub(crate) fn draw_catch_object_with_alpha(
    image: &mut Img,
    object: &RenderObject,
    cx: f64,
    cy: f64,
    diameter: f64,
    alpha: u8,
) {
    draw_catch_object_clipped(image, object, [cx, cy], diameter, alpha, None);
}

/// 盘上物件的下半部分由接盘主体遮挡；散出和下落物件不受此裁剪。
pub(crate) fn draw_catch_object_clipped(
    image: &mut Img,
    object: &RenderObject,
    [cx, cy]: [f64; 2],
    diameter: f64,
    alpha: u8,
    clip_bottom: Option<i64>,
) {
    if alpha == 0 {
        return;
    }
    // hyperdash 外环的外半径是本体的 1.6 倍，再留出抗锯齿边缘。
    let radius = diameter / 2.0 * if object.hyper_dash { 1.6 } else { 1.0 };
    if alpha == 255 && clip_bottom.is_none_or(|bottom| cy + radius + 1.0 <= bottom as f64) {
        draw_catch_object(image, object, cx, cy, diameter);
        return;
    }
    let left = (cx - radius - 1.0).floor() as i64;
    let top = (cy - radius - 1.0).floor() as i64;
    let right = (cx + radius + 1.0).ceil() as i64;
    let bottom = ((cy + radius + 1.0).ceil() as i64).min(clip_bottom.unwrap_or(i64::MAX));
    if bottom <= top {
        return;
    }
    let mut sprite = Img::new((right - left) as u32, (bottom - top) as u32, [0, 0, 0, 0]);
    draw_catch_object(
        &mut sprite,
        object,
        cx - left as f64,
        cy - top as f64,
        diameter,
    );
    image.alpha_composite_scaled(&sprite, left, top, f64::from(alpha) / 255.0);
}

/// 应用难度、物件种类及游戏区域缩放后的物件直径。
pub fn object_diameter(object_scale: f64, playfield_scale: f64, scale_factor: f64) -> f64 {
    super::constants::OBJECT_RADIUS * 2.0 * object_scale * scale_factor * playfield_scale
}

/// 按物件类型与来源序号选择皮肤底图和叠层; 缺省底图时返回 None 回退到默认绘制.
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

/// 使用皮肤贴图绘制 Catch 物件; 返回 true 表示已由贴图替代, 无需重复默认绘制.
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

/// 下落、盘上与散出物件共用同一套场景几何和透明度规则。
pub(crate) fn draw_catch_object_scene(
    scene: &mut FrameSceneBuilder,
    object: &RenderObject,
    position: [f64; 2],
    diameter: f64,
    alpha: u8,
) {
    if alpha == 0 {
        return;
    }
    if let Some(skin) = scene.skin().cloned() {
        if draw_catch_object_skin(&skin, object, position, diameter, alpha, |sprite, spec| {
            scene.skin_sprite(sprite, spec);
        }) {
            return;
        }
    }
    let center = position.map(|value| value as f32);
    let radius = diameter as f32 / 2.0;
    let color = [object.color[0], object.color[1], object.color[2], alpha];
    match object.object_type {
        ObjType::Fruit | ObjType::Droplet | ObjType::TinyDroplet => {
            if object.hyper_dash {
                let hyper = crate::config::current().skin.HYPER_DASH;
                scene.ring(
                    center,
                    radius * 1.6,
                    radius * 0.6,
                    [hyper[0], hyper[1], hyper[2], alpha],
                );
            }
            // 半透明时本体止于白色边框内沿，避免边框区域重复混合透明度。
            scene.circle(
                center,
                if alpha < 255 { radius * 0.8 } else { radius },
                color,
            );
            scene.ring(center, radius, radius * 0.2, [255, 255, 255, alpha]);
        }
        ObjType::Banana => scene.ring(center, radius, radius * 0.2, color),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_hyperdash_outline_is_red_before_and_during_hidden_fade() {
        let mut object =
            super::super::objects::build_fruit_object(256.0, 1000, [30, 120, 220], None);
        object.hyper_dash = true;
        for alpha in [255, 128] {
            let mut image = Img::new(96, 96, [0, 0, 0, 0]);
            draw_catch_object_with_alpha(&mut image, &object, 48.0, 48.0, 32.0, alpha);
            assert_eq!(image.get(72, 48), [255, 0, 0, alpha]);
            assert_eq!(image.get(48, 48), [30, 120, 220, alpha]);
        }
    }

    #[test]
    fn custom_hyperdash_color_is_preserved_during_hidden_fade() {
        let mut config = crate::config::CoreConfig::default();
        config.skin.HYPER_DASH = [255, 82, 139];
        crate::config::with_config(std::sync::Arc::new(config), || {
            let mut object =
                super::super::objects::build_fruit_object(256.0, 1000, [30, 120, 220], None);
            object.hyper_dash = true;
            let mut image = Img::new(96, 96, [0, 0, 0, 0]);
            draw_catch_object_with_alpha(&mut image, &object, 48.0, 48.0, 32.0, 128);
            assert_eq!(image.get(72, 48), [255, 82, 139, 128]);
            assert_eq!(image.get(48, 48), [30, 120, 220, 128]);
        });
    }

    #[test]
    fn fading_applies_one_alpha_to_the_fruit_border_and_hyperdash_ring() {
        let mut object =
            super::super::objects::build_fruit_object(256.0, 1000, [30, 120, 220], None);
        object.hyper_dash = true;
        let mut image = Img::new(96, 96, [0, 0, 0, 0]);
        draw_catch_object_with_alpha(&mut image, &object, 48.0, 48.0, 32.0, 128);
        assert_eq!(image.get(48, 48), [30, 120, 220, 128]);
        assert_eq!(image.get(62, 48), [255, 255, 255, 128]);
        assert_eq!(image.get(72, 48)[3], 128);

        let mut absent = Img::new(96, 96, [0, 0, 0, 0]);
        draw_catch_object_with_alpha(&mut absent, &object, 48.0, 48.0, 32.0, 0);
        assert!(absent.alpha_bbox().is_none());

        let mut opaque = Img::new(96, 96, [0, 0, 0, 0]);
        let mut normal = Img::new(96, 96, [0, 0, 0, 0]);
        draw_catch_object_with_alpha(&mut opaque, &object, 48.0, 48.0, 32.0, 255);
        draw_catch_object(&mut normal, &object, 48.0, 48.0, 32.0);
        assert!(opaque.data == normal.data);
    }

    #[test]
    fn classic_fruit_is_circular_with_a_white_border() {
        let mut image = Img::new(96, 96, [0, 0, 0, 0]);
        draw_classic_fruit(&mut image, 48.0, 48.0, 64.0, [30, 120, 220], false);

        assert_eq!(image.get(48, 48), [30, 120, 220, 255]);
        assert_eq!(image.get(48, 19), image.get(19, 48));
        assert_eq!(image.get(48, 19)[0..3], [255, 255, 255]);
        assert_eq!(image.get(48, 10)[3], 0);
    }

    #[test]
    fn classic_banana_keeps_its_center_transparent() {
        let mut image = Img::new(96, 96, [0, 0, 0, 0]);
        draw_classic_banana(&mut image, 48.0, 48.0, 64.0, [255, 255, 255]);

        assert_eq!(image.get(48, 48)[3], 0);
        assert!(image.get(48, 19)[3] > 0);
    }
}

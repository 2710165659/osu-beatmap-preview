//! 皮肤贴图的场景变换和提交前裁剪。

pub(crate) mod digits;

use super::canvas::Img;
use super::scene::{SceneRect, SpriteSpec};
use crate::skin::SkinSprite;

pub(crate) fn centered(position: [f32; 2], size: [f32; 2]) -> SpriteSpec {
    SpriteSpec {
        position,
        origin: [0.5; 2],
        size,
        rotation: 0.0,
        color: [255; 4],
        additive: false,
    }
}

pub(crate) fn draw_cpu(
    target: &mut Img,
    sprite: &SkinSprite,
    spec: SpriteSpec,
    clip: Option<SceneRect>,
) {
    if sprite.transparent {
        return;
    }
    let bounds = SceneRect {
        x: 0.0,
        y: 0.0,
        width: target.w as f32,
        height: target.h as f32,
    };
    let clip = clip.map_or(bounds, |rect| bounds.intersect(rect));
    if !visible(&spec, clip) {
        return;
    }
    let transform = crate::storyboard::draw::SpriteTransform {
        position: spec.position,
        size: spec.size,
        origin: spec.origin,
        rotation: spec.rotation,
        colour: [
            f32::from(spec.color[0]) / 255.0,
            f32::from(spec.color[1]) / 255.0,
            f32::from(spec.color[2]) / 255.0,
        ],
        alpha: f32::from(spec.color[3]) / 255.0,
        additive: spec.additive,
    };
    crate::storyboard::draw::draw_transformed_sprite(
        target,
        &sprite.image,
        &transform,
        [clip.x, clip.y, clip.x + clip.width, clip.y + clip.height],
    );
}

pub(super) fn visible(spec: &SpriteSpec, clip: SceneRect) -> bool {
    let [w, h] = spec.size;
    if spec.color[3] == 0 || w == 0.0 || h == 0.0 || clip.width <= 0.0 || clip.height <= 0.0 {
        return false;
    }
    // 负尺寸翻转时锚点偏移保留符号，外接矩形的半径只取绝对值。
    let dx = (0.5 - spec.origin[0]) * w;
    let dy = (0.5 - spec.origin[1]) * h;
    let (sin, cos) = spec.rotation.sin_cos();
    let x = spec.position[0] + dx * cos - dy * sin;
    let y = spec.position[1] + dx * sin + dy * cos;
    let rx = ((w * cos).abs() + (h * sin).abs()) * 0.5;
    let ry = ((w * sin).abs() + (h * cos).abs()) * 0.5;
    let cx = x - (clip.x + clip.width * 0.5);
    let cy = y - (clip.y + clip.height * 0.5);
    if cx.abs() >= rx + clip.width * 0.5 || cy.abs() >= ry + clip.height * 0.5 {
        return false;
    }
    // 旋转后还需沿贴图自身的两条轴检查，避免仅外接矩形擦过视口角落。
    spec.rotation == 0.0
        || ((cx * cos + cy * sin).abs() * 2.0
            < w.abs() + clip.width * cos.abs() + clip.height * sin.abs()
            && (cy * cos - cx * sin).abs() * 2.0
                < h.abs() + clip.width * sin.abs() + clip.height * cos.abs())
}

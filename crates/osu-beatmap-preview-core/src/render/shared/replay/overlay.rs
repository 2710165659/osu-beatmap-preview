//! 物件与回放叠加层共享绘制契约：CPU 合成像素，WebGPU 提交精灵与几何命令。
use crate::render::{
    canvas::Img,
    scene::{FrameSceneBuilder, SceneRect, SpriteSpec},
};
use crate::skin::{Skin, SkinSprite};
use std::sync::Arc;

#[cfg_attr(not(feature = "replay"), allow(dead_code))]
pub(crate) trait OverlayCanvas {
    fn skin(&self) -> Option<&Arc<Skin>> {
        None
    }
    fn skin_time_ms(&self) -> i64 {
        0
    }
    fn skin_sprite(&mut self, _sprite: &SkinSprite, _spec: SpriteSpec) {}
    fn skin_sprite_clipped(&mut self, _sprite: &SkinSprite, _spec: SpriteSpec, _clip: SceneRect) {}
    fn dimensions(&self) -> (u32, u32);
    fn flashlight(
        &mut self,
        mask: &crate::render::visibility::Flashlight,
        rect: crate::render::geometry::PixelRect,
    );
    fn alpha_composite(&mut self, image: &Img, x: i64, y: i64);
    fn shared_sprite(&mut self, image: &Arc<Img>, x: i64, y: i64) {
        self.alpha_composite(image, x, y);
    }
    fn sprite_opacity(&mut self, image: &Arc<Img>, x: i64, y: i64, alpha: f64);
    fn sprite_clipped(
        &mut self,
        image: &Arc<Img>,
        x: i64,
        y: i64,
        clip_left: i64,
        clip_right: i64,
        alpha: f64,
    ) {
        let left = x.max(clip_left);
        let right = (x + i64::from(image.w)).min(clip_right);
        if right <= left {
            return;
        }
        if left == x && right == x + i64::from(image.w) {
            self.sprite_opacity(image, x, y, alpha);
        } else {
            let crop = Arc::new(image.crop((left - x) as u32, 0, (right - x) as u32, image.h));
            self.sprite_opacity(&crop, left, y, alpha);
        }
    }
    /// 填充矩形；半透明颜色按 src-over 混合。
    fn fill_rect_size(&mut self, x: i64, y: i64, w: i64, h: i64, color: [u8; 4]);
    /// 填充圆盘；供偏移条的中心标记和反馈效果共用。
    fn blend_circle(&mut self, cx: f64, cy: f64, radius: f64, color: [u8; 4]);
    fn gradient_ring(&mut self, center: (f64, f64), radius: f64, inner: f64, colors: [[u8; 4]; 2]);
    fn ring(&mut self, center: [f32; 2], radius: f32, thickness: f32, color: [u8; 4]);
    /// 混合绘制单段直线，用于判定条的刻度与平均偏移标记。
    fn blend_line(&mut self, x: f64, y: f64, tx: f64, ty: f64, width: f64, color: [u8; 4]);
    fn additive(&mut self, image: &Img, x: i64, y: i64, alpha: f64);
    fn additive_transformed(
        &mut self,
        image: &Arc<Img>,
        center: [f64; 2],
        scale: f64,
        rotation: f64,
        alpha: f64,
    ) {
        if alpha <= 0.0 {
            return;
        }
        if scale == 1.0 && rotation == 0.0 {
            self.additive(
                image,
                (center[0] - image.w as f64 / 2.0).round() as i64,
                (center[1] - image.h as f64 / 2.0).round() as i64,
                alpha,
            );
            return;
        }
        let mut sprite = image.resize_bilinear(
            (image.w as f64 * scale).round().max(1.0) as u32,
            (image.h as f64 * scale).round().max(1.0) as u32,
        );
        // CPU 图像旋转方向与游戏坐标相反；GPU 则直接使用顺时针弧度。
        if rotation != 0.0 {
            sprite = sprite.rotate_expand(-rotation);
        }
        self.additive(
            &sprite,
            (center[0] - sprite.w as f64 / 2.0).round() as i64,
            (center[1] - sprite.h as f64 / 2.0).round() as i64,
            alpha,
        );
    }
}
impl OverlayCanvas for Img {
    fn gradient_ring(&mut self, center: (f64, f64), radius: f64, inner: f64, colors: [[u8; 4]; 2]) {
        self.gradient_ring_aa(center.0, center.1, radius, inner, colors);
    }
    fn skin_sprite(&mut self, sprite: &SkinSprite, spec: SpriteSpec) {
        crate::render::skin::draw_cpu(self, sprite, spec, None);
    }
    fn skin_sprite_clipped(&mut self, sprite: &SkinSprite, spec: SpriteSpec, clip: SceneRect) {
        crate::render::skin::draw_cpu(self, sprite, spec, Some(clip));
    }
    fn ring(&mut self, center: [f32; 2], radius: f32, thickness: f32, color: [u8; 4]) {
        self.stroke_circle_aa(
            center[0].into(),
            center[1].into(),
            radius.into(),
            thickness.into(),
            color,
        );
    }
    fn dimensions(&self) -> (u32, u32) {
        (self.w, self.h)
    }
    fn sprite_opacity(&mut self, image: &Arc<Img>, x: i64, y: i64, alpha: f64) {
        self.alpha_composite_scaled(image, x, y, alpha);
    }
    fn flashlight(
        &mut self,
        mask: &crate::render::visibility::Flashlight,
        rect: crate::render::geometry::PixelRect,
    ) {
        mask.apply(self, rect);
    }
    fn alpha_composite(&mut self, image: &Img, x: i64, y: i64) {
        Img::alpha_composite(self, image, x, y);
    }
    fn fill_rect_size(&mut self, x: i64, y: i64, w: i64, h: i64, color: [u8; 4]) {
        Img::fill_rect_size(self, x, y, w, h, color);
    }
    fn blend_circle(&mut self, cx: f64, cy: f64, radius: f64, color: [u8; 4]) {
        Img::fill_circle_aa(self, cx, cy, radius, color);
    }
    fn blend_line(&mut self, x: f64, y: f64, tx: f64, ty: f64, width: f64, color: [u8; 4]) {
        Img::blend_line(self, x, y, tx, ty, width, color);
    }
    fn additive(&mut self, image: &Img, x: i64, y: i64, alpha: f64) {
        super::blend::composite(self, image, x, y, alpha);
    }
}

/// 为 CPU 像素画布附加皮肤与当前时间戳，供共享 OverlayCanvas 路径复用。
pub(crate) struct SkinnedImg<'a> {
    pub(crate) image: &'a mut Img,
    pub(crate) skin: Option<&'a Arc<Skin>>,
    pub(crate) time_ms: i64,
    cache: Option<crate::render::cpu::skin::SpriteCache>,
}

impl<'a> SkinnedImg<'a> {
    pub(crate) fn chart(image: &'a mut Img) -> Self {
        Self {
            cache: Some(Default::default()),
            ..Self::new(image, None, 0)
        }
    }

    pub(crate) fn new(image: &'a mut Img, skin: Option<&'a Arc<Skin>>, time_ms: i64) -> Self {
        Self {
            image,
            skin,
            time_ms,
            cache: None,
        }
    }
}

impl OverlayCanvas for SkinnedImg<'_> {
    fn gradient_ring(&mut self, center: (f64, f64), radius: f64, inner: f64, colors: [[u8; 4]; 2]) {
        self.image
            .gradient_ring_aa(center.0, center.1, radius, inner, colors);
    }
    fn skin(&self) -> Option<&Arc<Skin>> {
        self.skin
    }
    fn skin_time_ms(&self) -> i64 {
        self.time_ms
    }
    fn skin_sprite(&mut self, sprite: &SkinSprite, spec: SpriteSpec) {
        self.image.skin_sprite(sprite, spec);
    }
    fn skin_sprite_clipped(&mut self, sprite: &SkinSprite, spec: SpriteSpec, clip: SceneRect) {
        if let Some(cache) = &mut self.cache {
            cache.draw(self.image, sprite, spec, clip);
        } else {
            self.image.skin_sprite_clipped(sprite, spec, clip);
        }
    }
    fn dimensions(&self) -> (u32, u32) {
        self.image.dimensions()
    }
    fn flashlight(
        &mut self,
        mask: &crate::render::visibility::Flashlight,
        rect: crate::render::geometry::PixelRect,
    ) {
        self.image.flashlight(mask, rect);
    }
    fn alpha_composite(&mut self, image: &Img, x: i64, y: i64) {
        self.image.alpha_composite(image, x, y);
    }
    fn sprite_opacity(&mut self, image: &Arc<Img>, x: i64, y: i64, alpha: f64) {
        self.image.sprite_opacity(image, x, y, alpha);
    }
    fn fill_rect_size(&mut self, x: i64, y: i64, w: i64, h: i64, color: [u8; 4]) {
        self.image.fill_rect_size(x, y, w, h, color);
    }
    fn blend_circle(&mut self, cx: f64, cy: f64, radius: f64, color: [u8; 4]) {
        self.image.blend_circle(cx, cy, radius, color);
    }
    fn ring(&mut self, center: [f32; 2], radius: f32, thickness: f32, color: [u8; 4]) {
        self.image.ring(center, radius, thickness, color);
    }
    fn blend_line(&mut self, x: f64, y: f64, tx: f64, ty: f64, width: f64, color: [u8; 4]) {
        self.image.blend_line(x, y, tx, ty, width, color);
    }
    fn additive(&mut self, image: &Img, x: i64, y: i64, alpha: f64) {
        self.image.additive(image, x, y, alpha);
    }
}
impl OverlayCanvas for FrameSceneBuilder {
    fn gradient_ring(&mut self, center: (f64, f64), radius: f64, inner: f64, colors: [[u8; 4]; 2]) {
        self.gradient_ring(
            [center.0 as f32, center.1 as f32],
            radius as f32,
            inner as f32,
            colors,
        );
    }
    fn ring(&mut self, center: [f32; 2], radius: f32, thickness: f32, color: [u8; 4]) {
        self.ring(center, radius, thickness, color);
    }
    fn skin(&self) -> Option<&Arc<Skin>> {
        self.skin()
    }
    fn skin_time_ms(&self) -> i64 {
        self.skin_time_ms()
    }
    fn skin_sprite(&mut self, sprite: &SkinSprite, spec: SpriteSpec) {
        self.skin_sprite(sprite, spec);
    }
    fn skin_sprite_clipped(&mut self, sprite: &SkinSprite, spec: SpriteSpec, clip: SceneRect) {
        self.skin_sprite_clipped(sprite, spec, clip);
    }
    fn dimensions(&self) -> (u32, u32) {
        (self.width(), self.height())
    }
    fn sprite_opacity(&mut self, image: &Arc<Img>, x: i64, y: i64, alpha: f64) {
        self.sprite(
            Arc::clone(image),
            SceneRect {
                x: x as f32,
                y: y as f32,
                width: image.w as f32,
                height: image.h as f32,
            },
            alpha as f32,
        );
    }
    fn flashlight(
        &mut self,
        mask: &crate::render::visibility::Flashlight,
        rect: crate::render::geometry::PixelRect,
    ) {
        mask.draw_scene(self, rect);
    }
    fn shared_sprite(&mut self, image: &Arc<Img>, x: i64, y: i64) {
        self.sprite(
            Arc::clone(image),
            SceneRect {
                x: x as f32,
                y: y as f32,
                width: image.w as f32,
                height: image.h as f32,
            },
            1.0,
        );
    }
    fn alpha_composite(&mut self, image: &Img, x: i64, y: i64) {
        self.sprite(
            Arc::new(image.clone()),
            SceneRect {
                x: x as f32,
                y: y as f32,
                width: image.w as f32,
                height: image.h as f32,
            },
            1.0,
        );
    }
    fn fill_rect_size(&mut self, x: i64, y: i64, w: i64, h: i64, color: [u8; 4]) {
        self.rectangle(
            SceneRect {
                x: x as f32,
                y: y as f32,
                width: w as f32,
                height: h as f32,
            },
            color,
        );
    }
    fn blend_circle(&mut self, cx: f64, cy: f64, radius: f64, color: [u8; 4]) {
        self.circle([cx as f32, cy as f32], radius as f32, color);
    }
    fn blend_line(&mut self, x: f64, y: f64, tx: f64, ty: f64, width: f64, color: [u8; 4]) {
        self.line(
            [x as f32, y as f32],
            [tx as f32, ty as f32],
            width as f32,
            color,
        );
    }
    fn additive(&mut self, image: &Img, x: i64, y: i64, alpha: f64) {
        self.transformed_sprite(
            Arc::new(image.clone()),
            SpriteSpec {
                position: [x as f32, y as f32],
                origin: [0.0; 2],
                size: [image.w as f32, image.h as f32],
                rotation: 0.0,
                color: [255, 255, 255, (alpha.clamp(0.0, 1.0) * 255.0).round() as u8],
                additive: true,
            },
        );
    }

    fn additive_transformed(
        &mut self,
        image: &Arc<Img>,
        center: [f64; 2],
        scale: f64,
        rotation: f64,
        alpha: f64,
    ) {
        if alpha <= 0.0 {
            return;
        }
        // 图像身份在整个会话中保持稳定；逐帧只提交变换，不生成或上传动画位图。
        self.transformed_sprite(
            Arc::clone(image),
            SpriteSpec {
                position: [center[0] as f32, center[1] as f32],
                origin: [0.5; 2],
                size: [
                    (image.w as f64 * scale) as f32,
                    (image.h as f64 * scale) as f32,
                ],
                rotation: rotation.to_radians() as f32,
                color: [255, 255, 255, (alpha.clamp(0.0, 1.0) * 255.0).round() as u8],
                additive: true,
            },
        );
    }
}

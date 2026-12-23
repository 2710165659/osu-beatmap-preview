//! 静态长图中重复音符的双线性采样缓存，生命周期仅限一次绘制。

use crate::render::{
    canvas::Img,
    scene::{SceneRect, SpriteSpec},
};
use crate::skin::SkinSprite;
use crate::storyboard::draw::{blend_sample, sample_bilinear_clamped};
use std::sync::Arc;
use wide::f32x4;

struct Samples {
    texture: Arc<Img>,
    size: [u32; 2],
    pixels: Vec<[f32; 4]>,
}

#[derive(Default)]
pub(crate) struct SpriteCache {
    entries: Vec<Samples>,
    pixels: usize,
}

impl SpriteCache {
    pub fn draw(
        &mut self,
        target: &mut Img,
        sprite: &SkinSprite,
        spec: SpriteSpec,
        clip: SceneRect,
    ) {
        if sprite.transparent || spec.color[3] == 0 {
            return;
        }
        let [w, h] = spec.size;
        let left = spec.position[0] - w * 0.5;
        let top = spec.position[1] - h * 0.5;
        // 仅复用整数平移的居中贴图，长条主体、翻转与亚像素位置仍走通用逆映射。
        if spec.rotation != 0.0
            || spec.origin != [0.5; 2]
            || spec.color != [255; 4]
            || spec.additive
            || !(1.0..=512.0).contains(&w)
            || !(1.0..=512.0).contains(&h)
            || [left, top, w, h].iter().any(|v| v.fract() != 0.0)
        {
            return crate::render::skin::draw_cpu(target, sprite, spec, Some(clip));
        }
        let (x, y) = (left as i64, top as i64);
        let x0 = x.max(0).max(clip.x as i64);
        let y0 = y.max(0).max(clip.y as i64);
        let x1 = (x + w as i64)
            .min(target.w as i64)
            .min((clip.x + clip.width) as i64);
        let y1 = (y + h as i64)
            .min(target.h as i64)
            .min((clip.y + clip.height) as i64);
        if x1 <= x0 || y1 <= y0 {
            return;
        }
        let size = [w as u32, h as u32];
        let Some(samples) = self.samples(&sprite.image, size) else {
            return crate::render::skin::draw_cpu(target, sprite, spec, Some(clip));
        };
        for py in y0..y1 {
            let src = ((py - y) * w as i64 + x0 - x) as usize;
            let dst = target.idx(x0 as u32, py as u32);
            let count = (x1 - x0) as usize;
            let row = target.data[dst..dst + count * 4].chunks_exact_mut(4);
            for (dst, &sample) in row.zip(&samples[src..src + count]) {
                blend_sample(dst, sample, f32x4::ONE, 1.0, false);
            }
        }
    }

    fn samples(&mut self, texture: &Arc<Img>, size: [u32; 2]) -> Option<&[[f32; 4]]> {
        if let Some(i) = self
            .entries
            .iter()
            .position(|e| e.size == size && Arc::ptr_eq(&e.texture, texture))
        {
            return Some(&self.entries[i].pixels);
        }
        let [w, h] = size;
        let count = (w * h) as usize;
        // 缓存最多 2 MiB，保留浮点 alpha，避免先转成 RGBA8 再合成引入色差。
        if self.pixels + count > 128 * 1024 || self.entries.len() >= 64 {
            return None;
        }
        let axis = |i: u32, target: u32, source: u32| {
            let t = target as f32;
            let s = source as f32;
            (i as f32 + 0.5 - t * 0.5) / (t / s) + s * 0.5
        };
        let mut pixels = Vec::with_capacity(count);
        for y in 0..h {
            let v = axis(y, h, texture.h);
            for x in 0..w {
                pixels.push(sample_bilinear_clamped(texture, axis(x, w, texture.w), v));
            }
        }
        self.pixels += count;
        self.entries.push(Samples {
            texture: Arc::clone(texture),
            size,
            pixels,
        });
        Some(&self.entries.last()?.pixels)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::skin::{centered, draw_cpu};

    #[test]
    fn cached_note_keeps_fractional_alpha_and_per_draw_clipping() {
        let mut texture = Img::new(7, 5, [20, 180, 130, 99]);
        texture.set_rect_size(0, 0, 3, 4, [210, 28, 89, 247]);
        let sprite = SkinSprite::new(Arc::new(texture), true);
        let mut actual = Img::new(40, 32, [21, 91, 45, 173]);
        let mut expected = actual.clone();
        let mut cache = SpriteCache::default();
        for (x, y, size) in [
            (0., -2., 11.),
            (4., 3., 11.),
            (21., 12., 16.),
            (10.25, 7., 11.),
        ] {
            let clip = SceneRect {
                x: 2.,
                y: 1.,
                width: 30.,
                height: 24.,
            };
            let spec = centered([x + size * 0.5, y + size * 0.5], [size; 2]);
            cache.draw(&mut actual, &sprite, spec, clip);
            draw_cpu(&mut expected, &sprite, spec, Some(clip));
        }
        assert_eq!(actual.data, expected.data);
        assert_eq!(cache.entries.len(), 2);
    }
}

//! 皮肤贴图与动画的内存模型，不涉及文件读取和图片解码。

mod assets;
mod config;

pub use assets::*;
pub use config::*;

use std::sync::{Arc, OnceLock};

use crate::render::Img;

pub(crate) const STRIP_HEIGHT: u32 = 2048;
type SpriteStrips = Arc<[OnceLock<Arc<Img>>]>;

/// 素材的实际提供者，同一动画的所有帧来自同一层。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkinOrigin {
    Beatmap,
    User,
    Classic,
}

/// 单张皮肤贴图，保留原始像素，`@2x` 只影响逻辑尺寸。
#[derive(Debug, Clone)]
pub struct SkinSprite {
    pub image: Arc<Img>,
    pub origin: SkinOrigin,
    pub is_2x: bool,
    pub(crate) transparent: bool,
    pub(crate) top_padding: f32,
    #[cfg(feature = "replay")]
    glyph_bounds: OnceLock<[f32; 2]>,
    pub(crate) strips: Option<SpriteStrips>,
}

impl SkinSprite {
    pub fn new(image: Arc<Img>, is_2x: bool) -> Self {
        // 全透明贴图仍替代默认素材，但不需要注册纹理或提交命令。
        let first_pixel = image.data.chunks_exact(4).position(|pixel| pixel[3] != 0);
        let transparent = first_pixel.is_none();
        let top_padding = first_pixel.map_or(0.0, |i| (i / image.w as usize) as f32)
            * if is_2x { 0.5 } else { 1.0 };
        // 超长 LN 贴图无法整张上传。各列及动画帧共享按需生成的分片，CPU 直接采样原图。
        let strips = (image.h > 8192).then(|| {
            (0..image.h.div_ceil(STRIP_HEIGHT))
                .map(|_| OnceLock::new())
                .collect()
        });
        Self {
            origin: SkinOrigin::User,
            strips,
            image,
            is_2x,
            transparent,
            top_padding,
            #[cfg(feature = "replay")]
            glyph_bounds: OnceLock::new(),
        }
    }

    /// HUD 字形主体的上下边界。忽略淡光和阴影，只对参与排版的贴图计算一次。
    #[cfg(feature = "replay")]
    pub(crate) fn glyph_bounds(&self) -> [f32; 2] {
        *self.glyph_bounds.get_or_init(|| {
            let pixels = self.image.data.chunks_exact(4);
            let ink = |pixel: &[u8]| pixel[3] >= 64;
            let Some(first) = pixels.clone().position(ink) else {
                return [0.0, self.logical_size()[1]];
            };
            let last = pixels.rev().position(ink).unwrap_or(0);
            let width = self.image.w as usize;
            let unit = if self.is_2x { 0.5 } else { 1.0 };
            [
                (first / width) as f32 * unit,
                (self.image.h as usize - last / width) as f32 * unit,
            ]
        })
    }

    pub fn logical_size(&self) -> [f32; 2] {
        let scale = if self.is_2x { 0.5 } else { 1.0 };
        [self.image.w as f32 * scale, self.image.h as f32 * scale]
    }
}

/// 动画到末帧后的处理方式。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkinAnimationMode {
    Loop,
    HoldLast,
    Hide,
}

/// 非空皮肤动画帧序列。
#[derive(Debug, Clone)]
pub struct SkinAnimation {
    frames: Vec<SkinSprite>,
    fps: Option<f64>,
}

impl SkinAnimation {
    /// 创建动画，帧序列不能为空、`fps` 只接受有限正值。
    pub fn new(frames: Vec<SkinSprite>, fps: Option<f64>) -> Self {
        assert!(!frames.is_empty(), "SkinAnimation 至少需要一帧");
        Self {
            frames,
            fps: fps.filter(|fps| fps.is_finite() && *fps > 0.0),
        }
    }

    pub fn single(sprite: SkinSprite) -> Self {
        Self::new(vec![sprite], None)
    }

    pub fn frames(&self) -> &[SkinSprite] {
        &self.frames
    }

    /// 按毫秒直接求帧，负时间按首帧，自身帧率无效时使用 `default_fps`，仍无效则停在首帧。
    pub fn frame_at(
        &self,
        time_ms: f64,
        default_fps: f64,
        mode: SkinAnimationMode,
    ) -> Option<&SkinSprite> {
        self.frame_at_fps(time_ms, self.fps.unwrap_or(default_fps), mode)
    }

    /// 判定等使用模式固定帧率，独立于皮肤的 AnimationFramerate。
    pub(crate) fn frame_at_fps(
        &self,
        time_ms: f64,
        fps: f64,
        mode: SkinAnimationMode,
    ) -> Option<&SkinSprite> {
        if !fps.is_finite() || fps <= 0.0 {
            return self.frames.first();
        }
        let frame = ((time_ms.max(0.0) * fps) / 1000.0).floor();
        match mode {
            SkinAnimationMode::Loop => self.frames.get((frame % self.frames.len() as f64) as usize),
            SkinAnimationMode::HoldLast => {
                self.frames.get((frame as usize).min(self.frames.len() - 1))
            }
            SkinAnimationMode::Hide => self.frames.get(frame as usize),
        }
    }
}

//! 皮肤贴图与动画的内存模型, 不涉及文件读取和图片解码.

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

/// 单张皮肤贴图, 保留原始像素; `@2x` 只影响逻辑尺寸.
#[derive(Debug, Clone)]
pub struct SkinSprite {
    pub image: Arc<Img>,
    pub origin: SkinOrigin,
    pub is_2x: bool,
    pub(crate) transparent: bool,
    pub(crate) strips: Option<SpriteStrips>,
}

impl SkinSprite {
    pub fn new(image: Arc<Img>, is_2x: bool) -> Self {
        // 全透明贴图仍替代默认素材, 但不需要注册纹理或提交命令.
        let transparent = image
            .data
            .iter()
            .skip(3)
            .step_by(4)
            .all(|&alpha| alpha == 0);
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
        }
    }

    pub fn logical_size(&self) -> [f32; 2] {
        let scale = if self.is_2x { 0.5 } else { 1.0 };
        [self.image.w as f32 * scale, self.image.h as f32 * scale]
    }
}

/// 动画到末帧后的处理方式.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkinAnimationMode {
    Loop,
    HoldLast,
    Hide,
}

/// 非空皮肤动画帧序列.
#[derive(Debug, Clone)]
pub struct SkinAnimation {
    frames: Vec<SkinSprite>,
    fps: Option<f64>,
}

impl SkinAnimation {
    /// 创建动画; 帧序列不能为空, `fps` 只接受有限正值.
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

    /// 按毫秒直接求帧; 负时间按首帧, 自身帧率无效时使用 `default_fps`, 仍无效则停在首帧.
    pub fn frame_at(
        &self,
        time_ms: f64,
        default_fps: f64,
        mode: SkinAnimationMode,
    ) -> Option<&SkinSprite> {
        let fps = self.fps.unwrap_or(default_fps);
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

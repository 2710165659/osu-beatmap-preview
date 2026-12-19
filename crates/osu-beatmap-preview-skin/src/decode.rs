//! 按来源缓存原始贴图, 同一动画不混用不同来源或帧编号规则.

use std::collections::HashMap;
use std::io::Cursor;
use std::sync::Arc;

use image::{DynamicImage, ImageDecoder, ImageReader, Limits};
use osu_beatmap_preview_core::skin::{SkinAnimation, SkinSprite};
use osu_beatmap_preview_core::Img;

use crate::source::{normalize_path, SkinSource};

const MAX_FRAMES: usize = 1024;
const MAX_DECODED_BYTES: u64 = 256 * 1024 * 1024;

struct Layer<'a> {
    source: &'a mut dyn SkinSource,
    cache: HashMap<String, Option<SkinSprite>>,
}

pub(crate) struct Loader<'a> {
    layers: Vec<Layer<'a>>,
    remaining: u64,
    fps: Option<f64>,
    pub(crate) diagnostics: Vec<String>,
}

impl<'a> Loader<'a> {
    pub(crate) fn new(
        sources: impl Iterator<Item = &'a mut dyn SkinSource>,
        fps: Option<f64>,
    ) -> Self {
        Self {
            layers: sources
                .map(|source| Layer {
                    source,
                    cache: HashMap::new(),
                })
                .collect(),
            remaining: MAX_DECODED_BYTES,
            fps,
            diagnostics: Vec::new(),
        }
    }

    pub(crate) fn has_textures(&self) -> bool {
        self.layers
            .iter()
            .any(|layer| layer.cache.values().any(Option::is_some))
    }

    pub(crate) fn sprite(&mut self, name: &str) -> Option<SkinSprite> {
        self.sprite_with_default(None, name)
    }

    pub(crate) fn sprite_with_default(
        &mut self,
        custom: Option<&str>,
        default: &str,
    ) -> Option<SkinSprite> {
        for layer in &mut self.layers {
            for name in custom.into_iter().chain([default]) {
                if let Some(sprite) = layer.sprite(name, &mut self.remaining, &mut self.diagnostics)
                {
                    return Some(sprite);
                }
            }
        }
        None
    }

    pub(crate) fn animation(&mut self, name: &str) -> Option<SkinAnimation> {
        self.animation_with_default(None, name)
    }

    pub(crate) fn animation_with_default(
        &mut self,
        custom: Option<&str>,
        default: &str,
    ) -> Option<SkinAnimation> {
        for layer in &mut self.layers {
            for name in custom.into_iter().chain([default]) {
                for separator in ["-", ""] {
                    let frames: Vec<_> = (0..MAX_FRAMES)
                        .map_while(|index| {
                            layer.sprite(
                                &format!("{name}{separator}{index}"),
                                &mut self.remaining,
                                &mut self.diagnostics,
                            )
                        })
                        .collect();
                    if !frames.is_empty() {
                        return Some(SkinAnimation::new(frames, self.fps));
                    }
                }
                if let Some(sprite) = layer.sprite(name, &mut self.remaining, &mut self.diagnostics)
                {
                    return Some(SkinAnimation::single(sprite));
                }
            }
        }
        None
    }
}

impl Layer<'_> {
    fn sprite(
        &mut self,
        name: &str,
        remaining: &mut u64,
        diagnostics: &mut Vec<String>,
    ) -> Option<SkinSprite> {
        if name.len() > 1024 {
            return None;
        }
        let name = normalize_path(name)?;
        for suffix in ["@2x", ""] {
            for extension in ["png", "jpg", "jpeg"] {
                let path = format!("{name}{suffix}.{extension}");
                let sprite = self.cache.entry(path).or_insert_with_key(|path| {
                    let result = match self.source.read(path) {
                        Ok(None) => return None,
                        Ok(Some(bytes)) => decode(&bytes, remaining),
                        Err(error) => Err(error.to_string()),
                    };
                    match result {
                        Ok(image) => Some(SkinSprite::new(Arc::new(image), !suffix.is_empty())),
                        Err(error) => {
                            diagnostics.push(format!("{path}: {error}"));
                            None
                        }
                    }
                });
                if let Some(sprite) = sprite {
                    return Some(sprite.clone());
                }
            }
        }
        None
    }
}

fn decode(bytes: &[u8], remaining: &mut u64) -> Result<Img, String> {
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|e| e.to_string())?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(128 * 1024 * 1024);
    reader.limits(limits);
    let decoder = reader.into_decoder().map_err(|e| e.to_string())?;
    let (w, h) = decoder.dimensions();
    let size = u64::from(w) * u64::from(h) * 4;
    if size > *remaining || decoder.total_bytes() > 128 * 1024 * 1024 {
        return Err("皮肤贴图超出解码内存限制".into());
    }
    let image = DynamicImage::from_decoder(decoder).map_err(|e| e.to_string())?;
    *remaining -= size;
    Ok(Img {
        w,
        h,
        data: image.into_rgba8().into_raw(),
    })
}

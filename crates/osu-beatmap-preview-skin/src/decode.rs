//! 按来源缓存原始贴图，同一动画不混用不同来源或帧编号规则。

use std::collections::HashMap;
use std::io::Cursor;
use std::sync::Arc;

use image::{DynamicImage, ImageDecoder, ImageReader, Limits};
use osu_beatmap_preview_core::skin::{SkinAnimation, SkinOrigin, SkinSprite};
use osu_beatmap_preview_core::Img;

use crate::source::{normalize_path, SkinSource};

const MAX_TEXTURE_SIZE: u32 = 8192;
const MAX_FRAMES: usize = 1024;
const MAX_DECODED_BYTES: u64 = 256 * 1024 * 1024;

struct Layer<'a> {
    origin: SkinOrigin,
    source: &'a mut dyn SkinSource,
    cache: HashMap<(String, u32), Option<SkinSprite>>,
}

pub(crate) struct Loader<'a> {
    layers: Vec<Layer<'a>>,
    remaining: u64,
    pub(crate) has_textures: bool,
    fps: Option<f64>,
    frame_limit: usize,
    pub(crate) diagnostics: Vec<String>,
}

impl<'a> Loader<'a> {
    pub(crate) fn new(
        sources: impl IntoIterator<Item = (SkinOrigin, &'a mut dyn SkinSource)>,
        fps: Option<f64>,
    ) -> Self {
        Self {
            layers: sources
                .into_iter()
                .map(|(origin, source)| Layer {
                    origin,
                    source,
                    cache: HashMap::new(),
                })
                .collect(),
            remaining: MAX_DECODED_BYTES,
            has_textures: false,
            fps,
            frame_limit: MAX_FRAMES,
            diagnostics: Vec::new(),
        }
    }

    pub(crate) fn first_frame_only(&mut self) {
        self.frame_limit = 1;
    }

    pub(crate) fn add_classic(&mut self, source: &'a mut dyn SkinSource) {
        self.layers.push(Layer {
            origin: SkinOrigin::Classic,
            source,
            cache: HashMap::new(),
        });
    }

    pub(crate) fn sprite_from(&mut self, origin: SkinOrigin, name: &str) -> Option<SkinSprite> {
        self.layers
            .iter_mut()
            .find(|layer| layer.origin == origin)?
            .sprite(
                name,
                MAX_TEXTURE_SIZE,
                &mut self.remaining,
                &mut self.diagnostics,
            )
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
                if let Some(sprite) = layer.sprite(
                    name,
                    MAX_TEXTURE_SIZE,
                    &mut self.remaining,
                    &mut self.diagnostics,
                ) {
                    self.has_textures = true;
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
        self.load_animation(custom, default, MAX_TEXTURE_SIZE)
    }

    pub(crate) fn mania_body(
        &mut self,
        custom: Option<&str>,
        default: &str,
    ) -> Option<SkinAnimation> {
        // Legacy 长条主体支持 32800 行和对应的 @2x 素材，仍计入总解码预算。
        self.load_animation(custom, default, 32800 * 2)
    }

    fn load_animation(
        &mut self,
        custom: Option<&str>,
        default: &str,
        max_height: u32,
    ) -> Option<SkinAnimation> {
        for layer in &mut self.layers {
            for name in custom.into_iter().chain([default]) {
                for separator in ["-", ""] {
                    let frames: Vec<_> = (0..self.frame_limit)
                        .map_while(|index| {
                            layer.sprite(
                                &format!("{name}{separator}{index}"),
                                max_height,
                                &mut self.remaining,
                                &mut self.diagnostics,
                            )
                        })
                        .collect();
                    if !frames.is_empty() {
                        self.has_textures = true;
                        return Some(SkinAnimation::new(frames, self.fps));
                    }
                }
                if let Some(sprite) =
                    layer.sprite(name, max_height, &mut self.remaining, &mut self.diagnostics)
                {
                    self.has_textures = true;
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
        max_height: u32,
        remaining: &mut u64,
        diagnostics: &mut Vec<String>,
    ) -> Option<SkinSprite> {
        if name.len() > 1024 {
            return None;
        }
        let name = normalize_path(name)?;
        // LegacyBeatmapSkin 不自动选择高清变体。
        let suffixes: &[&str] = if self.origin == SkinOrigin::Beatmap {
            &[""]
        } else {
            &["@2x", ""]
        };
        for &suffix in suffixes {
            for extension in ["png", "jpg", "jpeg"] {
                let path = format!("{name}{suffix}.{extension}");
                let sprite =
                    self.cache
                        .entry((path, max_height))
                        .or_insert_with_key(|(path, _)| {
                            let result = match self.source.read(path) {
                                Ok(None) => return None,
                                Ok(Some(bytes)) => decode(&bytes, max_height, remaining),
                                Err(error) => Err(error.to_string()),
                            };
                            match result {
                                Ok(image) => {
                                    let mut sprite =
                                        SkinSprite::new(Arc::new(image), !suffix.is_empty());
                                    sprite.origin = self.origin;
                                    Some(sprite)
                                }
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

fn decode(bytes: &[u8], max_height: u32, remaining: &mut u64) -> Result<Img, String> {
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|e| e.to_string())?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_TEXTURE_SIZE);
    limits.max_image_height = Some(max_height);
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::MemorySkinSource;
    use image::{ImageFormat, RgbaImage};

    #[test]
    fn long_body_keeps_original_rows_and_obeys_decode_budget() {
        let mut png = Cursor::new(Vec::new());
        RgbaImage::new(2, 32800)
            .write_to(&mut png, ImageFormat::Png)
            .unwrap();
        let mut source = MemorySkinSource::new();
        source.insert("long.png", png.get_ref().clone()).unwrap();
        let mut loader = Loader::new(
            [(SkinOrigin::User, &mut source as &mut dyn SkinSource)],
            None,
        );
        assert!(loader.sprite("long").is_none());
        let body = loader.mania_body(Some("long"), "mania-note1L").unwrap();
        assert_eq!(body.frames()[0].image.h, 32800);
        let mut remaining = 100;
        assert!(decode(png.get_ref(), 32800, &mut remaining).is_err());
        assert_eq!(remaining, 100);
    }
}

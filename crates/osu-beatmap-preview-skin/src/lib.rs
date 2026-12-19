//! 将 Legacy 皮肤和可选谱面素材加载为 core 使用的内存资源.

mod decode;
mod ini;
mod mapping;
mod source;

use osu_beatmap_preview_core::render::geometry::GameMode;
use osu_beatmap_preview_core::skin::Skin;

use decode::Loader;
pub use ini::parse_skin_ini;
pub use source::{DirSkinSource, MemorySkinSource, SkinSource, ZipSkinSource};

#[derive(Debug)]
pub struct LoadedSkin {
    pub skin: Skin,
    pub has_textures: bool,
    pub diagnostics: Vec<String>,
}

/// `beatmap` 为 None 时关闭谱面覆盖. 谱面只覆盖贴图, 不替换用户的 skin.ini.
pub fn load_skin<'a>(
    mut user: Option<&'a mut dyn SkinSource>,
    beatmap: Option<&'a mut dyn SkinSource>,
    mode: GameMode,
    keys: u8,
) -> LoadedSkin {
    let mut diagnostics = Vec::new();
    let config = match user.as_mut().map(|source| source.read("skin.ini")) {
        Some(Ok(Some(bytes))) if bytes.len() <= 1024 * 1024 => parse_skin_ini(&bytes),
        Some(Ok(Some(_))) => {
            diagnostics.push("skin.ini 超过 1 MiB".into());
            Default::default()
        }
        Some(Err(error)) => {
            diagnostics.push(format!("skin.ini: {error}"));
            Default::default()
        }
        _ => Default::default(),
    };
    let mut loader = Loader::new(
        beatmap.into_iter().chain(user),
        config.general.animation_framerate,
    );
    let skin = mapping::map_skin(&mut loader, config, mode, keys);
    let has_textures = loader.has_textures();
    diagnostics.extend(loader.diagnostics);
    LoadedSkin {
        skin,
        has_textures,
        diagnostics,
    }
}

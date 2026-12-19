//! CLI 皮肤加载与产物命名辅助.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use osu_beatmap_preview_core::model::Beatmap;
use osu_beatmap_preview_core::render::geometry::GameMode;
use osu_beatmap_preview_core::skin::Skin;
use osu_beatmap_preview_core::support::error::{PreviewError, Result};
use osu_beatmap_preview_skin::{load_skin, DirSkinSource, SkinSource, ZipSkinSource};
use sha2::{Digest, Sha256};

use crate::application::request::SkinOptions;

pub(crate) fn mode_from_id(target_mode: i32) -> GameMode {
    match target_mode {
        1 => GameMode::Taiko,
        2 => GameMode::Catch,
        3 => GameMode::Mania,
        _ => GameMode::Standard,
    }
}

pub(crate) fn mania_keys(beatmap: &Beatmap, target_mode: i32) -> u8 {
    if target_mode != 3 {
        return 0;
    }
    osu_beatmap_preview_core::render::cpu::modes::mania::resolve_key_count(beatmap)
        .ok()
        .and_then(|keys| u8::try_from(keys).ok())
        .unwrap_or(4)
}

pub(crate) fn disables_output_cache(skin: &SkinOptions) -> bool {
    skin.path
        .as_deref()
        .is_some_and(|path| !Path::new(path).is_file())
}

pub(crate) fn skin_artifact_tag(skin: &SkinOptions) -> Option<String> {
    match (skin.path.as_deref(), skin.beatmap_override) {
        (None, false) => None,
        (None, true) => Some("skin-beatmap".to_string()),
        (Some(path), beatmap_override) => {
            let resolved = Path::new(path)
                .canonicalize()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_else(|_| path.to_string());
            let digest = Sha256::digest(resolved.as_bytes());
            let mut hex = String::with_capacity(8);
            for byte in &digest[..4] {
                use std::fmt::Write as _;
                let _ = write!(&mut hex, "{byte:02x}");
            }
            if beatmap_override {
                Some(format!("skin-{hex}-beatmap"))
            } else {
                Some(format!("skin-{hex}"))
            }
        }
    }
}

pub(crate) fn skin_cache_source_path(skin: &SkinOptions) -> Option<PathBuf> {
    let path = Path::new(skin.path.as_deref()?);
    path.is_file().then(|| path.to_path_buf())
}

pub(crate) fn load_skin_for_request(
    skin: &SkinOptions,
    osz_path: Option<&Path>,
    mode: GameMode,
    keys: u8,
) -> Result<Option<Arc<Skin>>> {
    let mut user = match skin.path.as_deref() {
        Some(path) => Some(open_user_skin(Path::new(path))?),
        None => None,
    };
    let mut beatmap = if skin.beatmap_override {
        match osz_path {
            Some(path) => Some(open_zip_skin(path, "beatmap .osz")?),
            None => None,
        }
    } else {
        None
    };
    if user.is_none() && beatmap.is_none() {
        return Ok(None);
    }

    let loaded = load_skin(
        user.as_mut().map(|source| source as &mut dyn SkinSource),
        beatmap.as_mut().map(|source| source as &mut dyn SkinSource),
        mode,
        keys,
    );
    for diagnostic in &loaded.diagnostics {
        crate::logging::event("skin", "warn", None, diagnostic);
    }
    // 仅启用谱面覆盖且无贴图命中时回退 None, 保留无皮肤渲染路径.
    if user.is_none() && !loaded.has_textures {
        return Ok(None);
    }
    Ok(Some(Arc::new(loaded.skin)))
}

enum CliSkinSource {
    Dir(DirSkinSource),
    Zip(ZipSkinSource),
}

impl SkinSource for CliSkinSource {
    fn read(&mut self, path: &str) -> std::io::Result<Option<Vec<u8>>> {
        match self {
            Self::Dir(source) => source.read(path),
            Self::Zip(source) => source.read(path),
        }
    }
}

fn open_user_skin(path: &Path) -> Result<CliSkinSource> {
    if path.is_dir() {
        let source = DirSkinSource::open(path).map_err(|error| {
            PreviewError::new(format!(
                "failed to open skin directory '{}': {error}",
                path.display()
            ))
        })?;
        return Ok(CliSkinSource::Dir(source));
    }
    if path.is_file() {
        return open_zip_skin(path, "skin archive").map(CliSkinSource::Zip);
    }
    Err(PreviewError::new(format!(
        "skin path does not exist: '{}'",
        path.display()
    )))
}

fn open_zip_skin(path: &Path, label: &str) -> Result<ZipSkinSource> {
    let bytes = std::fs::read(path).map_err(|error| {
        PreviewError::new(format!(
            "failed to read {label} '{}': {error}",
            path.display()
        ))
    })?;
    let source = ZipSkinSource::from_bytes(bytes).map_err(|error| {
        PreviewError::new(format!(
            "failed to open {label} '{}': {error}",
            path.display()
        ))
    })?;
    Ok(source)
}

//! CLI 皮肤文件接入、输出缓存和预览资源选择。

use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::output_plan::{OutputFormat, RenderPlan};
use osu_beatmap_preview_core::model::Beatmap;
use osu_beatmap_preview_core::render::geometry::GameMode;
use osu_beatmap_preview_core::skin::Skin;
use osu_beatmap_preview_core::support::error::{PreviewError, Result};
use osu_beatmap_preview_skin::{
    ClassicSource, DirSkinSource, SkinSource, SkinTarget, SkinUsage, ZipSkinSource,
};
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

pub(crate) fn disables_output_cache(skin: &SkinOptions) -> bool {
    classic_path(skin).is_some_and(|path| !path.is_file())
        || skin
            .path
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

pub(super) fn cache_sources(skin: &SkinOptions) -> Vec<PathBuf> {
    let mut sources = Vec::new();
    if let Some(path) = skin.path.as_deref().map(Path::new).filter(|p| p.is_file()) {
        sources.push(path.to_owned());
    }
    if let Some(path) = classic_path(skin) {
        sources.push(path);
    }
    sources
}

fn classic_path(skin: &SkinOptions) -> Option<PathBuf> {
    let path = crate::config::current()
        .legacy_skin
        .OSU_RESOURCES_DLL_PATH
        .trim();
    (!path.is_empty() && (skin.path.is_some() || skin.beatmap_override))
        .then(|| crate::config::resolve_path(path))
}

pub(super) fn usage(plan: &RenderPlan, replay: bool) -> SkinUsage {
    let mode = mode_from_id(plan.target_mode);
    if plan.format == OutputFormat::Png && mode != GameMode::Standard {
        return SkinUsage::Chart;
    }
    if replay {
        return SkinUsage::Replay;
    }
    let render = &crate::config::current().render;
    let show_player = match (mode, plan.format) {
        (GameMode::Standard, OutputFormat::Png) => render.standard.png.style.SHOW_CURSOR,
        (GameMode::Standard, OutputFormat::Gif) => render.standard.gif.style.SHOW_CURSOR,
        (GameMode::Standard, OutputFormat::Mp4) => render.standard.mp4.style.SHOW_CURSOR,
        (GameMode::Catch, OutputFormat::Gif) => render.catch.gif.style.SHOW_CATCHER,
        (GameMode::Catch, OutputFormat::Mp4) => render.catch.mp4.style.SHOW_CATCHER,
        _ => false,
    };
    SkinUsage::Preview { show_player }
}

pub(super) fn load_skin_for_request(
    skin: &SkinOptions,
    osz_path: Option<&Path>,
    archive: Option<zip::ZipArchive<File>>,
    beatmap: &Beatmap,
    plan: &RenderPlan,
    usage: SkinUsage,
) -> Result<Option<Arc<Skin>>> {
    let mut user = skin
        .path
        .as_deref()
        .map(Path::new)
        .map(open_user_skin)
        .transpose()?;
    let mut map = if skin.beatmap_override {
        match archive {
            Some(archive) => Some(ZipSkinSource::from_archive(archive).map_err(|error| {
                PreviewError::new(format!("failed to index beatmap .osz: {error}"))
            })?),
            None => osz_path.map(open_zip_skin).transpose()?,
        }
    } else {
        None
    };
    if user.is_none() && map.is_none() {
        return Ok(None);
    }
    let mut classic = classic_path(skin).map(|path| DeferredClassic {
        path: Some(path),
        source: None,
    });
    let target = SkinTarget::new(mode_from_id(plan.target_mode), beatmap);
    let loaded = target.load(
        user.as_deref_mut().map(|s| s as &mut dyn SkinSource),
        map.as_mut().map(|s| s as &mut dyn SkinSource),
        classic.as_mut().map(|s| s as &mut dyn SkinSource),
        usage,
    );
    for diagnostic in &loaded.diagnostics {
        crate::logging::event("skin", "warn", None, diagnostic);
    }
    Ok(loaded.into_skin().map(Arc::new))
}

// 未触发 Classic 时不打开 DLL，打开失败只报告一次，其他来源仍可正常使用。
struct DeferredClassic {
    path: Option<PathBuf>,
    source: Option<ClassicSource>,
}

impl SkinSource for DeferredClassic {
    fn read(&mut self, path: &str) -> std::io::Result<Option<Vec<u8>>> {
        if let Some(dll) = self.path.take() {
            self.source = Some(ClassicSource::open(&dll).map_err(|error| {
                std::io::Error::new(error.kind(), format!("{}: {error}", dll.display()))
            })?);
        }
        match &mut self.source {
            Some(source) => source.read(path),
            None => Ok(None),
        }
    }
}

fn open_user_skin(path: &Path) -> Result<Box<dyn SkinSource>> {
    if path.is_dir() {
        let source = DirSkinSource::open(path).map_err(|error| {
            PreviewError::new(format!(
                "failed to open skin directory '{}': {error}",
                path.display()
            ))
        })?;
        Ok(Box::new(source))
    } else {
        Ok(Box::new(open_zip_skin(path)?))
    }
}

fn open_zip_skin(path: &Path) -> Result<ZipSkinSource<File>> {
    File::open(path)
        .and_then(ZipSkinSource::from_reader)
        .map_err(|error| {
            PreviewError::new(format!(
                "failed to open skin archive '{}': {error}",
                path.display()
            ))
        })
}

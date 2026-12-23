//! 将 Legacy 皮肤和可选谱面素材加载为 core 使用的内存资源。

#[cfg(not(target_arch = "wasm32"))]
mod classic;
#[cfg(not(target_arch = "wasm32"))]
pub use classic::ClassicSource;

mod decode;
mod ini;
mod mapping;
mod source;

use osu_beatmap_preview_core::render::geometry::GameMode;
use osu_beatmap_preview_core::skin::{Skin, SkinConfig, SkinOrigin};
use osu_beatmap_preview_core::{Beatmap, RealtimeMode};

use decode::Loader;
pub use ini::parse_skin_ini;
pub use source::{DirSkinSource, MemorySkinSource, SkinSource, ZipSkinSource};

#[derive(Debug)]
pub struct LoadedSkin {
    pub skin: Skin,
    pub has_textures: bool,
    pub diagnostics: Vec<String>,
}

impl LoadedSkin {
    pub fn into_skin(self) -> Option<Skin> {
        (self.has_textures || self.skin.config != SkinConfig::default()).then_some(self.skin)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SkinTarget {
    mode: GameMode,
    keys: u8,
}

impl SkinTarget {
    pub fn new(mode: GameMode, beatmap: &Beatmap) -> Self {
        let keys = if mode == GameMode::Mania {
            osu_beatmap_preview_core::render::cpu::modes::mania::resolve_key_count(beatmap)
                .ok()
                .and_then(|keys| u8::try_from(keys).ok())
                .unwrap_or(4)
        } else {
            0
        };
        Self { mode, keys }
    }

    pub fn realtime(mode: RealtimeMode, beatmap: &Beatmap) -> Self {
        Self::new(
            match mode {
                RealtimeMode::Standard => GameMode::Standard,
                RealtimeMode::Taiko => GameMode::Taiko,
                RealtimeMode::Catch => GameMode::Catch,
                RealtimeMode::Mania => GameMode::Mania,
            },
            beatmap,
        )
    }

    /// 谱面层只覆盖素材，配置始终取自用户皮肤。
    pub fn load<'a>(
        self,
        mut user: Option<&'a mut dyn SkinSource>,
        beatmap: Option<&'a mut dyn SkinSource>,
        classic: Option<&'a mut dyn SkinSource>,
        usage: SkinUsage,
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
        let has_user = user.is_some();
        let mut loader = Loader::new(
            beatmap
                .map(|source| (SkinOrigin::Beatmap, source))
                .into_iter()
                .chain(user.map(|source| (SkinOrigin::User, source))),
            config.general.animation_framerate,
        );
        if let Some(classic) = classic {
            // 仅在未选择用户皮肤时探测，此时查找范围只有谱面层。
            if has_user || provides_legacy(&mut loader, self.mode) {
                loader.add_classic(classic);
            }
        }
        let skin = mapping::map_skin(&mut loader, config, self.mode, self.keys, usage);
        let has_textures = loader.has_textures;
        diagnostics.extend(loader.diagnostics);
        LoadedSkin {
            skin,
            has_textures,
            diagnostics,
        }
    }
}

/// 对应 lazer 各模式的 IsProvidingLegacyResources。谱面没有自定义 ComboPrefix 和 KeyImage。
fn provides_legacy(loader: &mut Loader<'_>, mode: GameMode) -> bool {
    // 探测结果可复用解码缓存，但不计入当前输出实际采用的素材。
    let mut has = |name| loader.sprite_from(SkinOrigin::Beatmap, name).is_some();
    has("score-0")
        || match mode {
            GameMode::Standard => has("hitcircle"),
            GameMode::Taiko => has("taikohitcircle") || has("taiko-bar-left"),
            GameMode::Catch => has("fruit-pear"),
            GameMode::Mania => has("mania-key1-0") || has("mania-key1"),
        }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkinUsage {
    /// 完整素材映射，供需要自行选择素材的调用方使用。
    Full,
    /// Taiko、Catch 和 Mania 的静态长图。
    Chart,
    /// 谱面预览，按当前设置选择自动光标或接盘。
    Preview {
        show_player: bool,
    },
    Replay,
}

impl SkinUsage {
    fn feedback(self) -> bool {
        matches!(self, Self::Full | Self::Replay)
    }

    fn player(self) -> bool {
        self.feedback() || matches!(self, Self::Preview { show_player: true })
    }
}

pub fn load_skin<'a>(
    user: Option<&'a mut dyn SkinSource>,
    beatmap: Option<&'a mut dyn SkinSource>,
    mode: GameMode,
    keys: u8,
) -> LoadedSkin {
    SkinTarget { mode, keys }.load(user, beatmap, None, SkinUsage::Full)
}

#[cfg(test)]
mod tests;

//! Web 会话持有皮肤包与可选谱面包，加载成功后再提交切换。
use super::{js_error, RealtimeSession, WebGpuSession};
use osu_beatmap_preview_skin::{SkinArchive, SkinTarget, SkinUsage};
use wasm_bindgen::prelude::*;

pub(super) struct SessionSkins {
    user: Option<SkinArchive>,
    map: Option<SkinArchive>,
    enabled: bool,
}

impl SessionSkins {
    pub fn new(user: Option<Vec<u8>>, map: Option<Vec<u8>>, enabled: bool) -> Self {
        Self {
            user: user.map(SkinArchive::new),
            map: map.map(SkinArchive::new),
            enabled,
        }
    }

    pub fn apply(&mut self, session: &mut RealtimeSession) -> Result<(), JsValue> {
        let map = self.map.as_mut().filter(|_| self.enabled);
        Self::load(session, self.user.as_mut(), map)
    }

    fn load(
        session: &mut RealtimeSession,
        user: Option<&mut SkinArchive>,
        map: Option<&mut SkinArchive>,
    ) -> Result<(), JsValue> {
        if user.is_none() && map.is_none() {
            return session.set_skin(None).map_err(js_error);
        }
        let user = user
            .map(SkinArchive::begin_load)
            .transpose()
            .map_err(|e| JsValue::from_str(&format!("皮肤包无效：{e}")))?;
        let map = map
            .map(SkinArchive::begin_load)
            .transpose()
            .map_err(|e| JsValue::from_str(&format!("谱面包皮肤读取失败：{e}")))?;
        let target = SkinTarget::new(session.mode(), session.beatmap());
        // 实时预览允许随时显示光标或接盘，切换时不重新解包。
        let usage = SkinUsage::for_output(
            session.mode(),
            false,
            session.replay_timeline().is_some(),
            true,
        );
        let skin = target.load(user, map, None, usage).into_skin();
        session
            .set_skin(skin.map(std::sync::Arc::new))
            .map_err(js_error)
    }

    pub fn replace_map(
        &mut self,
        session: &mut RealtimeSession,
        bytes: Option<Vec<u8>>,
    ) -> Result<(), JsValue> {
        let mut map = bytes.map(SkinArchive::new);
        if self.enabled {
            Self::load(session, self.user.as_mut(), map.as_mut())?;
        }
        self.map = map;
        Ok(())
    }
}

#[wasm_bindgen]
impl WebGpuSession {
    /// 热切换或清除用户皮肤，失败时保留原皮肤和播放进度。
    #[wasm_bindgen(js_name = setSkin)]
    pub fn set_skin(&mut self, bytes: Option<Vec<u8>>) -> Result<(), JsValue> {
        if self.skins.user.as_ref().map(SkinArchive::bytes) == bytes.as_deref() {
            return Ok(());
        }
        let mut user = bytes.map(SkinArchive::new);
        let map = self.skins.map.as_mut().filter(|_| self.skins.enabled);
        SessionSkins::load(&mut self.inner, user.as_mut(), map)?;
        self.skins.user = user;
        Ok(())
    }

    /// 切换谱面皮肤覆盖，未收到媒体包时只记录开关。
    #[wasm_bindgen(js_name = setBeatmapSkinOverride)]
    pub fn set_beatmap_skin_override(&mut self, enabled: bool) -> Result<(), JsValue> {
        if self.skins.enabled == enabled {
            return Ok(());
        }
        if self.skins.map.is_some() {
            let map = self.skins.map.as_mut().filter(|_| enabled);
            SessionSkins::load(&mut self.inner, self.skins.user.as_mut(), map)?;
        }
        self.skins.enabled = enabled;
        Ok(())
    }
}

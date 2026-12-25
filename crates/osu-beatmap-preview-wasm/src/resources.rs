//! 后台媒体分段准备，接入时才借用播放会话，允许解码期间退出或继续播放。

use super::*;
use osu_beatmap_preview_core::hitsound::SampleData;
use wasm_bindgen_futures::{future_to_promise, JsFuture};

#[wasm_bindgen]
pub struct PreparedResources {
    bytes: Vec<u8>,
    content: archive::ArchiveContent,
    music: Option<SampleData>,
    storyboard: Option<StoryboardBundle>,
    background: Option<ImageData>,
}

pub(super) async fn yield_task(callback: Option<&js_sys::Function>) -> Result<(), JsValue> {
    if let Some(callback) = callback {
        JsFuture::from(js_sys::Promise::resolve(
            &callback.call0(&JsValue::UNDEFINED)?,
        ))
        .await?;
    }
    Ok(())
}

pub(super) async fn decode_music(
    content: &mut archive::ArchiveContent,
    callback: Option<&js_sys::Function>,
) -> Result<Option<SampleData>, JsValue> {
    let Some(audio) = content.audio.take() else {
        return Ok(None);
    };
    let mut decoder = decode::StereoDecoder::new(audio, extension_of(&content.audio_name))?;
    if callback.is_none() {
        return Ok(Some(decoder.finish()?));
    }
    let mut start = wall_ms();
    while decoder.read_packet()? {
        if wall_ms() - start >= 10.0 {
            yield_task(callback).await?;
            start = wall_ms();
        }
    }
    Ok(Some(decoder.into_sample()?))
}

impl PreparedResources {
    fn new(
        bytes: Vec<u8>,
        content: archive::ArchiveContent,
        music: Option<SampleData>,
    ) -> Result<Self, JsValue> {
        let storyboard = build_storyboard(&content, &bytes)?;
        let background = content
            .background
            .as_deref()
            .and_then(decode::decode_background);
        Ok(Self {
            bytes,
            content,
            music,
            storyboard,
            background,
        })
    }
}

impl WebGpuSession {
    fn read_resources(
        &self,
        bytes: &[u8],
        bid: Option<String>,
    ) -> Result<archive::ArchiveContent, JsValue> {
        if self.inner.replay_timeline().is_some() {
            return Err(JsValue::from_str("回放资源必须在创建会话时按 MD5 校验"));
        }
        let selector = bid
            .as_deref()
            .and_then(|value| value.trim().parse::<u64>().ok())
            .filter(|value| *value > 0)
            .map(archive::DifficultySelector::ById)
            .unwrap_or_default();
        archive::read_input_with_osu(bytes, Some(&self.beatmap_bytes), &selector, true)
            .map_err(|error| JsValue::from_str(&error))
    }
}

#[wasm_bindgen]
impl WebGpuSession {
    /// 保留同步入口，供自行控制暂停和恢复的宿主使用。
    #[wasm_bindgen(js_name = loadResources)]
    pub fn load_resources(&mut self, bytes: Vec<u8>, bid: Option<String>) -> Result<(), JsValue> {
        let mut content = self.read_resources(&bytes, bid)?;
        let music = content
            .audio
            .take()
            .map(|audio| {
                decode::StereoDecoder::new(audio, extension_of(&content.audio_name))?.finish()
            })
            .transpose()?;
        self.apply_resources(PreparedResources::new(bytes, content, music)?)
    }

    /// Promise 只持有解包内容。跨 await 持有 &self 会阻止逐帧渲染和会话释放。
    #[wasm_bindgen(js_name = prepareResources)]
    pub fn prepare_resources(
        &self,
        bytes: Vec<u8>,
        bid: Option<String>,
        next_task: js_sys::Function,
    ) -> Result<js_sys::Promise, JsValue> {
        let mut content = self.read_resources(&bytes, bid)?;
        Ok(future_to_promise(async move {
            yield_task(Some(&next_task)).await?;
            let music = decode_music(&mut content, Some(&next_task)).await?;
            yield_task(Some(&next_task)).await?;
            let prepared = PreparedResources::new(bytes, content, music)?;
            // 图像解码和媒体提交之间再处理一次退出，避免为过期会话创建视频元素。
            yield_task(Some(&next_task)).await?;
            Ok(prepared.into())
        }))
    }

    #[wasm_bindgen(js_name = applyResources)]
    pub fn apply_resources(&mut self, prepared: PreparedResources) -> Result<(), JsValue> {
        let PreparedResources {
            bytes,
            content,
            music,
            storyboard,
            background,
        } = prepared;
        if self.inner.replay_timeline().is_some() || content.beatmap != self.beatmap_bytes {
            return Err(JsValue::from_str("媒体与当前谱面不匹配"));
        }
        let osz_bytes = (!is_plain_osu(&bytes)).then_some(bytes);
        let dim = self.inner.options().video_style.background_dim;
        let video_start_ms = self
            .inner
            .beatmap()
            .video
            .as_ref()
            .map_or(0, |video| video.start_ms);
        let mut video = content
            .video
            .and_then(|bytes| video::BackgroundVideo::open(bytes, video_start_ms, 1.0 - dim).ok());
        if let Some(video) = video.as_mut() {
            video.set_capture_limit(self.gpu.config.width, self.gpu.config.height);
        }

        self.skins.replace_map(&mut self.inner, osz_bytes)?;
        if let Some(source) = background.as_ref() {
            self.inner
                .set_background(decode::dim_background(source, dim))
                .map_err(js_error)?;
        }
        self.background_source = background;
        if let Some(video) = self.video.as_ref() {
            video.pause();
        }
        self.inner.clear_background_video();
        self.video_showing = false;
        self.video = video;
        self.inner.set_storyboard(storyboard);
        self.inner.set_music(music);
        self.custom_samples = content.samples;
        load_samples(
            &mut self.inner,
            &self.custom_samples,
            self.use_beatmap_samples,
        );
        // 已预读的静音 PCM 不能继续占用输出缓冲，按当前谱面位置开启新纪元。
        let now = wall_ms();
        let position = self.inner.clock_ms(now);
        self.inner.seek(now, position);
        Ok(())
    }
}

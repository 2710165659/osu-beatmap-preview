//! osu!mania MP4 渲染器：完整谱面连续播放（无四段预览）。
//! 在单列布局中复用共享动画层的 `ManiaVideoFrameRenderer`, 省略底部段落标签,
//! 全局右上角标签由 `video::save_mp4_streamed` 绘制。
//!
//! 时间范围由 `--time-points` 和 `--duration-time` 控制。

use std::path::Path;
use std::sync::Arc;

use crate::export::canvas::Img;
use crate::media::audio::AudioSourceJob;
use crate::media::{
    frame_time_ms, resolve_video_time_range, save_mp4_streamed, MediaBackground, MediaStoryboard,
};
use osu_beatmap_preview_core::hitsound::MusicRate;
use osu_beatmap_preview_core::model::mods::ModSettings;
use osu_beatmap_preview_core::model::Beatmap;
use osu_beatmap_preview_core::processing::timeline::TimeAxis;
use osu_beatmap_preview_core::processing::validation::TimePoint;
use osu_beatmap_preview_core::skin::Skin;
use osu_beatmap_preview_core::support::error::Result;
use osu_beatmap_preview_core::support::timeout::RequestDeadline;

use super::animation::ManiaVideoFrameRenderer;
use super::mania_objects;

#[allow(clippy::too_many_arguments)]
pub(crate) fn render_mania_video(
    beatmap: &Beatmap,
    mods: Option<&ModSettings>,
    start_time: Option<TimePoint>,
    duration_time: Option<f64>,
    output_path: &Path,
    background: MediaBackground,
    storyboard: Option<MediaStoryboard>,
    audio_job: AudioSourceJob,
    time_axis: TimeAxis,
    fps: Option<u32>,
    deadline: &RequestDeadline,
    skin: Option<Arc<Skin>>,
) -> Result<()> {
    deadline.check()?;
    let renderer = ManiaVideoFrameRenderer::new(
        beatmap,
        mods,
        skin,
        background.needs_playfield_base(storyboard.as_ref()),
    )?;
    let original_objects = mania_objects(beatmap);
    let speed = mods.map_or(1.0, |m| m.speed_multiplier);
    // 音乐在输出域的重采样/时间伸缩倍率：DT/HT 保调，NC/DC 固定 1.5 / 0.75 音高。
    let music = MusicRate::output_domain(speed, mods.map_or(1.0, ModSettings::music_pitch));
    let nightcore = mods.is_some_and(|m| m.nightcore);
    let first = original_objects
        .iter()
        .map(|h| h.start_time)
        .min()
        .unwrap_or(0);
    let last = original_objects
        .iter()
        .map(|h| h.end_time)
        .max()
        .unwrap_or(0);
    let range = resolve_video_time_range(beatmap, first, last, start_time, duration_time, speed)?;
    let (start, end) = (range.start, range.end);
    let total_ms = end - start;
    let fps = fps.unwrap_or_else(|| crate::config::current().render.mania.mp4.style.FPS as u32);
    let frame_count = ((total_ms as f64 * fps as f64 / (1000.0 * speed)).round() as usize).max(1);

    let render = move |frame_index: usize| -> Result<(Img, i64)> {
        let snapshot_time = frame_time_ms(start, frame_index, speed, fps);
        Ok((renderer.render_frame(snapshot_time), snapshot_time))
    };

    save_mp4_streamed(
        frame_count,
        start,
        last,
        speed,
        music,
        nightcore,
        render,
        output_path,
        fps,
        audio_job,
        beatmap.clone(),
        background,
        storyboard,
        time_axis,
        deadline,
        crate::export::geometry::GameMode::Mania,
        crate::media::FrameComposition::Canvas,
    )
}

//! osu!taiko MP4 渲染器：完整谱面连续播放。
//! 复用共享动画层的行背景和音符绘制，并使用单行布局；省略每段底部标签，
//! 全局右上角标签由 `video::save_mp4_streamed` 绘制。
//!
//! 时间范围由 `--time-points` 和 `--duration-time` 控制。

use osu_beatmap_preview_core::render::cpu::modes::taiko::constants as taiko_constants;
use osu_beatmap_preview_core::render::shared::taiko::beat::BeatTimeline;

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
use osu_beatmap_preview_core::support::error::{PreviewError, Result};
use osu_beatmap_preview_core::support::timeout::RequestDeadline;
use std::cell::RefCell;
use std::path::Path;

use super::animation_render::{
    build_multiplier_points, build_video_animation_layout, compute_time_range,
    draw_hit_objects_with_skin, draw_row_background_with_skin, prepare_hit_objects_with_mods,
    prepare_measure_lines, taiko_flashlight, taiko_visibility_timeline, AnimationLayout,
    MultiplierLookup,
};
use super::notes::RenderCache;
use super::timing::*;

#[allow(clippy::too_many_arguments)]
pub(crate) fn render_taiko_video(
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
    skin: Option<std::sync::Arc<osu_beatmap_preview_core::skin::Skin>>,
) -> Result<()> {
    deadline.check()?;
    let hit_objects = apply_taiko_object_mods(taiko_hit_objects(beatmap), mods);
    if hit_objects.is_empty() {
        return Err(PreviewError::render("taiko beatmap has no hit objects"));
    }

    let speed = mods.map(|m| m.speed_multiplier).unwrap_or(1.0);
    // 音乐在输出域的重采样/时间伸缩倍率：DT/HT 保调，NC/DC 固定 1.5 / 0.75 音高。
    let music = MusicRate::output_domain(speed, mods.map_or(1.0, ModSettings::music_pitch));
    let nightcore = mods.is_some_and(|m| m.nightcore);
    let first = hit_objects.iter().map(|h| h.start_time).min().unwrap_or(0);
    let last = hit_objects.iter().map(|h| h.end_time).max().unwrap_or(0);
    let range = resolve_video_time_range(beatmap, first, last, start_time, duration_time, speed)?;
    let (start, end) = (range.start, range.end);
    let total_ms = end - start;
    let fps = fps.unwrap_or_else(|| crate::config::current().render.taiko.mp4.style.FPS as u32);
    let frame_count = ((total_ms as f64 * fps as f64 / (1000.0 * speed)).round() as usize).max(1);

    let slider_multiplier = effective_slider_multiplier(beatmap, mods)?;
    let timing_points = effective_timing_points(beatmap, mods);
    let multiplier_lookup = MultiplierLookup {
        points: build_multiplier_points(&timing_points, slider_multiplier),
    };
    let slider_tick_rate = beatmap.difficulty.get_f64_or("SliderTickRate", 1.0);
    let prepared_hit_objects = prepare_hit_objects_with_mods(
        &hit_objects,
        &multiplier_lookup,
        &timing_points,
        slider_tick_rate,
        effective_overall_difficulty(beatmap, mods),
        mods,
    );
    let flashlight = mods.is_some_and(|mods| mods.flashlight);
    let timeline = taiko_visibility_timeline(&hit_objects, &beatmap.break_periods);
    let beats = BeatTimeline::new(&beatmap.timing_points);
    let prepared_measure_lines = prepare_measure_lines(
        &hit_objects,
        &timing_points,
        &multiplier_lookup,
        crate::config::current()
            .render
            .taiko
            .mp4
            .style
            .SHOW_MEASURE_LINES,
    );
    // 播放倍率已由 snapshot_time 推进，不能再次缩放滚动窗口。
    let time_range = compute_time_range();
    let layout = build_video_layout(time_range);
    let autoplay = osu_beatmap_preview_core::render::cpu::modes::taiko::autoplay::Autoplay::new(
        &prepared_hit_objects,
        &layout,
    );

    let static_bg = {
        // 背景图在最终视频画布上统一处理；这里仅绘制 Taiko 自身的轨道面板。
        // 物件层与视频画布同尺寸，底色只填内容带，补边仍由画布底色决定。
        // 玩法层之下还有内容要透出（背景素材或故事板的 underlay）时不填底色，
        // 否则会把它们整块盖住。
        let mut bg = Img::new(
            layout.image_width as u32,
            layout.image_height as u32,
            [0, 0, 0, 0],
        );
        if background.needs_playfield_base(storyboard.as_ref()) {
            let content = layout.content;
            bg.fill_rect_size(
                content.x,
                content.y,
                content.width,
                content.height,
                taiko_constants::mp4::style::IMAGE_BACKGROUND,
            );
        }
        draw_row_background_with_skin(&mut bg, &layout, 0, skin.as_deref());
        bg
    };

    // 每线程独立渲染缓存，避免并行 draw_hit_objects 调用在同一 Mutex 后串行化；
    // 视频帧数远多于 GIF。
    thread_local! {
        static TAIKO_VIDEO_CACHE: RefCell<RenderCache> = RefCell::new(RenderCache::default());
    }

    let render = move |frame_index: usize| -> Result<(Img, i64)> {
        let snapshot_time = frame_time_ms(start, frame_index, speed, fps);
        let mut canvas = static_bg.clone();
        TAIKO_VIDEO_CACHE.with(|cache| {
            let effects = autoplay.frame(&beats, &timeline, snapshot_time);
            draw_hit_objects_with_skin(
                &mut canvas,
                &prepared_hit_objects,
                &prepared_measure_lines,
                &layout,
                0,
                effects,
                &mut cache.borrow_mut(),
                skin.as_ref(),
            );
            autoplay.draw_with_skin(
                &mut canvas,
                &layout,
                0,
                effects,
                &mut cache.borrow_mut(),
                skin.as_ref(),
            );
        });
        if flashlight {
            taiko_flashlight(&timeline, snapshot_time, &layout, 0).apply(
                &mut canvas,
                crate::export::geometry::PixelRect {
                    x: 0,
                    y: 0,
                    width: layout.image_width,
                    height: layout.image_height,
                },
            );
        }
        Ok((canvas, snapshot_time))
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
        crate::export::geometry::GameMode::Taiko,
        crate::media::FrameComposition::Canvas,
    )
}

/// MP4 的单行布局：帧尺寸为视频画布（物件只在视频边界被裁），轨道位置与游戏一致
///（无四行堆叠、无行间距、无底部标签条）。
fn build_video_layout(time_range: f64) -> AnimationLayout {
    build_video_animation_layout(time_range, crate::export::geometry::OutputFormat::Mp4)
}

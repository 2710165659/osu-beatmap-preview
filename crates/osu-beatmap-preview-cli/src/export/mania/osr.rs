//! Mania 回放导出：PNG 使用静态时间轴，GIF 与 MP4 共用实时预览绘制计划。
mod gif;
pub(crate) use gif::render_gif;

use crate::{
    application::output_plan::RenderPlan,
    export::{
        canvas::Img,
        replay::{font, time_plan},
    },
    media::{self, audio::AudioSourceJob, MediaBackground, MediaStoryboard},
};
use osu_beatmap_preview_core::{
    gameplay::timeline::GameplayTimeline, hitsound::MusicRate, processing::timeline::TimeAxis,
    render::shared::mania::replay::ReplayRenderPlan, replay::preparation::mania::PreparedMania,
    support::timeout::RequestDeadline, Result,
};
use std::{path::Path, sync::Arc};

pub(crate) fn render_png(
    prepared: &PreparedMania,
    gameplay: &GameplayTimeline,
    plan: &RenderPlan,
    path: &Path,
    deadline: &RequestDeadline,
    skin: Option<&osu_beatmap_preview_core::skin::Skin>,
) -> Result<()> {
    let time_axis = TimeAxis::new(prepared.objects[0].start_time);
    let times = crate::application::legacy::resolve_time_points(
        &prepared.beatmap,
        time_axis,
        &plan.time_points,
    )?;
    let segment = match (times.as_deref(), plan.duration_seconds) {
        (Some([start, ..]), Some(duration)) => {
            Some(crate::export::segment::PngSegment::new(*start, duration)?)
        }
        _ => None,
    };
    super::png::render_replay_grid(prepared, gameplay, path, segment, deadline, skin)?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn render(
    prepared: Arc<PreparedMania>,
    gameplay: Arc<GameplayTimeline>,
    plan: &RenderPlan,
    path: &Path,
    background: MediaBackground,
    storyboard: Option<MediaStoryboard>,
    audio: AudioSourceJob,
    deadline: &RequestDeadline,
    skin: Option<Arc<osu_beatmap_preview_core::skin::Skin>>,
) -> Result<()> {
    let beatmap = &prepared.beatmap;
    let first = prepared.objects[0].start_time;
    let last = prepared.last_end.max(gameplay.settlement_time).ceil() as i64;
    let schedule = time_plan::build(plan, beatmap, first, last)?;
    let renderer = ReplayRenderPlan::new_with_skin(
        Arc::clone(&prepared),
        Arc::clone(&gameplay),
        font::load()?,
        None,
        skin.as_deref(),
    )?;
    let mut blank = Img::new(
        renderer.layout.image_width as u32,
        renderer.layout.image_height as u32,
        [0; 4],
    );
    if background.needs_playfield_base(storyboard.as_ref()) {
        let rect = renderer.layout.content;
        blank.fill_rect_size(rect.x,rect.y,rect.width,rect.height,osu_beatmap_preview_core::render::cpu::modes::mania::constants::mp4::style::IMAGE_BACKGROUND);
    }
    let draw = |index: usize| {
        let time = schedule.times[index];
        let mut image = blank.clone();
        renderer.draw_frame_with_skin(&mut image, time, skin.as_ref());
        Ok((image, time))
    };
    let overlay =
        |image: &mut Img, time| renderer.draw_overlay_with_skin(image, time, skin.as_ref());
    media::save_mp4_streamed(
        schedule.times.len(),
        schedule.start,
        last,
        prepared.mods.settings.speed_multiplier,
        MusicRate::output_domain(
            prepared.mods.settings.speed_multiplier,
            prepared.mods.music_pitch(),
        ),
        prepared.mods.settings.nightcore,
        draw,
        path,
        schedule.fps,
        audio,
        beatmap.clone(),
        background,
        storyboard,
        TimeAxis::new(first),
        deadline,
        crate::export::geometry::GameMode::Mania,
        media::FrameComposition::ReplayCanvas(&overlay),
    )
}

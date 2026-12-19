use crate::application::artifact::ArtifactName;
use crate::application::output_plan::{OutputFormat, RenderPlan};
use crate::application::request::ValidatedRequest;
use crate::application::source_osu;
use crate::cache;
use crate::export::segment::PngSegment;
use crate::logging::{self, CacheKind, SummaryRecord};
use crate::media::audio::{AudioSourceJob, AudioSourceRequest, OszLocation};
use crate::media::{MediaBackground, MediaStoryboard};
use osu_beatmap_preview_core::model::mods::ModSettings;
use osu_beatmap_preview_core::model::{Beatmap, HitObjects};
use osu_beatmap_preview_core::processing::timeline::{GifRenderOptions, TimeAxis};
use osu_beatmap_preview_core::processing::validation::TimePoint;
use osu_beatmap_preview_core::skin::Skin;
use osu_beatmap_preview_core::support::error::{PreviewError, Result};
use osu_beatmap_preview_core::support::timeout::RequestDeadline;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub(crate) fn generate_preview(request: ValidatedRequest) -> Result<Value> {
    let started = Instant::now();
    let bid = request.source.bid.clone();
    // 本地输入的 bid 可以为空：有效 ID 要等谱面解析后才知道，
    // 之前的事件先按上下文里的值（或 '-'）记录。
    if !bid.is_empty() {
        logging::set_bid(&bid);
    }
    let deadline = initial_deadline(
        started,
        request.output.format.as_deref(),
        request.ruleset.convert.as_deref(),
    );
    let mut rec = SummaryRecord {
        bid: bid.clone(),
        fmt: request.output.format.clone(),
        convert: request.ruleset.convert.clone(),
        time_points: (!request.view.time_points.is_empty()).then(|| {
            request
                .view
                .time_points
                .iter()
                .map(format_time_point)
                .collect()
        }),
        duration_time: request.view.duration_seconds,
        no_cache: request.execution.no_cache,
        ..SummaryRecord::default()
    };
    let result = match generate_preview_inner(request, started, deadline, &mut rec) {
        Ok(value) => {
            rec.duration_ms = started.elapsed().as_secs_f64() * 1000.0;
            if rec.status.is_empty() {
                rec.status = "success".to_string();
            }
            logging::write_summary(&rec);
            Ok(value)
        }
        Err(error) => {
            rec.duration_ms = started.elapsed().as_secs_f64() * 1000.0;
            rec.status = "error".to_string();
            rec.error = Some(error.to_string());
            rec.error_kind = Some(format!("{:?}", error.kind()).to_lowercase());
            logging::event("render", "error", None, &error.to_string());
            logging::write_summary(&rec);
            Err(error)
        }
    };
    result
}

fn generate_preview_inner(
    mut request: ValidatedRequest,
    request_started: Instant,
    mut deadline: RequestDeadline,
    rec: &mut SummaryRecord,
) -> Result<Value> {
    deadline.check()?;
    let runtime_config = crate::config::current();
    let cache_root = crate::config::resolve_path(runtime_config.paths.CACHE_DIR.as_str());
    let output_root = crate::config::output_directory(request.output.output_dir.as_deref())
        .map_err(PreviewError::new)?;
    // ── .osu 获取与解析：本地文件或按 bid 下载 ──
    let t0 = Instant::now();
    let acquired = acquire_osu(&request, &cache_root, &deadline)?;
    deadline.check()?;
    rec.download_osu_ms = Some(t0.elapsed().as_secs_f64() * 1000.0);
    rec.osu_bytes = Some(acquired.bytes.len() as u64);
    let beatmap_path = acquired.path;

    let t1 = Instant::now();
    let mut beatmap =
        osu_beatmap_preview_core::parse_beatmap_bytes(&acquired.bytes).map_err(|error| {
            PreviewError::parse(format!(
                "failed to parse {}: {error}",
                beatmap_path.display()
            ))
        })?;
    let parse_ms = t1.elapsed().as_secs_f64() * 1000.0;
    rec.parse_ms = Some(parse_ms);
    // 产物、缓存与日志统一用有效 ID：无有效 BeatmapID 的本地谱面按文件名回退。
    let bid = source_osu::effective_id(&request.source.bid, &beatmap, &beatmap_path);
    logging::set_bid(&bid);
    rec.bid = bid.clone();
    request.source.bid = bid.clone();
    logging::event(
        "parse",
        "done",
        Some(&bid),
        &format!(
            "mode={} objects={} in {parse_ms:.1} ms",
            beatmap.mode(),
            beatmap.hit_objects.len()
        ),
    );

    // MP4 的音源来自谱面包。本地 .osz 自带全部资源，不需要也不能联网解析谱面集 ID；
    // 在线模式的 .osu 缺少 BeatmapSetID 时才走重定向解析。
    if request.output.format.as_deref() == Some("mp4")
        && acquired.osz_path.is_none()
        && beatmap.beatmap_set_id().is_none()
    {
        let set_id = crate::download::resolve_beatmap_set_id(&bid, &deadline)?;
        beatmap.metadata.insert("BeatmapSetID", set_id.to_string());
    }
    fill_beatmap_info(&beatmap, rec);

    let mut target_mode = beatmap.mode();
    let mut convert_used = false;
    if let Some(convert_name) = request.ruleset.convert.as_deref() {
        let mode = resolve_convert_target(&beatmap, convert_name)?;
        if mode != beatmap.mode() {
            target_mode = mode;
            convert_used = true;
            rec.convert = Some(convert_name.to_string());
        }
    }
    rec.target_mode = Some(target_mode);

    let is_online = request.source.osu_file.is_none() && acquired.osz_path.is_none();
    let skin_options = request.skin.clone();
    let mut plan = RenderPlan::build(request, target_mode, convert_used)?;
    let fmt = plan.format.as_str();
    deadline = deadline_for_format(request_started, fmt);
    deadline.check()?;
    rec.fmt = Some(fmt.to_string());
    rec.mods = plan.mods.as_ref().map(|mods| mods.tokens.join(","));

    let mode_name = match target_mode {
        0 => "standard",
        1 => "taiko",
        2 => "catch",
        3 => "mania",
        _ => "unknown",
    };

    let renderer: &dyn ModeRenderer = match target_mode {
        0 => &StandardRenderer,
        1 => &TaikoRenderer,
        2 => &CatchRenderer,
        3 => &ManiaRenderer,
        _ => {
            return Err(PreviewError::new(format!(
                "unsupported beatmap mode: {target_mode}"
            )))
        }
    };
    beatmap = osu_beatmap_preview_core::config::with_config(crate::config::core_config(), || {
        prepare_beatmap(renderer, beatmap, &plan, &deadline)
    })?;
    super::selection::select(&beatmap, &mut plan)?;
    rec.selected_times_ms = plan.selected_times.clone();
    deadline.check()?;

    let artifact_name = ArtifactName::from_plan(&plan);
    let output_path = output_root.join(artifact_name.as_str());

    let mut osz_path = acquired.osz_path.clone();
    if skin_options.beatmap_override && is_online {
        if beatmap.beatmap_set_id().is_none() {
            let set_id = crate::download::resolve_beatmap_set_id(&bid, &deadline)?;
            beatmap.metadata.insert("BeatmapSetID", set_id.to_string());
        }
        let set_id = beatmap.beatmap_set_id().ok_or_else(|| {
            PreviewError::parse("missing or invalid BeatmapSetID required for --beatmap-skin")
        })?;
        let with_video = fmt == "mp4"
            && crate::media::video_style(super::skin::mode_from_id(target_mode))
                .enable_background_video;
        let (path, _) = OszLocation::Download { set_id }.materialize(
            &bid,
            &cache_root.join("osz-download-cache"),
            plan.no_cache,
            &deadline,
            with_video,
        )?;
        osz_path = Some(path);
    }

    // ── 图像缓存检查 ──
    // 双文件或本地皮肤归档输入时, 任一来源更新后都必须重新渲染.
    let skin_source = super::skin::skin_cache_source_path(&skin_options);
    let mut cache_sources = vec![beatmap_path.as_path()];
    if let Some(path) = osz_path.as_deref() {
        if path != beatmap_path {
            cache_sources.push(path);
        }
    }
    if let Some(path) = skin_source.as_deref() {
        cache_sources.push(path);
    }
    let no_output_cache = plan.no_cache || super::skin::disables_output_cache(&skin_options);
    let cached = if cache_sources.len() > 1 {
        cache::output_cache_hit_for_sources(&output_path, &cache_sources, fmt, no_output_cache)
    } else {
        cache::output_cache_hit(
            &output_path,
            &beatmap_path,
            fmt,
            target_mode,
            no_output_cache,
        )
    };
    if let Some(cached_path) = cached {
        deadline.check()?;
        rec.status = "cache-hit".to_string();
        logging::record_cache(CacheKind::Output, "hit");
        if let Ok(meta) = cached_path.metadata() {
            logging::record_output_bytes(meta.len());
        }
        logging::event(
            "output-cache-hit",
            "done",
            Some(&bid),
            &format!("serving cached output: {}", cached_path.display()),
        );
        let abs = cached_path.canonicalize().unwrap_or(cached_path.clone());
        let abs_str = cache::clean_windows_path(&abs.to_string_lossy());
        return Ok(json!({
            "status": "success",
            "msg": format!("preview generated successfully for bid {bid}"),
            "preview-img": abs_str,
            "beatmap-info": {
                "meta-data": cache::format_section_keys(&beatmap.metadata),
                "difficulty": cache::format_section_keys(&beatmap.difficulty),
            },
        }));
    }
    logging::record_cache(CacheKind::Output, "miss");

    let audio_job = if fmt == "mp4" {
        // 音频、背景与打击音的谱面包来源：本地 .osz 直接读，在线模式按谱面集 ID 取缓存。
        let osz = match &osz_path {
            Some(path) => OszLocation::Local(path.clone()),
            None => OszLocation::Download {
                set_id: beatmap.beatmap_set_id().ok_or_else(|| {
                    PreviewError::parse("missing or invalid BeatmapSetID required for MP4 audio")
                })?,
            },
        };
        Some(AudioSourceJob::start(AudioSourceRequest {
            request_bid: &bid,
            beatmap: beatmap.clone(),
            osu_text: &String::from_utf8_lossy(&acquired.bytes),
            osz,
            cache_dir: cache_root.join("osz-download-cache"),
            no_cache: plan.no_cache,
            deadline: deadline.clone(),
            mode: match target_mode {
                0 => crate::export::geometry::GameMode::Standard,
                1 => crate::export::geometry::GameMode::Taiko,
                2 => crate::export::geometry::GameMode::Catch,
                3 => crate::export::geometry::GameMode::Mania,
                _ => unreachable!("target mode was validated above"),
            },
        })?)
    } else {
        None
    };

    let t_render = Instant::now();
    logging::event(
        "render",
        "start",
        Some(&bid),
        &format!(
            "fmt={fmt} target={mode_name} output={}",
            output_path.display()
        ),
    );
    let skin = super::skin::load_skin_for_request(
        &skin_options,
        osz_path.as_deref(),
        super::skin::mode_from_id(target_mode),
        super::skin::mania_keys(&beatmap, target_mode),
    )?;
    // 原子写入保证失败的渲染不会触碰最终路径，因此已有的有效缓存仍会保留；
    // 临时文件（若存在）由写入器负责清理。
    let preview_path = render_preview_for_mode(
        renderer,
        beatmap.clone(),
        &plan,
        &output_path,
        audio_job,
        skin,
        &deadline,
    )?;
    deadline.check()?;
    rec.render_ms = Some(t_render.elapsed().as_secs_f64() * 1000.0);
    if let Ok(meta) = preview_path.metadata() {
        logging::record_output_bytes(meta.len());
    }
    logging::event(
        "render",
        "done",
        Some(&bid),
        &format!(
            "fmt={fmt} finished in {:.1}s",
            rec.render_ms.unwrap_or(0.0) / 1000.0
        ),
    );

    let abs = preview_path.canonicalize().unwrap_or(preview_path.clone());
    let abs_str = cache::clean_windows_path(&abs.to_string_lossy());

    Ok(json!({
        "status": "success",
        "msg": format!("preview generated successfully for bid {bid}"),
        "preview-img": abs_str,
        "beatmap-info": {
            "meta-data": cache::format_section_keys(&beatmap.metadata),
            "difficulty": cache::format_section_keys(&beatmap.difficulty),
        },
    }))
}

/// 把解析出的谱面信息填充进汇总记录。
pub(super) fn fill_beatmap_info(beatmap: &Beatmap, rec: &mut SummaryRecord) {
    rec.mode = Some(beatmap.mode());
    rec.format_version = Some(beatmap.format_version());
    rec.set_id = beatmap.beatmap_set_id();
    rec.title = beatmap.metadata.get("Title").map(str::to_string);
    rec.artist = beatmap.metadata.get("Artist").map(str::to_string);
    rec.version = beatmap.metadata.get("Version").map(str::to_string);
    rec.hit_object_count = Some(beatmap.hit_objects.len());
    rec.chart_duration_ms =
        object_time_bounds(&beatmap.hit_objects).map(|(first, last)| (last - first).max(0));
    rec.bpm = main_bpm(beatmap);
    rec.ar = beatmap.difficulty.get_f64("ApproachRate");
    rec.cs = beatmap.difficulty.get_f64("CircleSize");
    rec.hp = beatmap.difficulty.get_f64("HPDrainRate");
    rec.od = beatmap.difficulty.get_f64("OverallDifficulty");
}

/// 谱面首尾音符的 (开始时间, 结束时间)，用于计算谱面时长。
pub(crate) fn object_time_bounds(hit_objects: &HitObjects) -> Option<(i64, i64)> {
    let mut first = i64::MAX;
    let mut last = i64::MIN;
    let mut any = false;
    match hit_objects {
        HitObjects::Standard(objects) => {
            for o in objects {
                any = true;
                first = first.min(o.start_time);
                last = last.max(o.end_time);
            }
        }
        HitObjects::Taiko(objects) => {
            for o in objects {
                any = true;
                first = first.min(o.start_time);
                last = last.max(o.end_time);
            }
        }
        HitObjects::Catch(objects) => {
            for o in objects {
                any = true;
                first = first.min(o.start_time);
                last = last.max(o.end_time);
            }
        }
        HitObjects::Mania(objects) => {
            for o in objects {
                any = true;
                first = first.min(o.start_time);
                last = last.max(o.end_time);
            }
        }
    }
    any.then_some((first, last))
}

fn object_time_axis(hit_objects: &HitObjects) -> Option<(TimeAxis, i64, i64)> {
    object_time_bounds(hit_objects).map(|(first, last)| (TimeAxis::new(first), first, last))
}

/// 谱面主 BPM（第一个未继承 timing point），保留两位小数。
fn main_bpm(beatmap: &Beatmap) -> Option<f64> {
    beatmap
        .timing_points
        .iter()
        .find(|t| t.uninherited && t.beat_length > 0.0)
        .map(|t| (60000.0 / t.beat_length * 100.0).round() / 100.0)
}

// ── 模式渲染器 trait ──

/// CPU 模式渲染器的统一输入，避免把请求字段逐层展开成函数参数。
struct ModeRenderInput<'a> {
    beatmap: &'a Beatmap,
    plan: &'a RenderPlan,
    output_path: &'a Path,
    time_axis: TimeAxis,
    absolute_time_points: Option<Vec<i64>>,
    /// Taiko/Catch/Mania PNG 的区间段（`--time-points` + `--duration-time`）；
    /// 其余输出格式与整谱 PNG 为 `None`。
    png_segment: Option<PngSegment>,
    skin: Option<&'a Arc<Skin>>,
    deadline: &'a RequestDeadline,
}

trait ModeRenderer {
    /// 将 GIF 动画渲染到 `output_path`，并返回输出路径。
    fn render_gif(&self, input: ModeRenderInput<'_>, options: GifRenderOptions) -> Result<PathBuf>;

    /// 将静态 PNG 渲染到 `output_path`，并返回输出路径。
    fn render_png(&self, input: ModeRenderInput<'_>) -> Result<PathBuf>;

    fn render_video(
        &self,
        input: ModeRenderInput<'_>,
        background: MediaBackground,
        storyboard: Option<MediaStoryboard>,
        audio_job: AudioSourceJob,
    ) -> Result<PathBuf>;

    /// 在渲染前按需转换谱面。默认行为是克隆谱面（不转换）。
    fn convert(
        &self,
        beatmap: &Beatmap,
        _target_mode: i32,
        _mods: Option<&ModSettings>,
    ) -> Result<Beatmap> {
        Ok(beatmap.clone())
    }

    /// 校验谱面是否包含音符对象。默认实现接受任意谱面。
    fn validate(&self, _beatmap: &Beatmap) -> Result<()> {
        Ok(())
    }
}

// ── 模式实现 ──

struct StandardRenderer;
impl ModeRenderer for StandardRenderer {
    fn validate(&self, beatmap: &Beatmap) -> Result<()> {
        if !matches!(&beatmap.hit_objects, HitObjects::Standard(v) if !v.is_empty()) {
            return Err(PreviewError::render("standard beatmap has no hit objects"));
        }
        Ok(())
    }

    fn render_gif(&self, input: ModeRenderInput<'_>, options: GifRenderOptions) -> Result<PathBuf> {
        crate::export::standard::render_standard_gif(
            input.beatmap,
            input.plan.mods.as_ref(),
            options,
            input.output_path,
            input.plan.fps,
            input.deadline,
            input.skin.cloned(),
        )?;
        Ok(input.output_path.to_path_buf())
    }

    fn render_png(&self, input: ModeRenderInput<'_>) -> Result<PathBuf> {
        let image = crate::export::standard::render_standard_png(
            input.beatmap,
            input.plan.mods.as_ref(),
            input.time_axis,
            match &input.plan.selected_times {
                Some(times) => {
                    osu_beatmap_preview_core::processing::timeline::PreviewTimeSelection::Resolved(
                        times.clone(),
                    )
                }
                None => {
                    osu_beatmap_preview_core::processing::timeline::PreviewTimeSelection::Requested(
                        input.absolute_time_points,
                    )
                }
            },
            input.deadline,
            input.skin.cloned(),
        )?;
        crate::media::image::save_png(&image, input.output_path, input.deadline)?;
        Ok(input.output_path.to_path_buf())
    }

    fn render_video(
        &self,
        input: ModeRenderInput<'_>,
        background: MediaBackground,
        storyboard: Option<MediaStoryboard>,
        audio_job: AudioSourceJob,
    ) -> Result<PathBuf> {
        crate::export::standard::render_standard_video(
            input.beatmap,
            input.plan.mods.as_ref(),
            input.plan.time_points.first().copied(),
            input.plan.duration_seconds,
            input.output_path,
            background,
            storyboard,
            audio_job,
            input.time_axis,
            input.plan.fps,
            input.deadline,
            input.skin.cloned(),
        )?;
        Ok(input.output_path.to_path_buf())
    }
}

struct TaikoRenderer;
impl ModeRenderer for TaikoRenderer {
    fn convert(
        &self,
        beatmap: &Beatmap,
        target_mode: i32,
        mods: Option<&ModSettings>,
    ) -> Result<Beatmap> {
        convert_if_needed(beatmap, 1, target_mode, mods)
    }

    fn render_gif(&self, input: ModeRenderInput<'_>, options: GifRenderOptions) -> Result<PathBuf> {
        crate::export::taiko::render_taiko_gif(
            input.beatmap,
            input.plan.mods.as_ref(),
            options,
            input.output_path,
            input.plan.fps,
            input.deadline,
            input.skin.cloned(),
        )?;
        Ok(input.output_path.to_path_buf())
    }

    fn render_png(&self, input: ModeRenderInput<'_>) -> Result<PathBuf> {
        crate::export::taiko::render_taiko_grid(
            input.beatmap,
            input.output_path,
            input.plan.mods.as_ref(),
            input.time_axis,
            input.png_segment,
            input.deadline,
            input.skin.map(Arc::as_ref),
        )
    }

    fn render_video(
        &self,
        input: ModeRenderInput<'_>,
        background: MediaBackground,
        storyboard: Option<MediaStoryboard>,
        audio_job: AudioSourceJob,
    ) -> Result<PathBuf> {
        crate::export::taiko::render_taiko_video(
            input.beatmap,
            input.plan.mods.as_ref(),
            input.plan.time_points.first().copied(),
            input.plan.duration_seconds,
            input.output_path,
            background,
            storyboard,
            audio_job,
            input.time_axis,
            input.plan.fps,
            input.deadline,
            input.skin.cloned(),
        )?;
        Ok(input.output_path.to_path_buf())
    }
}

struct CatchRenderer;
impl ModeRenderer for CatchRenderer {
    fn convert(
        &self,
        beatmap: &Beatmap,
        target_mode: i32,
        mods: Option<&ModSettings>,
    ) -> Result<Beatmap> {
        convert_if_needed(beatmap, 2, target_mode, mods)
    }

    fn render_gif(&self, input: ModeRenderInput<'_>, options: GifRenderOptions) -> Result<PathBuf> {
        crate::export::catch::render_catch_gif(
            input.beatmap,
            input.plan.mods.as_ref(),
            options,
            input.output_path,
            input.plan.fps,
            input.deadline,
            input.skin.cloned(),
        )?;
        Ok(input.output_path.to_path_buf())
    }

    fn render_png(&self, input: ModeRenderInput<'_>) -> Result<PathBuf> {
        crate::export::catch::render_catch_grid(
            input.beatmap,
            input.output_path,
            input.plan.mods.as_ref(),
            input.time_axis,
            input.png_segment,
            input.deadline,
            input.skin.map(Arc::as_ref),
        )
    }

    fn render_video(
        &self,
        input: ModeRenderInput<'_>,
        background: MediaBackground,
        storyboard: Option<MediaStoryboard>,
        audio_job: AudioSourceJob,
    ) -> Result<PathBuf> {
        crate::export::catch::render_catch_video(
            input.beatmap,
            input.plan.mods.as_ref(),
            input.plan.time_points.first().copied(),
            input.plan.duration_seconds,
            input.output_path,
            background,
            storyboard,
            audio_job,
            input.time_axis,
            input.plan.fps,
            input.deadline,
            input.skin.cloned(),
        )?;
        Ok(input.output_path.to_path_buf())
    }
}

struct ManiaRenderer;
impl ModeRenderer for ManiaRenderer {
    fn convert(
        &self,
        beatmap: &Beatmap,
        target_mode: i32,
        mods: Option<&ModSettings>,
    ) -> Result<Beatmap> {
        convert_if_needed(beatmap, 3, target_mode, mods)
    }

    fn render_gif(&self, input: ModeRenderInput<'_>, options: GifRenderOptions) -> Result<PathBuf> {
        crate::export::mania::render_mania_gif(
            input.beatmap,
            input.plan.mods.as_ref(),
            options,
            input.output_path,
            input.plan.fps,
            input.deadline,
            input.skin.cloned(),
        )?;
        Ok(input.output_path.to_path_buf())
    }

    fn render_png(&self, input: ModeRenderInput<'_>) -> Result<PathBuf> {
        crate::export::mania::render_mania_grid(
            input.beatmap,
            input.output_path,
            input.plan.mods.as_ref(),
            input.time_axis,
            input.png_segment,
            input.deadline,
            input.skin.map(Arc::as_ref),
        )
    }

    fn render_video(
        &self,
        input: ModeRenderInput<'_>,
        background: MediaBackground,
        storyboard: Option<MediaStoryboard>,
        audio_job: AudioSourceJob,
    ) -> Result<PathBuf> {
        crate::export::mania::render_mania_video(
            input.beatmap,
            input.plan.mods.as_ref(),
            input.plan.time_points.first().copied(),
            input.plan.duration_seconds,
            input.output_path,
            background,
            storyboard,
            audio_job,
            input.time_axis,
            input.plan.fps,
            input.deadline,
            input.skin.cloned(),
        )?;
        Ok(input.output_path.to_path_buf())
    }
}

// ── 转换辅助函数 ──

pub(crate) fn resolve_convert_target(beatmap: &Beatmap, name: &str) -> Result<i32> {
    let key = name.to_lowercase();
    let key = key.trim();
    let target = match key {
        "taiko" => 1,
        "ctb" | "catch" => 2,
        "mania" => 3,
        "standard" | "std" => 0,
        _ => {
            return Err(PreviewError::new(format!(
                "unknown convert target: '{name}', expected one of ['catch', 'ctb', 'mania', 'taiko', 'standard']"
            )))
        }
    };

    if target == beatmap.mode() {
        return Ok(target);
    }

    if beatmap.mode() != 0 {
        return Err(PreviewError::new(format!(
            "mode conversion (--convert) is only supported for osu!standard beatmaps, \
             current mode is {}",
            beatmap.mode()
        )));
    }

    Ok(target)
}

type ConvertFn = fn(&Beatmap, i32, Option<&ModSettings>) -> Result<Beatmap>;

static CONVERTERS: &[(i32, ConvertFn)] = &[
    (1, osu_beatmap_preview_core::taiko_convert),
    (2, osu_beatmap_preview_core::catch_convert),
    (3, osu_beatmap_preview_core::mania_convert),
];

pub(crate) fn convert_beatmap(
    beatmap: &Beatmap,
    target_mode: i32,
    mods: Option<&ModSettings>,
) -> Result<Beatmap> {
    if beatmap.mode() != 0 {
        return Err(PreviewError::new(
            "source beatmap must be osu!standard (mode=0)",
        ));
    }

    CONVERTERS
        .iter()
        .find(|(m, _)| *m == target_mode)
        .map(|(_, f)| f(beatmap, target_mode, mods))
        .unwrap_or_else(|| {
            Err(PreviewError::new(format!(
                "conversion to mode {target_mode} is not yet implemented"
            )))
        })
}

/// 仅当谱面原生模式与目标模式不同时才转换谱面。
fn convert_if_needed(
    beatmap: &Beatmap,
    native_mode: i32,
    target_mode: i32,
    mods: Option<&ModSettings>,
) -> Result<Beatmap> {
    if beatmap.mode() != native_mode {
        convert_beatmap(beatmap, target_mode, mods)
    } else {
        Ok(beatmap.clone())
    }
}

/// 通过 `ModeRenderer` trait 统一分派渲染。
fn render_preview_for_mode(
    renderer: &dyn ModeRenderer,
    beatmap: Beatmap,
    plan: &RenderPlan,
    output_path: &Path,
    audio_job: Option<AudioSourceJob>,
    skin: Option<Arc<Skin>>,
    deadline: &RequestDeadline,
) -> Result<PathBuf> {
    let core_config = crate::config::core_config();
    osu_beatmap_preview_core::config::with_config(core_config, || {
        render_preview_for_mode_inner(
            renderer,
            beatmap,
            plan,
            output_path,
            audio_job,
            skin,
            deadline,
        )
    })
}

/// 转谱必须早于随机选段和缓存检查，避免用原模式的物件时间生成缓存名称。
fn prepare_beatmap(
    renderer: &dyn ModeRenderer,
    beatmap: Beatmap,
    plan: &RenderPlan,
    deadline: &RequestDeadline,
) -> Result<Beatmap> {
    renderer.validate(&beatmap)?;

    let converting = beatmap.mode() != plan.target_mode;
    if converting {
        logging::event(
            "convert",
            "start",
            Some(&plan.bid),
            &format!("{} -> {}", beatmap.mode(), plan.target_mode),
        );
    }
    let t_convert = Instant::now();
    let beatmap = renderer.convert(&beatmap, plan.target_mode, plan.mods.as_ref())?;
    deadline.check()?;
    if converting {
        let ms = t_convert.elapsed().as_secs_f64() * 1000.0;
        logging::event(
            "convert",
            "done",
            Some(&plan.bid),
            &format!("objects={} in {ms:.1} ms", beatmap.hit_objects.len()),
        );
        logging::record_stage("convert_ms", ms);
    }

    Ok(beatmap)
}

fn render_preview_for_mode_inner(
    renderer: &dyn ModeRenderer,
    beatmap: Beatmap,
    plan: &RenderPlan,
    output_path: &Path,
    audio_job: Option<AudioSourceJob>,
    skin: Option<Arc<Skin>>,
    deadline: &RequestDeadline,
) -> Result<PathBuf> {
    deadline.check()?;

    let (time_axis, _, _) = object_time_axis(&beatmap.hit_objects)
        .ok_or_else(|| PreviewError::render("beatmap has no hit objects"))?;
    let absolute_time_points = resolve_time_points(&beatmap, time_axis, &plan.time_points)?;
    // 区间段 PNG 只在显式给出一对时间参数时生效（校验阶段已保证恰好一个时间点）。
    let png_segment = match (absolute_time_points.as_deref(), plan.duration_seconds) {
        (Some([start_ms, ..]), Some(duration)) if plan.format == OutputFormat::Png => {
            Some(PngSegment::new(*start_ms, duration)?)
        }
        _ => None,
    };
    let input = ModeRenderInput {
        beatmap: &beatmap,
        plan,
        output_path,
        time_axis,
        absolute_time_points: absolute_time_points.clone(),
        png_segment,
        skin: skin.as_ref(),
        deadline,
    };
    if plan.format == OutputFormat::Gif {
        let gif_options = if let Some(times) = &plan.selected_times {
            GifRenderOptions::ResolvedSegments {
                times_ms: times.clone(),
                duration_seconds: plan.duration_seconds,
                time_axis,
            }
        } else {
            GifRenderOptions::Segments {
                times_ms: absolute_time_points,
                duration_seconds: plan.duration_seconds,
                time_axis,
            }
        };
        renderer.render_gif(input, gif_options)
    } else if plan.format == OutputFormat::Mp4 {
        let mut audio_job =
            audio_job.ok_or_else(|| PreviewError::render("MP4 audio job was not started"))?;
        let background = audio_job.take_background();
        let storyboard = audio_job.take_storyboard();
        renderer.render_video(input, background, storyboard, audio_job)
    } else {
        renderer.render_png(input)
    }
}

fn timeout_for_format(format: &str) -> Duration {
    let timeouts = &crate::config::current().timeout;
    match format {
        "png" => timeouts.PNG_TIMEOUT,
        "gif" => timeouts.GIF_TIMEOUT,
        "mp4" => timeouts.MP4_TIMEOUT,
        _ => timeouts.PNG_TIMEOUT.max(timeouts.GIF_TIMEOUT),
    }
}

fn deadline_for_format(started: Instant, format: &str) -> RequestDeadline {
    RequestDeadline::new(started, format, timeout_for_format(format))
}

fn initial_deadline(
    started: Instant,
    format: Option<&str>,
    convert: Option<&str>,
) -> RequestDeadline {
    if let Some(format) = format {
        return deadline_for_format(started, format);
    }
    if let Some(convert) = convert {
        let format = if matches!(
            convert.trim().to_ascii_lowercase().as_str(),
            "standard" | "std"
        ) {
            "gif"
        } else {
            "png"
        };
        return deadline_for_format(started, format);
    }
    let timeout = crate::config::current()
        .timeout
        .PNG_TIMEOUT
        .max(crate::config::current().timeout.GIF_TIMEOUT);
    RequestDeadline::new(started, "PNG/GIF", timeout)
}

// ── 谱面来源 ──

/// 已获取的 `.osu` 文本及其来源信息。
struct AcquiredOsu {
    /// 谱面文件路径：缓存依赖之一；仅有本地 `.osz` 时即压缩包本身。
    path: PathBuf,
    /// `.osu` 文本字节。
    bytes: Vec<u8>,
    /// 本地 `.osz`：MP4 的音频、背景与打击音直接从这里取，不再联网。
    osz_path: Option<PathBuf>,
}

/// 取得待渲染的 `.osu` 字节：本地来源先校验 ID，否则按 bid 下载。
fn acquire_osu(
    request: &ValidatedRequest,
    cache_root: &Path,
    deadline: &RequestDeadline,
) -> Result<AcquiredOsu> {
    if request.source.osu_file.is_some() || request.source.osz_file.is_some() {
        let source = source_osu::load_local_source(
            request.source.osu_file.as_deref(),
            request.source.osz_file.as_deref(),
            &request.source.bid,
        )?;
        return Ok(AcquiredOsu {
            path: source.path,
            bytes: source.bytes,
            osz_path: source.osz_path,
        });
    }
    let path = crate::download::download_beatmap_file(
        &request.source.bid,
        &cache_root.join("osu-download-cache"),
        request.execution.no_cache,
        deadline,
    )?;
    let bytes = crate::read_bytes(&path)?;
    Ok(AcquiredOsu {
        path,
        bytes,
        osz_path: None,
    })
}

pub(super) fn format_time_point(point: &TimePoint) -> String {
    match point {
        TimePoint::Preview => "preview".to_string(),
        TimePoint::Seconds(value) => value.to_string(),
    }
}

pub(crate) fn resolve_time_points(
    beatmap: &Beatmap,
    time_axis: TimeAxis,
    points: &[TimePoint],
) -> Result<Option<Vec<i64>>> {
    if points.is_empty() {
        return Ok(None);
    }
    let first_object = object_time_bounds(&beatmap.hit_objects)
        .map(|(first, _)| first)
        .ok_or_else(|| PreviewError::render("beatmap has no hit objects"))?;
    let preview_time = beatmap
        .general
        .get("PreviewTime")
        .and_then(|value| value.trim().parse::<i64>().ok())
        .filter(|time| *time >= 0)
        .unwrap_or(first_object);
    let mut result = Vec::with_capacity(points.len());
    for point in points {
        let absolute = match point {
            TimePoint::Preview => preview_time,
            TimePoint::Seconds(seconds) => {
                if !seconds.is_finite() {
                    return Err(PreviewError::new("time point must be finite"));
                }
                let milliseconds_f64 = seconds * 1000.0;
                if !(-9_223_372_036_854_775_808.0..9_223_372_036_854_775_808.0)
                    .contains(&milliseconds_f64)
                {
                    return Err(PreviewError::new(
                        "time point is outside the supported range",
                    ));
                }
                let milliseconds =
                    osu_beatmap_preview_core::processing::parse::round_half_even(milliseconds_f64);
                time_axis.to_absolute(milliseconds)?
            }
        };
        result.push(absolute);
    }
    Ok(Some(result))
}

#[cfg(test)]
mod tests {
    use super::*;
    use osu_beatmap_preview_core::model::ManiaHitObject;

    #[test]
    fn time_axis_uses_first_object_from_target_mode_objects() {
        let converted_objects = HitObjects::Mania(vec![
            ManiaHitObject {
                lane: 1,
                start_time: 25_000,
                end_time: 26_000,
                is_long_note: true,
                samples: Vec::new(),
            },
            ManiaHitObject {
                lane: 0,
                start_time: 12_500,
                end_time: 12_500,
                is_long_note: false,
                samples: Vec::new(),
            },
        ]);

        let (axis, first, last) = object_time_axis(&converted_objects).unwrap();

        assert_eq!((first, last), (12_500, 26_000));
        assert_eq!(axis.to_display(first), 0);
    }

    #[test]
    fn output_formats_select_their_own_timeout() {
        assert_eq!(timeout_for_format("png").as_secs(), 300);
        assert_eq!(timeout_for_format("gif").as_secs(), 300);
        assert_eq!(timeout_for_format("mp4").as_secs(), 300);
    }

    #[test]
    fn implicit_format_uses_png_gif_provisional_deadline() {
        let deadline = initial_deadline(Instant::now(), None, None);
        assert_eq!(deadline.format(), "PNG/GIF");
        assert_eq!(
            deadline.configured_timeout(),
            timeout_for_format("png").max(timeout_for_format("gif"))
        );
    }

    #[test]
    fn conversion_selects_existing_default_output_format() {
        let standard = initial_deadline(Instant::now(), None, Some("standard"));
        let mania = initial_deadline(Instant::now(), None, Some("mania"));
        assert_eq!(standard.format(), "GIF");
        assert_eq!(mania.format(), "PNG");
    }
}

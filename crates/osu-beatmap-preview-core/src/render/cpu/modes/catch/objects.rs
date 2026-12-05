//! osu!catch 渲染对象展开：水果、果汁流、香蕉雨、HR 偏移和 hyperdash。
//! 随机偏移及 RNG 调用顺序保留 osu!stable 的兼容行为。

use crate::domain::errors::{PreviewError, Result};
use crate::domain::models::{Beatmap, CatchHitObject, TimingPoint};
use crate::domain::mods::ModSettings;
use crate::domain::parser::round_half_even;
use crate::domain::shared::legacy_random::{stateless_next_int, LegacyRandom};
use crate::domain::shared::slider_path::{build_catch_slider_path, path_position_at, SliderPath};

use super::constants::*;

#[inline]
pub fn rhe(v: f64) -> i64 {
    round_half_even(v)
}

#[inline]
fn to_float32(v: f64) -> f32 {
    v as f32
}

// ─── 渲染对象 ───

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ObjType {
    TinyDroplet,
    Droplet,
    Fruit,
    Banana,
}

pub fn object_order(t: ObjType) -> i64 {
    match t {
        ObjType::TinyDroplet => 0,
        ObjType::Droplet => 1,
        ObjType::Fruit => 2,
        ObjType::Banana => 3,
    }
}

#[derive(Clone)]
pub struct RenderObject {
    pub object_type: ObjType,
    pub source_id: usize,
    pub x: f64,
    pub start_time: i64,
    pub color: [u8; 3],
    pub scale_factor: f64,
    pub event_time: Option<f64>,
    pub hyper_dash: bool,
    /// 当前 Combo 的最后一个展开物件；香蕉雨末颗即使漏接也会清盘。
    pub last_in_combo: bool,
    /// 动画按每个展开物件的判定时刻应用 HD；水滴与香蕉也必须继承。
    pub hidden: bool,
    /// 接近 hyperdash 极限、需要引导线提示的大跨度移动。
    pub edge: bool,
    /// 所属香蕉雨编号；仅香蕉物件设置。
    pub banana_shower_id: Option<usize>,
    /// 推荐路线在该香蕉时刻采用的实际接盘中心横坐标。
    pub banana_route_x: Option<f64>,
}

impl RenderObject {
    pub fn event_time_or_start(&self) -> f64 {
        self.event_time.unwrap_or(self.start_time as f64)
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum EventType {
    Head,
    Tick,
    Repeat,
    Tail,
    LegacyLastTick,
}

#[derive(Clone, Copy)]
pub struct SliderEvent {
    pub event_type: EventType,
    pub time: f64,
    pub path_progress: f64,
}

// ─── 难度 ───

pub struct Difficulty {
    pub cs: f64,
    pub ar: f64,
    pub slider_multiplier: f64,
    pub slider_tick_rate: f64,
}

pub fn effective_difficulty(beatmap: &Beatmap, mods: Option<&ModSettings>) -> Difficulty {
    let d = &beatmap.difficulty;
    let od = d.get_f64_or("OverallDifficulty", 5.0);
    let mut diff = Difficulty {
        cs: d.get_f64_or("CircleSize", 5.0),
        ar: d.get_f64("ApproachRate").unwrap_or(od),
        slider_multiplier: d.get_f64_or("SliderMultiplier", 1.4),
        slider_tick_rate: d.get_f64_or("SliderTickRate", 1.0),
    };
    if let Some(m) = mods {
        if m.easy {
            diff.cs *= 0.5;
            diff.ar *= 0.5;
        }
        if m.hard_rock {
            diff.cs = (diff.cs * 1.3).min(10.0);
            diff.ar = (diff.ar * 1.4).min(10.0);
        }
    }
    diff
}

pub fn circle_scale(circle_size: f64) -> f64 {
    (1.0 - 0.7 * ((circle_size - 5.0) / 5.0)) / 2.0
}

pub fn difficulty_range(difficulty: f64, minimum: f64, middle: f64, maximum: f64) -> f64 {
    let scaled = (difficulty - 5.0) / 5.0;
    if difficulty > 5.0 {
        middle + (maximum - middle) * scaled
    } else if difficulty < 5.0 {
        middle + (middle - minimum) * scaled
    } else {
        middle
    }
}

pub fn catch_time_range(approach_rate: f64) -> f64 {
    difficulty_range(approach_rate, 1800.0, 1200.0, 450.0)
}

// ─── 无状态颜色 ───

pub fn banana_color(seed: i64) -> [u8; 3] {
    crate::render::cpu::modes::catch::constants::BANANA_COLORS
        [stateless_next_int(3, seed, 0) as usize]
}

// ─── 对象展开 ───

/// 将谱面 hit object 展开为渲染对象（水果 / 果汁流 / 香蕉雨）。
///
/// combo 颜色按 new_combo 标志推进（与游戏一致），而不是按对象序号轮换；
/// 香蕉雨不参与 combo 计数。
pub fn build_catch_render_objects(
    beatmap: &Beatmap,
    hit_objects: &[CatchHitObject],
    mods: Option<&ModSettings>,
    difficulty: &Difficulty,
    enable_banana_routes: bool,
) -> Result<Vec<RenderObject>> {
    let beatmap_format_version = beatmap.format_version();
    let mut render_objects: Vec<RenderObject> = Vec::new();
    let mut banana_shower_ranges = Vec::new();
    let mut rng = LegacyRandom::new(crate::render::cpu::modes::catch::constants::RNG_SEED as u32);
    let hard_rock_offsets = mods.is_some_and(|m| m.hard_rock);
    let mut last_position: Option<f32> = None;
    let mut last_start_time = 0.0f64;

    // 谱面自带 [Colours] 优先；其次统一 skin 配置；最后 lazer 默认配色
    let skin_combo_colors = &crate::config::current().skin.COMBO_COLORS;
    let combo_colors: &[[u8; 3]] = if !beatmap.combo_colors.is_empty() {
        &beatmap.combo_colors
    } else if !skin_combo_colors.is_empty() {
        skin_combo_colors
    } else {
        &crate::render::cpu::modes::catch::constants::LAZER_COMBO_COLORS
    };

    // combo 颜色追踪：首个对象固定取第 0 组色，之后 new_combo 时前进 1 + combo_offset
    let mut color_index: usize = 0;
    let mut seen_first_combo_object = false;

    for (index, hit_object) in hit_objects.iter().enumerate() {
        let last_in_combo = hit_objects
            .get(index + 1)
            .is_some_and(|next| next.hit_type & 8 == 0 && next.new_combo);
        let first_nested = render_objects.len();
        if hit_object.hit_type & 8 != 0 {
            // 香蕉雨：颜色由香蕉自身随机决定，不影响 combo 颜色推进
            let shower_id = enable_banana_routes.then_some(banana_shower_ranges.len());
            let range =
                build_banana_shower_objects(hit_object, shower_id, &mut rng, &mut render_objects);
            if let Some(last) = render_objects[range.clone()].last_mut() {
                last.last_in_combo = true;
            }
            if enable_banana_routes && !range.is_empty() {
                banana_shower_ranges.push(range);
            }
            for object in &mut render_objects[first_nested..] {
                object.source_id = index;
            }
            continue;
        }

        if seen_first_combo_object {
            if hit_object.new_combo {
                color_index =
                    (color_index + 1 + hit_object.combo_offset as usize) % combo_colors.len();
            }
        } else {
            seen_first_combo_object = true;
        }
        let combo_color = combo_colors[color_index];

        if hit_object.hit_type & 2 != 0 {
            let first_nested = render_objects.len();
            last_position = Some(stable_slider_end_x(hit_object) as f32);
            last_start_time = hit_object.start_time as f64;
            build_juice_stream_objects(
                hit_object,
                combo_color,
                difficulty.slider_tick_rate,
                difficulty.slider_multiplier,
                beatmap_format_version,
                &beatmap.timing_points,
                &mut rng,
                &mut render_objects,
            )?;
            if let Some(last) = render_objects[first_nested..].last_mut() {
                last.last_in_combo = last_in_combo;
            }
            for object in &mut render_objects[first_nested..] {
                object.source_id = index;
            }
            continue;
        }
        let mut fruit = build_fruit_object(
            hit_object.x as f64,
            hit_object.start_time,
            combo_color,
            None,
        );
        fruit.last_in_combo = last_in_combo;
        fruit.source_id = index;
        if hard_rock_offsets {
            apply_hard_rock_fruit_offset(
                &mut fruit,
                &mut last_position,
                &mut last_start_time,
                &mut rng,
            );
        }
        render_objects.push(fruit);
    }

    // CatchModMirror 在 HR 偏移、滑条和香蕉展开后镜像；录制输入已经是最终坐标。
    if mods.is_some_and(|mods| mods.mirror) {
        for object in &mut render_objects {
            object.x = 512.0 - object.x;
        }
    }
    if enable_banana_routes {
        super::route::highlight_banana_shower_routes(
            &mut render_objects,
            &banana_shower_ranges,
            difficulty.cs,
        );
    }
    apply_hyper_dash(&mut render_objects, difficulty.cs);
    if mods.is_some_and(|mods| mods.hidden) {
        for object in &mut render_objects {
            object.hidden = true;
        }
    }
    Ok(render_objects)
}

pub fn build_fruit_object(
    x: f64,
    start_time: i64,
    combo_color: [u8; 3],
    event_time: Option<f64>,
) -> RenderObject {
    RenderObject {
        source_id: 0,
        object_type: ObjType::Fruit,
        x,
        start_time,
        color: combo_color,
        scale_factor: 1.0,
        event_time,
        hyper_dash: false,
        last_in_combo: false,
        hidden: false,
        edge: false,
        banana_shower_id: None,
        banana_route_x: None,
    }
}

fn stable_slider_end_x(hit_object: &CatchHitObject) -> f64 {
    if let Some(&(px, _)) = hit_object.slider_points.last() {
        px as f64
    } else {
        hit_object.x as f64
    }
}

fn build_banana_shower_objects(
    hit_object: &CatchHitObject,
    shower_id: Option<usize>,
    rng: &mut LegacyRandom,
    out: &mut Vec<RenderObject>,
) -> std::ops::Range<usize> {
    let start_time = hit_object.start_time;
    let end_time = hit_object.end_time;
    let mut spacing = to_float32((hit_object.end_time - hit_object.start_time) as f64);

    while spacing > 100.0 {
        spacing = to_float32(spacing as f64 / 2.0);
    }
    if spacing <= 0.0 {
        return out.len()..out.len();
    }

    let first_banana = out.len();
    let mut current_time = to_float32(start_time as f64);
    while current_time <= end_time as f32 {
        let x = rng.next_double() * crate::render::cpu::modes::catch::constants::PLAYFIELD_WIDTH;
        rng.next();
        rng.next();
        rng.next();

        out.push(RenderObject {
            source_id: 0,
            object_type: ObjType::Banana,
            x,
            start_time: rhe(current_time as f64),
            color: banana_color(current_time as i64),
            scale_factor: crate::render::cpu::modes::catch::constants::BANANA_SCALE,
            event_time: Some(current_time as f64),
            hyper_dash: false,
            last_in_combo: false,
            hidden: false,
            edge: false,
            banana_shower_id: shower_id,
            banana_route_x: None,
        });
        current_time = to_float32(current_time as f64 + spacing as f64);
    }
    first_banana..out.len()
}

#[allow(clippy::too_many_arguments)]
fn build_juice_stream_objects(
    hit_object: &CatchHitObject,
    combo_color: [u8; 3],
    slider_tick_rate: f64,
    slider_multiplier: f64,
    beatmap_format_version: i32,
    timing_points: &[TimingPoint],
    rng: &mut LegacyRandom,
    out: &mut Vec<RenderObject>,
) -> Result<()> {
    let slider_type = hit_object
        .slider_type
        .as_deref()
        .ok_or_else(|| PreviewError::new("catch slider is missing path type"))?;

    let path = build_catch_slider_path(
        hit_object.x,
        hit_object.y,
        &hit_object.slider_points,
        slider_type,
        hit_object.slider_pixel_length,
    );
    let events = build_slider_events(
        hit_object,
        slider_tick_rate,
        slider_multiplier,
        beatmap_format_version,
        timing_points,
    )?;

    let mut nested_objects: Vec<RenderObject> = Vec::new();
    let mut previous_event: Option<SliderEvent> = None;

    for event in &events {
        if let Some(prev) = previous_event {
            build_tiny_droplets_between(&path, &prev, event, combo_color, &mut nested_objects);
        }

        let x = path_position_at(&path, event.path_progress).0;
        match event.event_type {
            EventType::Tick => {
                let st = rhe(event.time);
                nested_objects.push(RenderObject {
                    source_id: 0,
                    object_type: ObjType::Droplet,
                    x,
                    start_time: st,
                    color: combo_color,
                    scale_factor: crate::render::cpu::modes::catch::constants::DROPLET_SCALE,
                    event_time: Some(event.time),
                    hyper_dash: false,
                    last_in_combo: false,
                    hidden: false,
                    edge: false,
                    banana_shower_id: None,
                    banana_route_x: None,
                });
            }
            EventType::LegacyLastTick => {}
            _ => {
                nested_objects.push(build_fruit_object(
                    x,
                    rhe(event.time),
                    combo_color,
                    Some(event.time),
                ));
            }
        }
        previous_event = Some(*event);
    }

    for mut obj in nested_objects {
        match obj.object_type {
            ObjType::TinyDroplet => {
                let offset = f64::from(rng.next_range(-20, 20));
                let shifted_x = obj.x + offset;
                // 原 max/min 链在 NaN 时回退到下界，显式保留该行为。
                obj.x = if shifted_x.is_nan() {
                    0.0
                } else {
                    shifted_x.clamp(
                        0.0,
                        crate::render::cpu::modes::catch::constants::PLAYFIELD_WIDTH,
                    )
                };
            }
            ObjType::Droplet => {
                rng.next();
            }
            _ => {}
        }
        out.push(obj);
    }
    Ok(())
}

fn build_slider_events(
    hit_object: &CatchHitObject,
    slider_tick_rate: f64,
    slider_multiplier: f64,
    beatmap_format_version: i32,
    timing_points: &[TimingPoint],
) -> Result<Vec<SliderEvent>> {
    if slider_tick_rate <= 0.0 {
        return Err(PreviewError::new("SliderTickRate must be positive"));
    }

    let (beat_length, slider_velocity) =
        catch_resolve_slider_timing(hit_object.start_time, timing_points);
    let span_count = hit_object.slider_repeats.max(1);

    let adjusted_beat_length = precision_adjusted_beat_length(beat_length, slider_velocity);
    let velocity = 100.0 * slider_multiplier / adjusted_beat_length;

    if hit_object.slider_pixel_length <= 0.0 || velocity <= 0.0 {
        return Ok(vec![
            SliderEvent {
                event_type: EventType::Head,
                time: hit_object.start_time as f64,
                path_progress: 0.0,
            },
            SliderEvent {
                event_type: EventType::Tail,
                time: hit_object.end_time as f64,
                path_progress: if span_count % 2 == 1 { 1.0 } else { 0.0 },
            },
        ]);
    }

    let span_duration = hit_object.slider_pixel_length / velocity;
    let scoring_distance = velocity * beat_length;
    let scoring_distance = if beatmap_format_version < 8 {
        scoring_distance / slider_velocity
    } else {
        scoring_distance
    };
    let total_distance = hit_object.slider_pixel_length.min(100000.0);
    let tick_distance = (scoring_distance / slider_tick_rate)
        .max(0.0)
        .min(total_distance);
    let min_distance_from_end = velocity * 10.0;

    let mut events: Vec<SliderEvent> = Vec::new();
    events.push(SliderEvent {
        event_type: EventType::Head,
        time: hit_object.start_time as f64,
        path_progress: 0.0,
    });

    for span_index in 0..span_count {
        let span_start_time = hit_object.start_time as f64 + span_index as f64 * span_duration;
        let reversed_span = span_index % 2 == 1;

        generate_span_ticks(
            span_index,
            span_start_time,
            span_duration,
            reversed_span,
            total_distance,
            tick_distance,
            min_distance_from_end,
            &mut events,
        );

        let is_last_span = span_index == span_count - 1;
        let event_type = if is_last_span {
            EventType::Tail
        } else {
            EventType::Repeat
        };
        let path_progress = if span_index % 2 == 0 { 1.0 } else { 0.0 };

        events.push(SliderEvent {
            event_type,
            time: span_start_time + span_duration,
            path_progress,
        });
    }

    // 无论格式版本如何，始终生成旧版末尾 tick。
    if let Some(legacy_tick) =
        build_legacy_last_tick(hit_object.start_time, span_duration, span_count)
    {
        events.push(legacy_tick);
    }

    events.sort_by(|a, b| {
        a.time
            .partial_cmp(&b.time)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    Ok(events)
}

#[allow(clippy::too_many_arguments)]
fn generate_span_ticks(
    _span_index: i32,
    span_start_time: f64,
    span_duration: f64,
    reversed_span: bool,
    total_distance: f64,
    tick_distance: f64,
    min_distance_from_end: f64,
    events: &mut Vec<SliderEvent>,
) {
    if tick_distance <= 0.0 {
        return;
    }

    let mut ticks: Vec<SliderEvent> = Vec::new();
    let mut distance = tick_distance;

    while distance <= total_distance + 0.001 {
        if distance >= total_distance - min_distance_from_end {
            break;
        }

        let path_progress = distance / total_distance;
        let time_progress = if reversed_span {
            1.0 - path_progress
        } else {
            path_progress
        };

        ticks.push(SliderEvent {
            event_type: EventType::Tick,
            time: span_start_time + time_progress * span_duration,
            path_progress,
        });
        distance += tick_distance;
    }

    if reversed_span {
        ticks.reverse();
    }

    events.extend(ticks);
}

fn build_legacy_last_tick(
    start_time: i64,
    span_duration: f64,
    span_count: i32,
) -> Option<SliderEvent> {
    if span_count <= 0 {
        return None;
    }

    let total_duration = span_count as f64 * span_duration;
    let final_span_index = span_count - 1;
    let final_span_start_time = start_time as f64 + final_span_index as f64 * span_duration;
    let legacy_last_tick_time = (start_time as f64 + total_duration / 2.0)
        .max(final_span_start_time + span_duration - 36.0);

    let mut path_progress = (legacy_last_tick_time - final_span_start_time) / span_duration;
    if span_count % 2 == 0 {
        path_progress = 1.0 - path_progress;
    }

    Some(SliderEvent {
        event_type: EventType::LegacyLastTick,
        time: legacy_last_tick_time,
        path_progress,
    })
}

fn precision_adjusted_beat_length(beat_length: f64, slider_velocity: f64) -> f64 {
    if slider_velocity <= 0.0 {
        return beat_length;
    }
    let raw_multiplier = to_float32(100.0 / slider_velocity);
    // 原 max/min 链在 NaN 时回退到下界 10.0。
    let bpm_multiplier = if raw_multiplier.is_nan() {
        10.0
    } else {
        raw_multiplier.clamp(10.0, 1000.0)
    } / 100.0;
    beat_length * bpm_multiplier as f64
}

fn build_tiny_droplets_between(
    path: &SliderPath,
    prev: &SliderEvent,
    next: &SliderEvent,
    combo_color: [u8; 3],
    out: &mut Vec<RenderObject>,
) {
    let since_last_event = next.time as i64 - prev.time as i64;
    if since_last_event <= 80 {
        return;
    }

    let mut time_between_tiny = since_last_event as f64;
    while time_between_tiny > 100.0 {
        time_between_tiny /= 2.0;
    }

    let mut offset = time_between_tiny;
    while offset < since_last_event as f64 - 0.001 {
        let ratio = offset / since_last_event as f64;
        let progress = prev.path_progress + (next.path_progress - prev.path_progress) * ratio;
        let x = path_position_at(path, progress).0;
        let time = prev.time + offset;
        out.push(RenderObject {
            source_id: 0,
            object_type: ObjType::TinyDroplet,
            x,
            start_time: rhe(time),
            color: combo_color,
            scale_factor: crate::render::cpu::modes::catch::constants::TINY_DROPLET_SCALE,
            event_time: Some(time),
            hyper_dash: false,
            last_in_combo: false,
            hidden: false,
            edge: false,
            banana_shower_id: None,
            banana_route_x: None,
        });
        offset += time_between_tiny;
    }
}

fn apply_hard_rock_fruit_offset(
    fruit: &mut RenderObject,
    last_position: &mut Option<f32>,
    last_start_time: &mut f64,
    rng: &mut LegacyRandom,
) {
    // 按 CatchBeatmapProcessor 保留 stable 的单精度坐标及整数时间差。
    let mut position = fruit.x as f32;
    let start_time = fruit.start_time as f64;
    let Some(previous) = last_position.filter(|&x| x != 0.0) else {
        *last_position = Some(position);
        *last_start_time = start_time;
        return;
    };
    let position_diff = position - previous;
    let time_diff = (start_time - *last_start_time) as i32;
    if time_diff > 1000 {
        *last_position = Some(position);
        *last_start_time = start_time;
        return;
    }
    if position_diff == 0.0 {
        fruit.x = f64::from(apply_random_offset(
            position,
            f64::from(time_diff) / 4.0,
            rng,
        ));
        // stable 在同位置分支不更新历史位置与时间，后续随机范围依赖这一点。
        return;
    }
    if position_diff.abs() < (time_diff / 3) as f32 {
        position = apply_offset(position, position_diff);
    }
    fruit.x = f64::from(position);
    *last_position = Some(position);
    *last_start_time = start_time;
}

fn apply_random_offset(position: f32, max_offset: f64, rng: &mut LegacyRandom) -> f32 {
    let right = rng.next_bool();
    let amount = ((rng.next_double() * max_offset.max(0.0)) as i32).min(20) as f32;
    if right {
        if position + amount <= PLAYFIELD_WIDTH as f32 {
            position + amount
        } else {
            position - amount
        }
    } else if position - amount >= 0.0 {
        position - amount
    } else {
        position + amount
    }
}

fn apply_offset(position: f32, amount: f32) -> f32 {
    let shifted = position + amount;
    if (amount > 0.0 && shifted < PLAYFIELD_WIDTH as f32) || (amount <= 0.0 && shifted > 0.0) {
        shifted
    } else {
        position
    }
}

fn apply_hyper_dash(render_objects: &mut [RenderObject], circle_size: f64) {
    // 接盘缩放是水果缩放的两倍；漏掉该倍率会缩小判定宽度，误标红果。
    // 与 stable 一致，hyperdash 使用完整接盘宽度，不扣 ALLOWED_CATCH_RANGE 边缘。
    let catcher_width = CATCHER_BASE_SIZE * (circle_scale(circle_size) * 2.0).abs();
    let half_catcher_width = catcher_width / 2.0;
    let mut last_direction = 0i32;
    let mut last_excess = half_catcher_width;

    for current_index in 0..render_objects.len().saturating_sub(1) {
        if render_objects[current_index].object_type == ObjType::Banana
            || render_objects[current_index].object_type == ObjType::TinyDroplet
        {
            continue;
        }
        let mut next_index = current_index + 1;
        while next_index < render_objects.len()
            && matches!(
                render_objects[next_index].object_type,
                ObjType::Banana | ObjType::TinyDroplet
            )
        {
            next_index += 1;
        }
        if next_index >= render_objects.len() {
            break;
        }

        let current_x = render_objects[current_index].x;
        let next_x = render_objects[next_index].x;
        let direction = if next_x > current_x { 1 } else { -1 };
        let time_to_next = render_objects[next_index].event_time_or_start().trunc()
            - render_objects[current_index].event_time_or_start().trunc()
            - 1000.0 / 60.0 / 4.0;
        let distance_to_next = (next_x - current_x).abs()
            - if last_direction == direction {
                last_excess
            } else {
                half_catcher_width
            };
        let distance_to_hyper = time_to_next - distance_to_next;

        if distance_to_hyper < 0.0 {
            render_objects[current_index].hyper_dash = true;
            last_excess = half_catcher_width;
        } else {
            last_excess = distance_to_hyper.min(half_catcher_width).max(0.0);
            // 与旧版 osubot Catch 预览一致：距离 hyperdash 阈值不足 20px 的
            // 大跨度移动标为 edge，供静态图用白线连接前后两个可接物件。
            if distance_to_next > 2.0 * half_catcher_width && distance_to_hyper < 20.0 {
                render_objects[current_index].edge = true;
            }
        }

        last_direction = direction;
    }
}

// ─── 滑条时间 ───

fn catch_resolve_slider_timing(start_time: i64, timing_points: &[TimingPoint]) -> (f64, f64) {
    // TimingPointAt 在首条红线之前回退到首条红线；SV 仍只应用已到达的控制点。
    let mut beat_length = timing_points
        .iter()
        .find(|point| point.uninherited)
        .map_or(DEFAULT_BEAT_LENGTH, |point| point.beat_length);
    let mut slider_velocity = 1.0;

    for point in timing_points {
        if point.time > start_time as f64 {
            break;
        }
        apply_timing_state(point, &mut beat_length, &mut slider_velocity);
    }
    (beat_length, slider_velocity)
}

fn apply_timing_state(point: &TimingPoint, beat_length: &mut f64, slider_velocity: &mut f64) {
    if point.uninherited {
        *beat_length = point.beat_length;
    } else if point.beat_length >= 0.0 {
        *slider_velocity = 1.0;
    } else {
        *slider_velocity = -100.0 / point.beat_length;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_redline_fallback_preserves_stream_timing_and_banana_positions() {
        // 4349536 的开头滑条位于首条红线之前。提前同一条红线应得到相同事件和随机序列。
        let text = "osu file format v14\n[General]\nMode:2\n[Difficulty]\nCircleSize:4.3\nSliderMultiplier:2.24\nSliderTickRate:2\n[TimingPoints]\n2344,254.237288135593,4,2,1,45,1,0\n[HitObjects]\n112,320,1327,6,0,B|224:320|224:320|112:0,1,448\n400,320,1899,1,0\n256,192,116877,12,0,120246\n";
        let build = |text: &str| {
            let map = crate::parse_beatmap_bytes(text.as_bytes()).unwrap();
            build_catch_render_objects(
                &map,
                map.hit_objects.as_catch().unwrap(),
                None,
                &effective_difficulty(&map, None),
                false,
            )
            .unwrap()
        };
        let actual = build(text);
        let expected = build(&text.replace("2344,254.", "0,254."));
        let tail = actual.iter().rfind(|object| object.source_id == 0).unwrap();
        assert!((tail.event_time_or_start() - 1835.474576271186).abs() < 1e-9);
        assert_eq!(actual.len(), expected.len());
        for (actual, expected) in actual.iter().zip(&expected) {
            assert_eq!(actual.object_type, expected.object_type);
            assert_eq!(actual.event_time, expected.event_time);
            assert_eq!(actual.x, expected.x);
        }
    }

    fn fruit(x: f64, time: i64) -> RenderObject {
        RenderObject {
            source_id: 0,
            object_type: ObjType::Fruit,
            x,
            start_time: time,
            color: LAZER_COMBO_COLORS[0],
            scale_factor: 1.0,
            event_time: Some(time as f64),
            hyper_dash: false,
            last_in_combo: false,
            hidden: false,
            edge: false,
            banana_shower_id: None,
            banana_route_x: None,
        }
    }

    #[test]
    fn mirror_flips_expanded_fruits_streams_and_bananas_after_hard_rock_offsets() {
        let map = crate::parse_beatmap_bytes(include_bytes!(
            "../../../../../../osu-beatmap-preview-web/test/fixtures/replay-catch.osu"
        ))
        .unwrap();
        for hard_rock in [false, true] {
            let mut mods = ModSettings {
                hard_rock,
                ..Default::default()
            };
            let difficulty = effective_difficulty(&map, Some(&mods));
            let build = |mods: &ModSettings| {
                build_catch_render_objects(
                    &map,
                    map.hit_objects.as_catch().unwrap(),
                    Some(mods),
                    &difficulty,
                    true,
                )
                .unwrap()
            };
            let original = build(&mods);
            mods.mirror = true;
            let mirrored = build(&mods);
            assert_eq!(original.len(), mirrored.len());
            for (a, b) in original.iter().zip(&mirrored) {
                assert_eq!(b.x, 512.0 - a.x);
                assert_eq!(a.hyper_dash, b.hyper_dash);
                assert_eq!(a.event_time, b.event_time);
            }
        }
    }

    #[test]
    fn combo_ends_follow_flags_stream_tails_and_banana_showers() {
        let beatmap = crate::parse_beatmap_bytes(
            b"osu file format v14\n[General]\nMode:2\n[Difficulty]\nCircleSize:5\nSliderMultiplier:1\nSliderTickRate:1\n[TimingPoints]\n0,500,4,1,0,100,1,0\n[Colours]\nCombo1:255,0,0\nCombo2:255,0,0\n[HitObjects]\n256,192,1000,1,0\n256,192,2000,2,0,L|356:192,1,100\n256,192,3000,5,0\n256,192,4000,8,0,4500\n256,192,5000,1,0\n",
        ).unwrap();
        let objects = build_catch_render_objects(
            &beatmap,
            beatmap.hit_objects.as_catch().unwrap(),
            None,
            &effective_difficulty(&beatmap, None),
            false,
        )
        .unwrap();
        let ends: Vec<_> = objects
            .iter()
            .filter(|object| object.last_in_combo)
            .map(|object| (object.object_type, object.event_time_or_start()))
            .collect();
        assert_eq!(
            ends,
            vec![(ObjType::Fruit, 2500.0), (ObjType::Banana, 4500.0)]
        );
        assert!(objects
            .iter()
            .any(|object| object.object_type == ObjType::TinyDroplet));
        assert!(!objects.first().unwrap().last_in_combo);
        assert!(!objects.last().unwrap().last_in_combo);
        let mut same_objects = beatmap.clone();
        if let crate::domain::models::HitObjects::Catch(objects) = &mut same_objects.hit_objects {
            for object in objects {
                object.new_combo = false;
            }
        }
        let same_objects = build_catch_render_objects(
            &same_objects,
            same_objects.hit_objects.as_catch().unwrap(),
            None,
            &effective_difficulty(&same_objects, None),
            false,
        )
        .unwrap();
        assert_eq!(objects.len(), same_objects.len());
        for (a, b) in objects.iter().zip(&same_objects) {
            assert_eq!((a.x, a.event_time, a.color), (b.x, b.event_time, b.color));
        }
    }

    #[test]
    fn easy_recalculates_hyper_dash_in_both_directions() {
        // 第一段在 EZ 下不再触发 hyperdash，但因此消耗余量，让下一段变为红果。
        let beatmap = crate::domain::parser::parse_beatmap_str_for_tests(
            "osu file format v14\n\
             [General]\nMode:2\n\
             [Difficulty]\nCircleSize:5\nApproachRate:9\n\
             [TimingPoints]\n0,500,4,2,0,100,1,0\n\
             [HitObjects]\n0,192,1000,1,0\n200,192,1140,1,0\n400,192,1310,1,0\n",
        )
        .unwrap();
        let crate::domain::models::HitObjects::Catch(hit_objects) = &beatmap.hit_objects else {
            panic!("测试谱面必须为 Catch 模式");
        };
        let normal_difficulty = effective_difficulty(&beatmap, None);
        let normal =
            build_catch_render_objects(&beatmap, hit_objects, None, &normal_difficulty, false)
                .unwrap();
        assert!(normal[0].hyper_dash);

        let mods = ModSettings {
            easy: true,
            ..Default::default()
        };
        let easy_difficulty = effective_difficulty(&beatmap, Some(&mods));
        let easy =
            build_catch_render_objects(&beatmap, hit_objects, Some(&mods), &easy_difficulty, false)
                .unwrap();
        assert!(
            !easy[0].hyper_dash,
            "EZ 增大接盘后可达的水果不应保留红果标记"
        );
        assert!(!normal[1].hyper_dash);
        assert!(
            easy[1].hyper_dash,
            "EZ 下前一段消耗余量后，下一颗白果应变为红果"
        );
        assert_eq!(normal[0].color, easy[0].color);
    }

    #[test]
    fn large_near_hyper_transition_is_marked_as_edge() {
        // CS5 的半接盘宽度为 53.375px，此处距离 hyperdash 阈值约 9.2px。
        let mut fruits = vec![fruit(0.0, 0), fruit(200.0, 160)];

        apply_hyper_dash(&mut fruits, 5.0);

        assert!(!fruits[0].hyper_dash);
        assert!(fruits[0].edge);
    }

    #[test]
    fn hard_rock_retains_stable_history_and_random_sequence() {
        // 同位置随机不更新历史；长间隔和零坐标分别触发 stable 的历史重置。
        let mut rng = LegacyRandom::new(1337);
        let mut last_position = None;
        let mut last_start_time = 0.0;
        for (x, time, expected_x, expected_last, expected_time) in [
            (256.0, 1000, 256.0, 256.0, 1000.0),
            (256.0, 1101, 250.0, 256.0, 1000.0),
            (256.0, 1202, 236.0, 256.0, 1000.0),
            (260.0, 1303, 264.0, 264.0, 1303.0),
            (64.0, 2500, 64.0, 64.0, 2500.0),
            (0.0, 2600, 0.0, 0.0, 2600.0),
            (32.0, 2700, 32.0, 32.0, 2700.0),
        ] {
            let mut object = fruit(x, time);
            apply_hard_rock_fruit_offset(
                &mut object,
                &mut last_position,
                &mut last_start_time,
                &mut rng,
            );
            assert_eq!(object.x, expected_x);
            assert_eq!(last_position, Some(expected_last));
            assert_eq!(last_start_time, expected_time);
        }
    }

    #[test]
    fn hard_rock_direction_integer_threshold_and_edges_match_game() {
        for (previous, x, time, expected) in [
            (448.0, 352.0, 311, 256.0),
            (160.0, 256.0, 311, 352.0),
            (64.0, 256.0, 827, 448.0),
            (448.0, 256.0, 827, 64.0),
            (100.0, 101.0, 5, 101.0),
            (100.0, 101.0, 6, 102.0),
            (32.0, 16.0, 100, 16.0),
            (480.0, 496.0, 100, 496.0),
            (100.0, 120.0, 1000, 140.0),
            (100.0, 120.0, 1001, 120.0),
        ] {
            let mut object = fruit(x, time);
            apply_hard_rock_fruit_offset(
                &mut object,
                &mut Some(previous),
                &mut 0.0,
                &mut LegacyRandom::new(1337),
            );
            assert_eq!(
                object.x, expected,
                "previous={previous}, x={x}, time={time}"
            );
        }
        for (x, expected) in [(1.0, 21.0), (511.0, 491.0), (256.0, 236.0)] {
            assert_eq!(
                apply_random_offset(x, 250.0, &mut LegacyRandom::new(1337)),
                expected
            );
        }
    }
}

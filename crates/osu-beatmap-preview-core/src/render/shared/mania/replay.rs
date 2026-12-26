//! Mania 回放共享绘制计划：CPU 导出与实时场景消费相同的输入、长条状态和 HUD。
use crate::{
    gameplay::{events::EventKind, timeline::GameplayTimeline},
    processing::timeline::TimeAxis,
    render::{
        canvas::{Img, Rgba},
        cpu::modes::mania::animation::draw_segment_background,
        geometry::{scale_px, OutputFormat, PixelRect, MANIA_PLAYFIELD_HEIGHT},
        scene::FrameSceneBuilder,
        shared::mania::{
            activity::LaneActivity,
            animation::*,
            config::ManiaSkinConfig,
            layout::ManiaResolvedSkin,
            notes::NoteColors,
            scroll::*,
            stage::{draw_judgement_scene, draw_stage_background, StageFrame},
            utils::{build_sv_changes, darken, format_sv_label, is_native_mania, lane_palette},
        },
        shared::replay::{
            font::ArgonFont,
            hud::{self, HudLayout, HudVisuals},
            overlay::{OverlayCanvas, SkinnedImg},
        },
        visibility::{ManiaHidden, VisibilityTimeline},
    },
    replay::preparation::mania::PreparedMania,
    skin::Skin,
    Result,
};
use std::sync::Arc;

pub struct ReplayRenderPlan {
    pub layout: AnimationLayout,
    prepared: Arc<PreparedMania>,
    gameplay: Arc<GameplayTimeline>,
    scroll: ScrollMap,
    starts: Vec<f64>,
    ends: Vec<f64>,
    max_hold: f64,
    pixels_per_unit: f64,
    track: Arc<Img>,
    palette: Vec<Rgba>,
    visibility: VisibilityTimeline,
    hud: HudVisuals,
    judgement_center: [i64; 2],
    sv_labels: Vec<(f64, Arc<Img>)>,
    holds: Vec<HoldVisual>,
    hit_effects: Option<super::hit_effects::HitEffects>,
    resolved_skin: Option<ManiaResolvedSkin>,
    activity: Option<LaneActivity>,
    barlines: Vec<f64>,
}
impl ReplayRenderPlan {
    pub fn new(
        prepared: Arc<PreparedMania>,
        gameplay: Arc<GameplayTimeline>,
        font: Option<ArgonFont>,
        dimensions: Option<(u32, u32)>,
    ) -> Result<Self> {
        Self::new_with_skin(prepared, gameplay, font, dimensions, None)
    }

    pub fn new_with_skin(
        prepared: Arc<PreparedMania>,
        gameplay: Arc<GameplayTimeline>,
        font: Option<ArgonFont>,
        dimensions: Option<(u32, u32)>,
        skin: Option<&Skin>,
    ) -> Result<Self> {
        Self::with_format_and_skin(
            prepared,
            gameplay,
            font,
            dimensions,
            OutputFormat::Mp4,
            skin,
        )
    }

    pub fn with_format(
        prepared: Arc<PreparedMania>,
        gameplay: Arc<GameplayTimeline>,
        font: Option<ArgonFont>,
        dimensions: Option<(u32, u32)>,
        format: OutputFormat,
    ) -> Result<Self> {
        Self::with_format_and_skin(prepared, gameplay, font, dimensions, format, None)
    }

    pub fn with_format_and_skin(
        prepared: Arc<PreparedMania>,
        gameplay: Arc<GameplayTimeline>,
        font: Option<ArgonFont>,
        dimensions: Option<(u32, u32)>,
        format: OutputFormat,
        external_skin: Option<&Skin>,
    ) -> Result<Self> {
        let skin = ManiaSkinConfig::for_beatmap(&prepared.beatmap, prepared.keys, format);
        let resolved_skin = external_skin.map(|ext| {
            ManiaResolvedSkin::resolve(ext, prepared.keys, &skin, format, dimensions, true)
        });
        let (layout, hit_position, combo_position, score_position) =
            if let Some(resolved) = &resolved_skin {
                (
                    resolved.layout.clone(),
                    resolved.hit_position,
                    resolved.combo_position,
                    resolved.score_position,
                )
            } else {
                let mut layout = if format == OutputFormat::Gif {
                    build_layout(&skin, format)
                } else {
                    build_video_layout(&skin, format)
                };
                reserve_hud_space(&mut layout);
                if let Some((width, height)) = dimensions {
                    let dx = (i64::from(width) - layout.image_width) / 2;
                    let dy = (i64::from(height) - layout.image_height) / 2;
                    layout.playfield_left += dx;
                    layout.playfield_top += dy;
                    layout.content.x += dx;
                    layout.content.y += dy;
                    layout.image_width = width.into();
                    layout.image_height = height.into();
                    if layout.stage_stride.is_some() {
                        layout.arrange_dual_stages();
                    }
                }
                (
                    layout,
                    skin.hit_position,
                    skin.combo_position,
                    skin.score_position,
                )
            };
        let track = if resolved_skin.is_some() {
            // 皮肤路径直接按舞台组件绘制，不使用预烘焙底图，避免外部列宽触发超大分配。
            Img::new(1, 1, [0; 4])
        } else {
            let mut track = Img::new(
                layout.segment_width as u32,
                layout.playfield_height as u32,
                [0; 4],
            );
            let track_layout = AnimationLayout {
                playfield_top: 0,
                ..layout.clone()
            };
            draw_segment_background(&mut track, 0, &track_layout);
            track
        };
        let scroll = build_scroll_map(
            &prepared.beatmap,
            &prepared.original_objects,
            prepared.mods.settings.cs_override,
            is_native_mania(&prepared.beatmap),
        );
        let starts: Vec<_> = prepared
            .objects
            .iter()
            .map(|o| scroll.position_at(o.start_time as f64))
            .collect();
        let ends: Vec<_> = prepared
            .objects
            .iter()
            .map(|o| scroll.position_at(o.end_time as f64))
            .collect();
        let max_hold = starts
            .iter()
            .zip(&ends)
            .map(|(a, b)| (b - a).max(0.0))
            .fold(0.0, f64::max);
        let config = crate::config::current();
        let scroll_speed = if format == OutputFormat::Gif {
            config.render.mania.gif.style.SCROLL_SPEED
        } else {
            crate::render::shared::mania::constants::DEFAULT_SCROLL_SPEED
        };
        let time_range = compute_time_range(
            prepared.mods.settings.speed_multiplier,
            hit_position,
            scroll_speed,
        );
        let center = layout.playfield_left + layout.segment_width / 2;
        let skin_y = |position: i64| {
            let position = if resolved_skin.as_ref().is_some_and(|skin| skin.upside_down) {
                480 - position
            } else {
                position
            };
            layout.playfield_top
                + scale_px(
                    position as f64 / 480.0 * MANIA_PLAYFIELD_HEIGHT,
                    layout.render_scale,
                )
        };
        let combo_center = [center, skin_y(combo_position)];
        // 外部皮肤自行安排判定和连击的位置，只有内置字形需要最小间距。
        let mut judgement_y = skin_y(score_position);
        if resolved_skin.is_none() {
            judgement_y = judgement_y.max(combo_center[1] + scale_px(53.0, layout.render_scale));
        }
        let judgement_center = [center, judgement_y];
        let mut hud = HudVisuals::new(
            &gameplay,
            font,
            layout.render_scale,
            [
                prepared.windows[1],
                prepared.windows[3],
                prepared.windows[4],
            ],
        );
        hud.combo_center = Some(combo_center);
        if let Some(resolved) = &resolved_skin {
            hud.combo_skin_scale = resolved.texture_scale;
            hud.combo_break_color = resolved.combo_break_color;
        }
        hud.hit_error_bottom = 8.0;
        let visibility =
            VisibilityTimeline::from_replay(&gameplay, &prepared.beatmap.break_periods);
        let palette = lane_palette(prepared.keys);
        let holds = prepared
            .objects
            .iter()
            .zip(&gameplay.objects)
            .map(|(source, state)| {
                let drop = state.tracking.iter().find_map(|&(t, holding)| {
                    (t >= source.start_time as f64 && !holding).then_some(t)
                });
                let missing = state
                    .head
                    .filter(|p| !p.1.is_hit())
                    .map(|p| p.0)
                    .into_iter()
                    .chain(
                        state
                            .tracking
                            .iter()
                            .find_map(|&(t, holding)| (!holding).then_some(t)),
                    )
                    .chain(state.end.filter(|p| !p.1.is_hit()).map(|p| p.0))
                    .min_by(f64::total_cmp);
                HoldVisual {
                    drop: drop.map(|t| (t, scroll.position_at(t))),
                    missing,
                }
            })
            .collect();
        let show_hit_flash = match format {
            OutputFormat::Gif => config.render.mania.gif.style.SHOW_HIT_FLASH,
            _ => config.render.mania.mp4.style.SHOW_HIT_FLASH,
        };
        let hit_effects = show_hit_flash
            .then(|| super::hit_effects::HitEffects::new(&prepared, &gameplay, &palette, &layout));
        let pixels_per_unit = layout.scroll_length as f64 / time_range;
        let show_sv = match format {
            OutputFormat::Gif => config.render.mania.gif.style.SHOW_SV_LABEL,
            _ => config.render.mania.mp4.style.SHOW_SV_LABEL,
        };
        let sv_labels =
            if show_sv && is_native_mania(&prepared.beatmap) && !prepared.mods.settings.cs_override
            {
                build_sv_changes(
                    &prepared.beatmap.timing_points,
                    prepared.last_end.ceil() as i64,
                )
                .into_iter()
                .map(|(time, sv)| {
                    (
                        scroll.position_at(time as f64),
                        crate::render::text::shared_text_sprite(
                            &format_sv_label(sv),
                            layout.sv_font_size,
                            layout.sv_text_color,
                        ),
                    )
                })
                .collect()
            } else {
                Vec::new()
            };
        let activity = resolved_skin.is_some().then(|| {
            let mut activity = LaneActivity::new(prepared.keys.max(1) as usize);
            activity.record_releases(&gameplay.input.frames);
            for event in &gameplay.events {
                if event.kind == EventKind::Judgement && event.result.is_hit() {
                    let lane = prepared.objects[event.object_id].lane as usize;
                    activity.push_hit(lane, event.time);
                }
            }
            for (object, state) in prepared.objects.iter().zip(&gameplay.objects) {
                if !object.is_long_note {
                    continue;
                }
                let lane = object.lane as usize;
                for (index, &(start, holding)) in state.tracking.iter().enumerate() {
                    if !holding {
                        continue;
                    }
                    let end = state
                        .tracking
                        .get(index + 1)
                        .map_or(gameplay.settlement_time, |p| p.0);
                    let end = state.end.map_or(end, |p| end.min(p.0));
                    activity.push_hold(lane, start, end);
                }
            }
            activity.finish();
            activity
        });
        let barlines = resolved_skin.as_ref().map_or_else(Vec::new, |_| {
            scroll.barlines(&prepared.beatmap, &prepared.objects)
        });
        Ok(Self {
            barlines,
            layout,
            prepared,
            gameplay,
            scroll,
            starts,
            ends,
            max_hold,
            pixels_per_unit,
            track: Arc::new(track),
            palette,
            visibility,
            hud,
            judgement_center,
            sv_labels,
            holds,
            hit_effects,
            resolved_skin,
            activity,
        })
    }
    pub fn draw_frame(&self, target: &mut Img, time: i64) {
        self.draw_to(target, time);
    }
    pub fn draw_frame_with_skin(&self, target: &mut Img, time: i64, skin: Option<&Arc<Skin>>) {
        if let (Some(skin), Some(resolved)) = (skin, self.resolved_skin.as_ref()) {
            let mut skinned = SkinnedImg::new(target, Some(skin), time);
            self.draw_skinned(&mut skinned, skin, resolved, time);
        } else {
            self.draw_frame(target, time);
        }
    }
    pub fn draw_scene(&self, target: &mut FrameSceneBuilder, time: i64) {
        if let (Some(skin), Some(resolved)) = (target.skin().cloned(), self.resolved_skin.as_ref())
        {
            self.draw_skinned(target, &skin, resolved, time);
        } else {
            self.draw_to(target, time);
        }
    }
    pub fn draw_overlay(&self, target: &mut Img, time: i64) {
        self.overlay_to(target, time);
    }
    pub fn draw_overlay_with_skin(&self, target: &mut Img, time: i64, skin: Option<&Arc<Skin>>) {
        let Some(skin) = skin else {
            self.draw_overlay(target, time);
            return;
        };
        let mut skinned = SkinnedImg::new(target, Some(skin), time);
        if let Some(resolved) = self.resolved_skin.as_ref() {
            self.overlay_skinned(&mut skinned, skin, resolved, time);
        } else {
            self.overlay_to(&mut skinned, time);
        }
    }
    pub fn draw_scene_overlay(&self, target: &mut FrameSceneBuilder, time: i64) {
        if let (Some(skin), Some(resolved)) = (target.skin().cloned(), self.resolved_skin.as_ref())
        {
            self.overlay_skinned(target, &skin, resolved, time);
        } else {
            self.overlay_to(target, time);
        }
    }

    fn draw_skinned(
        &self,
        scene: &mut impl OverlayCanvas,
        skin: &Skin,
        resolved: &ManiaResolvedSkin,
        time: i64,
    ) {
        let l = &resolved.layout;
        draw_stage_background(scene, skin, resolved);
        let pos = self.scroll.position_at(time as f64);
        let pressed_mask = self
            .gameplay
            .input_at(time as f64)
            .map_or(0, |input| input.keys);
        let (lo, hi) = visible_pos_window(pos, l, self.pixels_per_unit, self.max_hold);
        let hidden = (self.prepared.mods.fade_in || self.prepared.mods.settings.hidden)
            .then(|| mania_note_cover(&self.visibility, time, l, self.prepared.mods.fade_in));
        let stage = StageFrame {
            skin,
            resolved,
            palette: &self.palette,
            time_ms: time as f64,
            hidden: hidden.as_ref(),
            activity: self.activity.as_ref(),
            show_hit_flash: self.hit_effects.is_some(),
        };
        stage.draw_underlay(
            scene,
            Some(pressed_mask),
            &self.barlines,
            pos,
            self.pixels_per_unit,
        );
        stage.draw(scene, Some(pressed_mask), |scene| {
            for id in self.starts.partition_point(|&p| p < lo)..self.starts.len() {
                if self.starts[id] > hi {
                    break;
                }
                let source = &self.prepared.objects[id];
                let state = &self.gameplay.objects[id];
                let Some(opacity) = note_opacity(state, time as f64) else {
                    continue;
                };
                let lane = source.lane as usize;
                let alpha = (255.0 * opacity).round() as u8;
                let mut color = self.palette[lane];
                color[3] = alpha;
                let mut tint = [255, 255, 255, alpha];
                let start = self.starts[id];
                let head = if source.is_long_note {
                    let visual = &self.holds[id];
                    color = visual.dim(color, time as f64);
                    tint = visual.dim(tint, time as f64);
                    visual.head_position(state, start, pos, time as f64)
                } else {
                    start
                };
                stage.note(
                    scene,
                    source,
                    resolved.note_position(start, head, self.ends[id], pos, self.pixels_per_unit),
                    NoteColors {
                        tint,
                        head: color,
                        body: shade(color),
                    },
                );
            }

            for (position, sprite) in &self.sv_labels {
                let y = resolved.y_at(*position, pos, self.pixels_per_unit);
                if (l.playfield_top..=l.playfield_top + l.playfield_height).contains(&y) {
                    scene.shared_sprite(
                        sprite,
                        (l.playfield_left - l.sv_info_margin_left + l.sv_label_inset).max(0),
                        y - i64::from(sprite.h) / 2,
                    );
                }
            }
        });
    }

    fn overlay_skinned(
        &self,
        scene: &mut impl OverlayCanvas,
        skin: &Skin,
        resolved: &ManiaResolvedSkin,
        time: i64,
    ) {
        let l = &resolved.layout;
        if self.prepared.mods.settings.flashlight {
            scene.flashlight(
                &mania_flashlight(&self.visibility, time, l, l.playfield_left),
                PixelRect {
                    x: 0,
                    y: 0,
                    width: l.image_width,
                    height: l.image_height,
                },
            );
        }
        self.draw_judgements(scene, time, Some((skin, resolved)));
        if let Some(effects) = &self.hit_effects {
            if !self.activity.as_ref().is_some_and(|activity| {
                super::lighting::draw_hits(scene, skin, resolved, activity, time as f64)
            }) {
                effects.draw(scene, time as f64, l);
            }
        }
        hud::draw(
            scene,
            HudLayout {
                width: l.image_width,
                height: l.image_height,
                scale: l.render_scale,
                time_axis: TimeAxis::new(self.prepared.objects[0].start_time),
            },
            &self.gameplay,
            &self.hud,
            time as f64,
            self.prepared
                .last_end
                .max(self.gameplay.settlement_time)
                .ceil() as i64,
        );
    }

    fn draw_to(&self, target: &mut impl OverlayCanvas, time: i64) {
        let l = &self.layout;
        target.shared_sprite(&self.track, l.playfield_left, l.playfield_top);
        let pos = self.scroll.position_at(time as f64);
        let (lo, hi) = visible_pos_window(pos, l, self.pixels_per_unit, self.max_hold);
        let hidden = (self.prepared.mods.fade_in || self.prepared.mods.settings.hidden)
            .then(|| mania_note_cover(&self.visibility, time, l, self.prepared.mods.fade_in));
        let stage_left = l.playfield_left + l.left_panel_width;
        let line = l.playfield_top + l.hit_position_y;
        let y_at = |p: f64| line - ((p - pos) * self.pixels_per_unit).round_ties_even() as i64;
        for id in self.starts.partition_point(|&p| p < lo)..self.starts.len() {
            if self.starts[id] > hi {
                break;
            }
            let source = &self.prepared.objects[id];
            let state = &self.gameplay.objects[id];
            let Some(opacity) = note_opacity(state, time as f64) else {
                continue;
            };
            let lane = source.lane as usize;
            let x = stage_left + l.column_left_offsets[lane] + l.note_side_padding;
            let w = (l.column_widths[lane] - 2 * l.note_side_padding).max(1);
            let mut y = y_at(self.starts[id]);
            let mut color = self.palette[lane];
            color[3] = (255.0 * opacity).round() as u8;
            if source.is_long_note {
                let visual = &self.holds[id];
                y = y_at(visual.head_position(state, self.starts[id], pos, time as f64));
                let end_y = y_at(self.ends[id]);
                color = visual.dim(color, time as f64);
                fill_note(
                    target,
                    x,
                    end_y,
                    w,
                    y - end_y,
                    shade(color),
                    l,
                    hidden.as_ref(),
                );
                // 参考皮肤的长条尾为透明占位，仅保留主体的平直收尾。
            }
            fill_note(
                target,
                x,
                y - l.note_head_height / 2,
                w,
                l.note_head_height,
                color,
                l,
                hidden.as_ref(),
            );
        }
        for (position, sprite) in &self.sv_labels {
            let y = y_at(*position);
            if (l.playfield_top..=l.playfield_top + l.playfield_height).contains(&y) {
                target.shared_sprite(
                    sprite,
                    (l.playfield_left - l.sv_info_margin_left + l.sv_label_inset).max(0),
                    y - i64::from(sprite.h) / 2,
                );
            }
        }
        // 接盘高亮只跟随实际输入，漏击不会触发自动击打动画。
        if let Some(input) = self.gameplay.input_at(time as f64) {
            for lane in 0..self.prepared.keys as usize {
                if input.keys & (1 << lane) == 0 {
                    continue;
                }
                let x = stage_left + l.column_left_offsets[lane];
                let color = self.palette[lane];
                target.fill_rect_size(
                    x,
                    line - scale_px(6.0, l.render_scale),
                    l.column_widths[lane],
                    scale_px(8.0, l.render_scale),
                    [color[0], color[1], color[2], 180],
                );
            }
        }
        if let Some(effects) = &self.hit_effects {
            effects.draw(target, time as f64, l);
        }
    }
    // 每个 Stage 有独立的判定容器，另一侧的判定不能抢占当前舞台的反馈。
    fn draw_judgements(
        &self,
        target: &mut impl OverlayCanvas,
        time: i64,
        skin: Option<(&Skin, &ManiaResolvedSkin)>,
    ) {
        let l = &self.layout;
        let events = self
            .gameplay
            .events_between(time as f64 - super::feedback::LIFETIME, time as f64);
        let half = l.column_widths.len() / 2;
        for (stage, (left, right)) in l.stage_bounds(l.playfield_left).enumerate() {
            let Some(event) = events.iter().rev().find(|e| {
                e.kind == EventKind::Judgement
                    && e.maximum == crate::gameplay::events::HitResult::Perfect
                    && (l.stage_stride.is_none()
                        || self.prepared.objects[e.object_id].lane as usize / half == stage)
            }) else {
                continue;
            };
            let center = [(left + right) / 2, self.judgement_center[1]];
            let age = time as f64 - event.time;
            if let Some((skin, resolved)) = skin {
                if draw_judgement_scene(target, skin, resolved, event.result, center, age) {
                    continue;
                }
            }
            super::feedback::draw(target, event.result, center, l.render_scale, age);
        }
    }

    fn overlay_to(&self, target: &mut impl OverlayCanvas, time: i64) {
        let l = &self.layout;
        if self.prepared.mods.settings.flashlight {
            target.flashlight(
                &mania_flashlight(&self.visibility, time, l, l.playfield_left),
                PixelRect {
                    x: 0,
                    y: 0,
                    width: l.image_width,
                    height: l.image_height,
                },
            );
        }
        self.draw_judgements(target, time, None);
        hud::draw(
            target,
            HudLayout {
                width: l.image_width,
                height: l.image_height,
                scale: l.render_scale,
                time_axis: TimeAxis::new(self.prepared.objects[0].start_time),
            },
            &self.gameplay,
            &self.hud,
            time as f64,
            self.prepared
                .last_end
                .max(self.gameplay.settlement_time)
                .ceil() as i64,
        );
    }
}

struct HoldVisual {
    drop: Option<(f64, f64)>,
    missing: Option<f64>,
}

impl HoldVisual {
    fn head_position(
        &self,
        state: &crate::gameplay::state::ObjectState,
        start: f64,
        current: f64,
        time: f64,
    ) -> f64 {
        if !state
            .head
            .is_some_and(|(t, result)| t <= time && result.is_hit())
        {
            return start;
        }
        // 松键后保留已经吃掉的主体长度，头部从松键位置继续滚动；重接不能把它拉回判定线。
        let consumed = self.drop.filter(|p| p.0 <= time).map_or(current, |p| p.1);
        start.max(consumed)
    }

    fn dim(&self, color: Rgba, time: f64) -> Rgba {
        let Some(at) = self.missing.filter(|&at| at <= time) else {
            return color;
        };
        // LegacyBodyPiece 的 MissingStartTime 一旦设置便不会因重接清空，60ms 内持续变暗。
        let amount = 0.5 * ((time - at) / 60.0).clamp(0.0, 1.0);
        let mut result = darken(color, amount);
        result[3] = color[3];
        result
    }
}

// Legacy HUD 把偏移条固定在屏幕底部；回放舞台为它留出空间，并保留 Miss 穿线的滚动区域。
fn reserve_hud_space(layout: &mut AnimationLayout) {
    let line = layout
        .hit_position_y
        .min(layout.playfield_height - scale_px(44.0, layout.render_scale));
    layout.scroll_length -= layout.hit_position_y - line;
    layout.scroll_length = layout.scroll_length.max(1);
    layout.hit_position_y = line;
    layout.playfield_height -= scale_px(24.0, layout.render_scale);
}

fn note_opacity(state: &crate::gameplay::state::ObjectState, time: f64) -> Option<f64> {
    match state.end {
        Some((at, result)) if at <= time => {
            if result.is_hit() {
                None
            } else {
                let elapsed = (time - at) / 150.0;
                (elapsed < 1.0).then(|| 1.0 - elapsed.powi(2))
            }
        }
        _ => Some(1.0),
    }
}
fn shade(color: Rgba) -> Rgba {
    let mut result = darken(color, 0.5);
    result[3] = color[3];
    result
}

#[allow(clippy::too_many_arguments)]
fn fill_note(
    target: &mut impl OverlayCanvas,
    x: i64,
    y: i64,
    w: i64,
    h: i64,
    color: Rgba,
    layout: &AnimationLayout,
    hidden: Option<&ManiaHidden>,
) {
    let bottom = (y + h).min(layout.playfield_top + layout.playfield_height);
    let top = y.max(layout.playfield_top);
    if bottom <= top {
        return;
    }
    if let Some(hidden) = hidden {
        let mut from = top;
        while from < bottom {
            let alpha = (u16::from(hidden.alpha_at(from)) * u16::from(color[3]) / 255) as u8;
            let mut end = from + 1;
            while end < bottom
                && (u16::from(hidden.alpha_at(end)) * u16::from(color[3]) / 255) as u8 == alpha
            {
                end += 1;
            }
            if alpha > 0 {
                target.fill_rect_size(
                    x,
                    from,
                    w,
                    end - from,
                    [color[0], color[1], color[2], alpha],
                );
            }
            from = end;
        }
    } else {
        target.fill_rect_size(x, top, w, bottom - top, color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        config::{with_config, CoreConfig},
        render::scene::DrawCommand,
        replay::preparation::mania::tests::fixture,
    };
    #[test]
    fn stage_bottom_masks_notes_and_hold_parts_in_replay() {
        use crate::skin::{ManiaColumnAssets, ManiaKeySkinConfig, SkinAnimation, SkinSprite};

        let (prepared, document) = fixture(
            "64,192,1000,128,0,1230:0:0:0:0:\n192,192,1000,1,0,0:0:0:0:",
            &[(0, 0), (1500, 0)],
        );
        let gameplay = crate::gameplay::engine::compile_mania(&prepared, document).unwrap();
        let mut skin = Skin::default();
        let mut config = ManiaKeySkinConfig::new(4);
        config.hit_position = Some(450.0);
        config.column_width = vec![50.0; 4];
        config.column_line_width = vec![0.0; 5];
        config.note_body_style = Some(crate::skin::ManiaNoteBodyStyle::Stretch);
        skin.config.mania_keys.insert(4, config);
        let animation =
            |color| SkinAnimation::single(SkinSprite::new(Arc::new(Img::new(4, 2, color)), false));
        let head = [200, 40, 40, 255];
        let body = [40, 200, 40, 255];
        let tail = [40, 40, 200, 255];
        let mask = [30, 30, 30, 255];
        skin.mania.columns = vec![
            ManiaColumnAssets {
                note: Some(animation(head)),
                note_body: Some(animation(body)),
                note_tail: Some(animation(tail)),
                ..Default::default()
            };
            4
        ];
        let mut bottom = Img::new(200, 480, [0; 4]);
        for x in [25, 75] {
            bottom.set_rect_size(x, 0, 25, 480, mask);
        }
        skin.mania.stage_bottom = Some(SkinSprite::new(Arc::new(bottom), false));
        let skin = Arc::new(skin);
        let plan = ReplayRenderPlan::new_with_skin(
            Arc::new(prepared),
            Arc::new(gameplay),
            None,
            None,
            Some(&skin),
        )
        .unwrap();
        let time = 970;
        let l = &plan.layout;
        let (w, h) = (l.image_width as u32, l.image_height as u32);
        let mut image = Img::new(w, h, [0; 4]);
        plan.draw_frame_with_skin(&mut image, time, Some(&skin));
        let left = (l.playfield_left + l.left_panel_width) as u32;
        let width = l.column_widths[0] as u32;
        let visible_column = |lane| {
            (0..h)
                .map(|y| image.get(left + lane * width + width / 4, y))
                .collect::<Vec<_>>()
        };
        for (lane, expected) in [(0, &[head, body, tail][..]), (1, &[head][..])] {
            let visible = visible_column(lane);
            for color in expected {
                let y = visible
                    .iter()
                    .position(|c| c == color)
                    .expect("透明区应露出对应音符");
                assert_eq!(
                    image.get(left + lane * width + width * 3 / 4, y as u32),
                    mask
                );
            }
        }

        let mut builder = FrameSceneBuilder::new(w, h, time).with_skin(Some(&skin));
        plan.draw_scene(&mut builder, time);
        let scene = builder.finish();
        let sprites: Vec<_> = scene
            .commands
            .iter()
            .filter_map(|cmd| match cmd {
                DrawCommand::TransformedSprite { resource, .. } => Some(&scene.resources[resource]),
                _ => None,
            })
            .collect();
        let bottom = &skin.mania.stage_bottom.as_ref().unwrap().image;
        assert!(Arc::ptr_eq(sprites.last().unwrap(), bottom));
        let colors: Vec<_> = sprites.iter().map(|image| image.get(0, 0)).collect();
        assert_eq!(colors.iter().filter(|&&color| color == head).count(), 2);
        assert!(colors.contains(&body) && colors.contains(&tail));
    }

    #[test]
    fn hold_drop_preserves_consumed_length_and_regrab_does_not_blink_or_restore_tail_cap() {
        let (prepared, document) = fixture(
            "64,192,1000,128,0,3000:0:0:0:0:",
            &[(0, 0), (980, 1), (1500, 0), (1600, 1), (3000, 0), (3400, 0)],
        );
        let gameplay =
            Arc::new(crate::gameplay::engine::compile_mania(&prepared, document).unwrap());
        let prepared = Arc::new(prepared);
        for (format, scale) in [(OutputFormat::Gif, 0.75), (OutputFormat::Mp4, 1.25)] {
            let mut config = CoreConfig::default();
            config.render.mania.gif.SCALE = scale;
            config.render.mania.mp4.SCALE = scale;
            config.render.mania.gif.style.SHOW_HIT_FLASH = false;
            config.render.mania.mp4.style.SHOW_HIT_FLASH = false;
            with_config(Arc::new(config), || {
                let plan = ReplayRenderPlan::with_format(
                    Arc::clone(&prepared),
                    Arc::clone(&gameplay),
                    None,
                    None,
                    format,
                )
                .unwrap();
                let l = &plan.layout;
                let state = &gameplay.objects[0];
                let head = |time: f64| {
                    let position = plan.scroll.position_at(time);
                    let anchor = plan.holds[0].head_position(state, plan.starts[0], position, time);
                    (position - anchor) * plan.pixels_per_unit
                };
                assert_eq!(head(1400.0), 0.0, "按住期间头部固定在判定线");
                assert!(
                    head(1501.0) >= 0.0 && head(1501.0) < scale,
                    "松键时头部不能突然跳到屏幕下方"
                );
                assert!(head(1700.0) > head(1600.0), "重接后已经落下的头部继续滚动");
                assert_eq!(
                    plan.holds[0].dim(plan.palette[0], 1580.0),
                    plan.holds[0].dim(plan.palette[0], 1700.0),
                    "重接不能把断按主体突然点亮"
                );
                let time = 2900;
                let pos = plan.scroll.position_at(time as f64);
                let tail_y = l.playfield_top + l.hit_position_y
                    - ((plan.ends[0] - pos) * plan.pixels_per_unit).round_ties_even() as i64;
                let x = l.playfield_left
                    + l.left_panel_width
                    + l.column_left_offsets[0]
                    + l.column_widths[0] / 2;
                assert!(tail_y > l.playfield_top + l.note_head_height);
                let mut image = Img::new(l.image_width as u32, l.image_height as u32, [0; 4]);
                plan.draw_frame(&mut image, time);
                let background = plan.track.get(
                    (x - l.playfield_left) as u32,
                    (tail_y - 1 - l.playfield_top) as u32,
                );
                assert_eq!(
                    image.get(x as u32, (tail_y - 1) as u32),
                    background,
                    "透明尾部不应多画一个音符头"
                );
                assert_ne!(
                    image.get(x as u32, tail_y as u32),
                    background,
                    "尾部以下仍有长条主体"
                );
            });
        }
    }

    #[test]
    fn flash_switch_uses_own_format_and_cpu_and_scene_share_actual_hit_timing() {
        let (prepared, document) =
            fixture("64,192,1000,1,0", &[(0, 0), (980, 1), (990, 0), (1400, 0)]);
        let gameplay =
            Arc::new(crate::gameplay::engine::compile_mania(&prepared, document).unwrap());
        let prepared = Arc::new(prepared);
        for format in [OutputFormat::Gif, OutputFormat::Mp4] {
            for enabled in [false, true] {
                let mut config = CoreConfig::default();
                config.render.mania.gif.style.SHOW_HIT_FLASH = if format == OutputFormat::Gif {
                    enabled
                } else {
                    !enabled
                };
                config.render.mania.mp4.style.SHOW_HIT_FLASH = if format == OutputFormat::Mp4 {
                    enabled
                } else {
                    !enabled
                };
                with_config(Arc::new(config), || {
                    let plan = ReplayRenderPlan::with_format(
                        Arc::clone(&prepared),
                        Arc::clone(&gameplay),
                        None,
                        None,
                        format,
                    )
                    .unwrap();
                    let l = &plan.layout;
                    for time in [1060, 970, 1180, 1060] {
                        let mut image =
                            Img::new(l.image_width as u32, l.image_height as u32, [0; 4]);
                        plan.draw_frame(&mut image, time);
                        let mut scene = FrameSceneBuilder::new(image.w, image.h, time);
                        plan.draw_scene(&mut scene, time);
                        let flashing = enabled && time == 1060;
                        let scene = scene.finish();
                        assert_eq!(
                            scene.commands.iter().any(|command| matches!(
                                command,
                                DrawCommand::TransformedSprite { additive: true, .. }
                            )),
                            flashing
                        );
                        let x = l.playfield_left
                            + l.left_panel_width
                            + l.column_left_offsets[0]
                            + l.column_widths[0] / 2;
                        let y = l.playfield_top + l.hit_position_y;
                        if time >= 1060 {
                            let base = plan
                                .track
                                .get((x - l.playfield_left) as u32, (y - l.playfield_top) as u32);
                            assert_eq!(image.get(x as u32, y as u32) != base, flashing);
                        }
                    }
                });
            }
        }
    }
    #[test]
    fn hit_disappears_immediately_and_miss_fades_while_scrolling_past_line() {
        use crate::{gameplay::events::HitResult, gameplay::state::ObjectState};
        let hit = ObjectState {
            end: Some((980.0, HitResult::Perfect)),
            ..Default::default()
        };
        assert_eq!(note_opacity(&hit, 979.0), Some(1.0));
        assert_eq!(note_opacity(&hit, 980.0), None);
        let miss = ObjectState {
            end: Some((1100.0, HitResult::Miss)),
            ..Default::default()
        };
        assert_eq!(note_opacity(&miss, 1100.0), Some(1.0));
        assert_eq!(note_opacity(&miss, 1175.0), Some(0.75));
        assert_eq!(note_opacity(&miss, 1250.0), None);

        let (prepared, document) = fixture("64,192,1000,1,0", &[(0, 0), (2000, 0)]);
        let gameplay =
            Arc::new(crate::gameplay::engine::compile_mania(&prepared, document).unwrap());
        let prepared = Arc::new(prepared);
        for scale in [0.75, 1.25] {
            let mut config = CoreConfig::default();
            config.render.mania.gif.SCALE = scale;
            config.render.mania.gif.style.SCROLL_SPEED = 1.0;
            with_config(Arc::new(config), || {
                let plan = ReplayRenderPlan::with_format(
                    Arc::clone(&prepared),
                    Arc::clone(&gameplay),
                    None,
                    None,
                    OutputFormat::Gif,
                )
                .unwrap();
                let l = &plan.layout;
                assert!(
                    plan.judgement_center[1] - plan.hud.combo_center.unwrap()[1]
                        >= scale_px(53.0, scale)
                );
                assert!(l.hit_position_y < l.playfield_height);
                assert!(
                    l.playfield_top + l.playfield_height
                        < l.image_height - scale_px(8.0 + 4.0, scale)
                );
                let time = gameplay.objects[0].end.unwrap().0.ceil() as i64 + 30;
                let mut scene =
                    FrameSceneBuilder::new(l.image_width as u32, l.image_height as u32, time);
                plan.draw_scene(&mut scene, time);
                assert!(scene.finish().commands.iter().any(|command| matches!(command, DrawCommand::Rectangle { rect, color } if rect.y + rect.height > (l.playfield_top + l.hit_position_y) as f32 && color[3] > 0 && color[3] < 255)), "Miss 穿过判定线后仍然可见并逐渐淡出");
            });
        }
    }
    #[test]
    fn skin_positions_scale_per_format_and_gpu_keeps_judgements_as_geometry() {
        let (prepared, document) = fixture("64,192,1000,1,0", &[(0, 0), (1000, 1), (1400, 0)]);
        let gameplay =
            Arc::new(crate::gameplay::engine::compile_mania(&prepared, document).unwrap());
        let prepared = Arc::new(prepared);
        for (format, scale) in [(OutputFormat::Gif, 0.75), (OutputFormat::Mp4, 1.25)] {
            let mut config = CoreConfig::default();
            config.render.mania.gif.SCALE = if format == OutputFormat::Gif {
                scale
            } else {
                2.0
            };
            config.render.mania.mp4.SCALE = if format == OutputFormat::Mp4 {
                scale
            } else {
                3.0
            };
            config.skin.MANIA.KEYS_4.COMBO_POSITION = 123;
            config.skin.MANIA.KEYS_4.SCORE_POSITION = 205;
            with_config(Arc::new(config), || {
                let plan = ReplayRenderPlan::with_format(
                    Arc::clone(&prepared),
                    Arc::clone(&gameplay),
                    None,
                    None,
                    format,
                )
                .unwrap();
                assert_eq!(plan.layout.render_scale, scale);
                assert_eq!(
                    plan.hud.combo_center.unwrap()[1],
                    plan.layout.playfield_top + scale_px(123.0 / 480.0 * 384.0, scale)
                );
                assert_eq!(
                    plan.judgement_center[1],
                    plan.layout.playfield_top + scale_px(205.0 / 480.0 * 384.0, scale)
                );
                let mut image = Img::new(
                    plan.layout.image_width as u32,
                    plan.layout.image_height as u32,
                    [0; 4],
                );
                let mut scene = FrameSceneBuilder::new(image.w, image.h, 1100);
                super::super::feedback::draw(
                    &mut image,
                    crate::gameplay::events::HitResult::Perfect,
                    plan.judgement_center,
                    scale,
                    100.0,
                );
                super::super::feedback::draw(
                    &mut scene,
                    crate::gameplay::events::HitResult::Perfect,
                    plan.judgement_center,
                    scale,
                    100.0,
                );
                let scene = scene.finish();
                assert!(scene.resources.is_empty(), "判定由代码绘制，不上传皮肤图片");
                for command in scene.commands.iter() {
                    let DrawCommand::Rectangle { rect, color } = command else {
                        panic!("判定应由几何图元组成")
                    };
                    assert!(image.get(rect.x as u32, rect.y as u32)[3] > 0);
                    assert!(color[3] > 0);
                }
                let center = plan.hud.combo_center.unwrap();
                let mut overlay = Img::new(image.w, image.h, [0; 4]);
                plan.draw_overlay(&mut overlay, 1100);
                assert!(
                    (center[1] - 12..center[1] + 12).any(|y| (center[0] - 12..center[0] + 12)
                        .any(|x| overlay.get(x as u32, y as u32)[3] > 0))
                );
            });
        }
    }

    #[test]
    fn held_note_keeps_combo_untinted_and_uses_legacy_judgement_frames_after_seek() {
        use crate::skin::{ManiaKeySkinConfig, SkinAnimation, SkinSprite};
        let (prepared, document) = fixture(
            "64,192,1000,128,0,1800:0:0:0:0:",
            &[(0, 0), (1000, 1), (1800, 0), (2000, 0)],
        );
        let gameplay = crate::gameplay::engine::compile_mania(&prepared, document).unwrap();
        let mut skin = Skin::default();
        let mut config = ManiaKeySkinConfig::new(4);
        config.combo_position = Some(140.0);
        config.score_position = Some(180.0);
        config.colour_hold = Some([255, 180, 0, 255]);
        skin.config.mania_keys.insert(4, config);
        let sprite = || SkinSprite::new(Arc::new(Img::new(12, 10, [255; 4])), false);
        let digit = sprite();
        skin.common.combo_digits.digits[1] = Some(digit.clone());
        let frames = [sprite(), sprite()];
        skin.mania.hit_300g = Some(SkinAnimation::new(frames.to_vec(), Some(5.0)));
        let skin = Arc::new(skin);
        let plan = ReplayRenderPlan::new_with_skin(
            Arc::new(prepared),
            Arc::new(gameplay),
            None,
            None,
            Some(&skin),
        )
        .unwrap();
        let layout = &plan.layout;
        for (time, index) in [(1060, 1), (1110, 0), (1060, 1)] {
            let mut builder =
                FrameSceneBuilder::new(layout.image_width as u32, layout.image_height as u32, time)
                    .with_skin(Some(&skin));
            plan.draw_scene_overlay(&mut builder, time);
            let scene = builder.finish();
            assert!(scene.commands.iter().any(|command| matches!(command,
                DrawCommand::TransformedSprite{resource,color,size,..} if Arc::ptr_eq(&scene.resources[resource], &digit.image)
                && *color == [255;4] && size[1] > 10.0 * layout.playfield_height as f32 / 768.0
            )));
            let expected_y = layout.playfield_top
                + scale_px(180.0 / 480.0 * MANIA_PLAYFIELD_HEIGHT, layout.render_scale);
            assert!(scene.commands.iter().any(|command| matches!(command,
                DrawCommand::TransformedSprite{resource,position,..} if Arc::ptr_eq(&scene.resources[resource],&frames[index].image) && position[1] == expected_y as f32
            )));
        }
    }
}

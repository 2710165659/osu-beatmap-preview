//! 参考 lazer 的 OsuAutoGenerator 生成位置帧，自动预览与回放共享光标绘制。

mod legacy;
pub(super) mod particles;
mod trail;

use std::sync::{Arc, OnceLock};

use crate::domain::shared::slider_path::path_position_at;
use crate::render::canvas::Img;
use crate::render::visibility::AutoplayPath;
use crate::storyboard::eval::apply_easing_f64;

use super::context::{stacked_position, to_frame_point, RenderCache, RenderContext};
use super::slider::get_slider_render_data;

#[derive(Clone, Copy)]
struct Frame {
    time: f64,
    position: [f64; 2],
    actions: u32,
    key_up: bool,
}

pub struct AutoplayCache(OnceLock<AutoplayCursor>);

impl Default for AutoplayCache {
    fn default() -> Self {
        Self::new()
    }
}

impl AutoplayCache {
    pub fn new() -> Self {
        Self(OnceLock::new())
    }

    /// 等最终画布布局就绪后构建，CPU 多线程导出共享同一份轨迹与精灵。
    pub fn get(&self, context: &RenderContext) -> &AutoplayCursor {
        self.0.get_or_init(|| AutoplayCursor::new(context))
    }
}

pub struct AutoplayCursor {
    frames: Vec<Frame>,
    animations: Vec<Click>,
    trail: trail::TrailCache,
    user_size: f64,
    scale: f64,
    sprites: Vec<OnceLock<Arc<Img>>>,
    rate: f64,
}

struct Click {
    time: f64,
    pressed: bool,
    argon_from: f64,
    legacy_from: f64,
}

impl AutoplayCursor {
    /// 回放只替换轨迹与按键来源，精灵、弹性缩放和拖尾仍复用 Autoplay 的绘制实现。
    #[cfg(feature = "replay")]
    pub fn from_replay(
        context: &RenderContext,
        input: &crate::replay::ReplayTimeline,
        failure: Option<f64>,
    ) -> Self {
        let frames: Vec<_> = input
            .frames
            .iter()
            .map(|frame| {
                let point = to_frame_point(
                    frame.cursor[0] as f64,
                    frame.cursor[1] as f64,
                    &context.frame_layout,
                );
                let actions = crate::replay::timeline::standard_actions(frame.keys);
                Frame {
                    time: frame.time_ms as f64,
                    position: [point.0, point.1],
                    actions,
                    key_up: false,
                }
            })
            .collect();
        let mut cursor = Self {
            frames,
            animations: Vec::new(),
            trail: Default::default(),
            user_size: context.style.cursor_scale,
            scale: context.cursor_scale(),
            sprites: cursor_sprites(),
            rate: context.spinner_rate,
        };
        let mut previous = 0;
        for index in 0..cursor.frames.len() {
            let Frame { time, actions, .. } = cursor.frames[index];
            if failure.is_some_and(|end| time >= end) {
                break;
            }
            // 左右键交叠时每次新按下都重播放大，最后一个键松开才收缩。
            if actions & !previous != 0 || (actions == 0 && previous != 0) {
                cursor.click(time, actions != 0);
            }
            previous = actions;
        }
        if let Some(time) = failure {
            cursor.click(time, false);
        }
        cursor
    }

    fn new(context: &RenderContext) -> Self {
        let scale = context.frame_layout.scale;
        let mut cursor = Self {
            frames: Vec::new(),
            animations: Vec::new(),
            trail: Default::default(),
            user_size: context.style.cursor_scale,
            scale: context.cursor_scale(),
            sprites: if context.show_cursor {
                cursor_sprites()
            } else {
                Vec::new()
            },
            rate: context.spinner_rate,
        };
        let Some(first) = context.hit_objects.first() else {
            return cursor;
        };
        let initial = to_frame_point(256.0, 500.0, &context.frame_layout);
        cursor.add(
            first.start_time as f64 - 1500.0,
            [initial.0, initial.1],
            false,
            false,
        );
        let mut events = Vec::new();
        let mut cache = RenderCache::default();
        let rate = context.spinner_rate;
        let delay = 1000.0 / 60.0 * rate;
        let spin_center = to_frame_point(256.0, 192.0, &context.frame_layout);
        let spin_center = [spin_center.0, spin_center.1];
        let radius = 50.0 * scale;
        for (index, object) in context.hit_objects.iter().enumerate() {
            let start = object.start_time as f64;
            let end = object.end_time.max(object.start_time) as f64;
            let spinner = object.hit_type & 8 != 0;
            let slider = object.hit_type & 2 != 0 && !spinner;
            // 无需旋转即可完成的短转盘与官方生成器一致，不改变光标位置。
            let rpm = if context.spinner_od < 5.0 {
                90.0 + 12.0 * context.spinner_od
            } else {
                150.0 + 15.0 * (context.spinner_od - 5.0)
            };
            if spinner && (rpm / 60.0 * (end - start) / 1000.0 + 0.0001) < 1.0 {
                continue;
            }
            let last = *cursor.frames.last().unwrap();
            let world = stacked_position(object, &context.settings);
            let point = to_frame_point(world.0, world.1, &context.frame_layout);
            let (target, direction, ease_in) = if spinner {
                spinner_entry(last.position, spin_center, radius)
            } else {
                ([point.0, point.1], 1.0, false)
            };
            // 100ms 是实际时间，倍速后换回谱面时间；物件间采用默认 Out 二次缓动。
            let wait = start - (context.settings.preempt_ms as f64 - 100.0 * rate).max(0.0);
            if wait > last.time {
                cursor.add(wait, last.position, last.actions != 0, false);
            }
            let last_index = cursor.frames.len() - 1;
            let mut last = cursor.frames[last_index];
            if start >= last.time {
                if last.key_up && wait <= last.time && last_index > 0 {
                    let previous = cursor.frames[last_index - 1];
                    last.position = eased(
                        previous.time,
                        start,
                        last.time,
                        last.position,
                        target,
                        ease_in,
                    );
                    cursor.frames[last_index].position = last.position;
                }
                let mut time = last.time + delay;
                while time < start {
                    cursor.add(
                        time.floor(),
                        eased(last.time, start, time, last.position, target, ease_in),
                        last.actions != 0,
                        false,
                    );
                    time += delay;
                }
            }
            let release = end + 50.0 + if spinner { 1.0 } else { 0.0 };
            let insertion = cursor.frames.partition_point(|frame| frame.time <= start);
            // 重叠时较新的物件优先；保留它结束之后的旧物件帧，避免整条长滑条丢失。
            if insertion > 0 && cursor.frames[insertion - 1].actions != 0 {
                let end_index = cursor.frames.partition_point(|frame| frame.time <= release);
                cursor.frames.drain(insertion..end_index);
            }
            cursor.add(start, target, true, false);
            if context.show_cursor {
                events.push((start, true));
            }
            let mut end_position = target;
            if slider {
                let data = get_slider_render_data(&mut cache, context, index);
                let spans = object.slider_repeats.max(1) as f64;
                let position = |time: f64| {
                    let progress = if end > start {
                        (time - start) / (end - start) * spans
                    } else {
                        spans
                    };
                    let span = progress.floor();
                    let fraction = progress - span;
                    let fraction = if (span as u64).is_multiple_of(2) {
                        fraction
                    } else {
                        1.0 - fraction
                    };
                    let point = path_position_at(&data.timing_path, fraction);
                    [point.0, point.1]
                };
                let mut time = start + delay;
                while time < end {
                    cursor.add(time, position(time), true, false);
                    time += delay;
                }
                end_position = position(end);
                cursor.add(end, end_position, true, false);
            } else if spinner {
                let angle = (target[1] - spin_center[1]).atan2(target[0] - spin_center[0]);
                let position = |time: f64| {
                    let angle = angle + (time - start) / rate * direction * 0.05;
                    [
                        spin_center[0] + radius * angle.cos(),
                        spin_center[1] + radius * angle.sin(),
                    ]
                };
                let mut time = start + delay;
                while time < end {
                    cursor.add(time.floor(), position(time), true, false);
                    time += delay;
                }
                end_position = position(end);
                cursor.add(end, end_position, true, false);
            }
            if cursor.frames.last().unwrap().time <= release {
                cursor.add(release, end_position, false, true);
            }
        }
        if context.show_cursor {
            events.extend(
                cursor
                    .frames
                    .iter()
                    .filter(|frame| frame.key_up)
                    .map(|frame| (frame.time, false)),
            );
            events.sort_by(|a, b| a.0.total_cmp(&b.0));
            for (time, pressed) in events {
                cursor.click(time, pressed);
            }
        }
        cursor
    }

    /// 通常顺序追加为 O(1)，只有重叠物件需要插入已有的未来帧。
    fn add(&mut self, time: f64, position: [f64; 2], held: bool, key_up: bool) {
        let frame = Frame {
            time,
            position,
            actions: u32::from(held),
            key_up,
        };
        if self.frames.last().is_none_or(|last| last.time <= time) {
            self.frames.push(frame);
        } else {
            let index = self.frames.partition_point(|frame| frame.time <= time);
            self.frames.insert(index, frame);
        }
    }

    /// 查询无状态、O(log n)，跳转、乱序导出和不同帧率得到相同位置。
    pub fn position_at(&self, time: i64) -> Option<[f64; 2]> {
        self.position_at_f64(time as f64)
    }

    fn position_at_f64(&self, time: f64) -> Option<[f64; 2]> {
        let first = self.frames.first()?;
        if time < first.time {
            return None;
        }
        let index = self.frames.partition_point(|frame| frame.time <= time) - 1;
        let from = self.frames[index];
        let Some(to) = self.frames.get(index + 1) else {
            return Some(from.position);
        };
        Some(lerp(
            from.position,
            to.position,
            ((time - from.time) / (to.time - from.time)).clamp(0.0, 1.0),
        ))
    }

    fn click(&mut self, time: f64, pressed: bool) {
        self.animations.push(Click {
            time,
            pressed,
            argon_from: if pressed {
                1.0
            } else {
                self.expansion_at(time)
            },
            legacy_from: if pressed {
                1.0
            } else {
                self.legacy_expansion_at(time)
            },
        });
    }

    fn click_at(&self, time: f64) -> Option<&Click> {
        let end = self.animations.partition_point(|event| event.time <= time);
        self.animations[..end].last()
    }

    fn expansion_at(&self, time: f64) -> f64 {
        let Some(click) = self.click_at(time) else {
            return 1.0;
        };
        // 光标变换沿用游玩时钟，只有 CursorTrail 使用独立的实际时间。
        let progress = ((time - click.time) / 400.0).clamp(0.0, 1.0);
        let easing = apply_easing_f64(if click.pressed { 26 } else { 4 }, progress);
        let to = if click.pressed { 1.2 } else { 1.0 };
        click.argon_from + (to - click.argon_from) * easing
    }

    pub fn sprite_at(&self, time: i64) -> Option<&Arc<Img>> {
        self.sprite_for_expansion(self.expansion_at(time as f64))
    }

    fn sprite_for_expansion(&self, expansion: f64) -> Option<&Arc<Img>> {
        let index = ((expansion - 0.9) * 100.0).round().clamp(0.0, 50.0) as usize;
        // 按 0.01 量化，换用皮肤主光标时无需生成 Argon 精灵。
        Some(
            self.sprites
                .get(index)?
                .get_or_init(|| Arc::new(argon_sprite(self.scale, 0.9 + index as f64 * 0.01))),
        )
    }

    /// Argon 的拖影以贴图宽度的 0.16 倍为间距，按实际时间四次方淡出。
    fn visit_trail(
        &self,
        time: f64,
        cursor: Option<&legacy::Cursor<'_>>,
        mut draw: impl FnMut([f64; 2], f64, u8),
    ) {
        if self.sprites.is_empty() {
            return;
        }
        let width = 2.0 * self.scale;
        let duration = 300.0 * self.rate;
        self.trail.visit(
            &self.frames,
            width * 0.16,
            time,
            duration,
            false,
            |point, born| {
                let remaining = (1.0 - (time - born) / duration).clamp(0.0, 1.0);
                let alpha = (204.0 * remaining.powi(4)).round() as u8;
                if alpha > 0 {
                    let expansion =
                        cursor.map_or_else(|| self.expansion_at(born), |c| c.expansion(born));
                    draw(point, width * expansion, alpha);
                }
            },
        );
    }

    pub(crate) fn draw<T: crate::render::shared::draw::OverlayCanvas>(
        &self,
        target: &mut T,
        time: f64,
        context: &RenderContext,
        position: Option<[f64; 2]>,
        tracking: impl Fn(usize, f64) -> bool,
        fallback: impl FnOnce(&mut T, &Arc<Img>, f64, f64),
    ) {
        if self.sprites.is_empty() {
            return;
        }
        let skin = target.skin().cloned();
        let cursor = skin
            .as_deref()
            .map(|skin| legacy::Cursor::new(self, skin, time));
        if let Some(cursor) = cursor.as_ref().filter(|cursor| cursor.has_trail()) {
            cursor.draw_trail(target);
        } else {
            let sprite = argon_trail();
            self.visit_trail(time, cursor.as_ref(), |point, width, alpha| {
                let mut spec =
                    crate::render::skin::centered(point.map(|v| v as f32), [width as f32; 2]);
                spec.color[3] = alpha;
                spec.additive = true;
                target.skin_sprite(sprite, spec);
            });
        }
        if let (Some(sources), Some(skin)) = (&context.cursor_particles, skin.as_deref()) {
            sources.draw(
                target,
                skin,
                self,
                time,
                context.frame_layout.scale,
                tracking,
            );
        }
        let Some([x, y]) = position else {
            return;
        };
        if let Some(cursor) = cursor.as_ref().filter(|cursor| cursor.has_cursor()) {
            cursor.draw(target, [x as f32, y as f32]);
        } else if let Some(sprite) = self.sprite_for_expansion(
            cursor
                .as_ref()
                .map_or_else(|| self.expansion_at(time), |c| c.expansion(time)),
        ) {
            fallback(target, sprite, x, y);
        }
    }

    /// 游戏每次鼠标更新用 120ms 的 Out 插值。固定按实际时间 60Hz 预计算，
    /// 复现默认跟随延迟，同时避免渲染帧率、乱序查询和 seek 改变光圈位置。
    pub fn flashlight_path(&self, rate: f64) -> AutoplayPath {
        self.flashlight_path_with_delay(rate, 120.0)
    }

    /// 回放允许自定义 FL 跟随延迟；固定步长保证 seek 和输出帧率不影响结果。
    pub fn flashlight_path_with_delay(&self, rate: f64, delay: f64) -> AutoplayPath {
        let Some(first) = self.frames.first() else {
            return AutoplayPath::new(Vec::new(), 0.0);
        };
        let step = 1000.0 / 60.0 * rate;
        let mut position = first.position;
        let mut points = vec![(first.time, position)];
        let end = self.frames.last().unwrap().time + 1200.0 * rate;
        let progress = 1.0 - (1.0 - (step / rate / delay).min(1.0)).powi(2);
        let mut time = first.time + step;
        while time < end {
            position = lerp(position, self.position_at_f64(time).unwrap(), progress);
            points.push((time, position));
            time += step;
        }
        points.push((end, self.frames.last().unwrap().position));
        AutoplayPath::new(points, 0.0)
    }
}

/// 默认拖影使用程序化软边光点，避免密集采样时出现实心白线。
fn argon_trail() -> &'static crate::skin::SkinSprite {
    static SPRITE: OnceLock<crate::skin::SkinSprite> = OnceLock::new();
    SPRITE.get_or_init(|| {
        let mut image = Img::new(10, 10, [0; 4]);
        for y in 0..10 {
            for x in 0..10 {
                let r2 = ((x as f64 - 4.5).powi(2) + (y as f64 - 4.5).powi(2)) / 25.0;
                let alpha = (170.0 * (1.0 - r2).max(0.0).powi(3)) as u8;
                image.put(x, y, [255, 255, 255, alpha]);
            }
        }
        crate::skin::SkinSprite::new(Arc::new(image), false)
    })
}

fn cursor_sprites() -> Vec<OnceLock<Arc<Img>>> {
    (0..=50).map(|_| OnceLock::new()).collect()
}

/// Argon Pro 继承 ArgonCursor：渐变粗环、白色细边、暗色填充和发光中心。
/// 点击仅缩放外环，中心点与光晕保持固定大小。
fn argon_sprite(scale: f64, expansion: f64) -> Img {
    let side = (68.0 * scale).ceil().max(1.0) as u32;
    let mut image = Img::new(side, side, [0, 0, 0, 0]);
    let center = side as f64 / 2.0;
    let radius = 14.0 * scale * expansion;
    let border = 6.0 * scale * expansion;
    let white_border = 2.0 * scale * expansion;
    for y in 0..side {
        for x in 0..side {
            let distance = (x as f64 + 0.5 - center).hypot(y as f64 + 0.5 - center);
            let outer = (radius - distance + 0.5).clamp(0.0, 1.0);
            if outer > 0.0 {
                image.blend_px(x as i64, y as i64, [101, 39, 57, (102.0 * outer) as u8]);
                let ring = outer * (distance - (radius - border) + 0.5).clamp(0.0, 1.0);
                let gradient =
                    ((y as f64 + 0.5 - center + radius) / (radius * 2.0)).clamp(0.0, 1.0);
                image.blend_px(
                    x as i64,
                    y as i64,
                    [
                        (252.0 - 65.0 * gradient) as u8,
                        (97.0 - 71.0 * gradient) as u8,
                        (143.0 - 78.0 * gradient) as u8,
                        (255.0 * ring) as u8,
                    ],
                );
                let edge = outer * (distance - (radius - white_border) + 0.5).clamp(0.0, 1.0);
                image.blend_px(x as i64, y as i64, [255, 255, 255, (204.0 * edge) as u8]);
            }
            // 用平滑径向衰减近似游戏 EdgeEffect 的 20px Glow。
            let glow = (1.0 - ((distance / scale - 2.8) / 20.0).clamp(0.0, 1.0)).powi(3);
            image.blend_px(x as i64, y as i64, [171, 255, 255, (100.0 * glow) as u8]);
        }
    }
    image.fill_circle_aa(center, center, 2.8 * scale, [255, 255, 255, 255]);
    image
}

fn lerp(from: [f64; 2], to: [f64; 2], progress: f64) -> [f64; 2] {
    std::array::from_fn(|axis| from[axis] + (to[axis] - from[axis]) * progress)
}

fn eased(start: f64, end: f64, time: f64, from: [f64; 2], to: [f64; 2], ease_in: bool) -> [f64; 2] {
    let progress = if end > start {
        ((time - start) / (end - start)).clamp(0.0, 1.0)
    } else {
        1.0
    };
    lerp(
        from,
        to,
        if ease_in {
            progress * progress
        } else {
            1.0 - (1.0 - progress).powi(2)
        },
    )
}

/// 转盘外从切线方向进入；内部从最近的圆周点开始，中心位置单独处理。
fn spinner_entry(previous: [f64; 2], center: [f64; 2], radius: f64) -> ([f64; 2], f64, bool) {
    let delta = [center[0] - previous[0], center[1] - previous[1]];
    let distance = delta[0].hypot(delta[1]);
    if distance > radius {
        let angle = (radius / distance).asin();
        // 保留参考生成器的顺序更新方式，使入场方向与其保持一致。
        let x = delta[0] * angle.cos() - delta[1] * angle.sin();
        let y = x * angle.sin() + delta[1] * angle.cos();
        let length = x.hypot(y);
        let tangent = (distance * distance - radius * radius).sqrt();
        (
            [
                previous[0] + x / length * tangent,
                previous[1] + y / length * tangent,
            ],
            -1.0,
            true,
        )
    } else if distance > 0.0 {
        (
            [
                center[0] - delta[0] * radius / distance,
                center[1] - delta[1] * radius / distance,
            ],
            1.0,
            false,
        )
    } else {
        ([center[0], center[1] - radius], 1.0, false)
    }
}

#[cfg(test)]
mod tests {
    use super::super::context::{
        apply_standard_object_mods, build_video_render_context, standard_objects,
    };
    use super::*;
    use crate::domain::mods::{parse_mods, ModSettings};
    use crate::domain::parser::parse_beatmap_bytes;
    use crate::domain::shared::time_selection::TimeAxis;
    use crate::render::geometry::OutputFormat;

    fn context(objects: &str, mods: &ModSettings) -> RenderContext {
        context_with_cursor(objects, mods, true)
    }

    fn context_with_cursor(objects: &str, mods: &ModSettings, show_cursor: bool) -> RenderContext {
        let text = format!("osu file format v14\n[General]\nMode:0\n[Difficulty]\nCircleSize:4\nApproachRate:5\nOverallDifficulty:5\nSliderMultiplier:1.4\nSliderTickRate:1\n[TimingPoints]\n0,500,4,1,0,100,1,0\n[HitObjects]\n{objects}\n");
        let beatmap = parse_beatmap_bytes(text.as_bytes()).unwrap();
        let objects = apply_standard_object_mods(standard_objects(&beatmap).unwrap(), Some(mods));
        let mut config = (*crate::config::current()).clone();
        config.render.standard.mp4.style.SHOW_CURSOR = show_cursor;
        crate::config::with_config(std::sync::Arc::new(config), || {
            build_video_render_context(
                &beatmap,
                objects,
                Some(mods),
                TimeAxis::new(0),
                OutputFormat::Mp4,
            )
        })
    }

    #[test]
    fn cursor_hits_circles_waits_and_supports_out_of_order_queries() {
        let mods = parse_mods(&["HR".into()]).unwrap();
        let context = context("100,100,1000,1,0\n400,200,4000,1,0", &mods);
        // HR 将 CS4 调整至 5.2；光标倍率不应包含判定半径的 1.00041 补偿。
        assert!((context.cursor_scale() / context.frame_layout.scale - 0.8748).abs() < 1e-6);
        let cursor = context.autoplay.as_ref().unwrap().get(&context);
        for index in [1, 0, 1] {
            let object = &context.hit_objects[index];
            let point = stacked_position(object, &context.settings);
            let expected = to_frame_point(point.0, point.1, &context.frame_layout);
            assert_eq!(
                cursor.position_at(object.start_time),
                Some([expected.0, expected.1])
            );
        }
        assert_eq!(cursor.position_at(2000), cursor.position_at(1000));
        assert!(cursor.position_at(-1000).is_none());
        assert!(std::ptr::eq(
            cursor,
            context.autoplay.as_ref().unwrap().get(&context)
        ));
    }

    #[test]
    fn slider_reverses_and_overlap_prioritises_new_circle() {
        let mods = ModSettings::new();
        let context = context("100,192,1000,2,0,L|400:192,2,300\n250,100,1500,1,0", &mods);
        let cursor = context.autoplay.as_ref().unwrap().get(&context);
        let circle = to_frame_point(250.0, 100.0, &context.frame_layout);
        assert_eq!(cursor.position_at(1500), Some([circle.0, circle.1]));
        let object = &context.hit_objects[0];
        let point = to_frame_point(100.0, 192.0, &context.frame_layout);
        let end = cursor.position_at(object.end_time).unwrap();
        assert!((end[0] - point.0).abs() < 0.001);
        assert!((end[1] - point.1).abs() < 0.001);
    }

    #[test]
    fn spinner_rotation_uses_real_time_and_scaled_radius() {
        let mods = parse_mods(&["DT".into()]).unwrap();
        let context = context("256,192,1000,8,0,3000", &mods);
        let cursor = context.autoplay.as_ref().unwrap().get(&context);
        let center = to_frame_point(256.0, 192.0, &context.frame_layout);
        let position = cursor.position_at(2000).unwrap();
        let radius = (position[0] - center.0).hypot(position[1] - center.1);
        assert!((radius - 50.0 * context.frame_layout.scale).abs() < 0.001);
        assert!(cursor
            .frames
            .windows(2)
            .all(|pair| pair[0].time <= pair[1].time));
        assert!(cursor.frames.len() < 300);
    }

    #[test]
    fn cursor_config_is_independent_for_each_output_format() {
        let beatmap = parse_beatmap_bytes(b"osu file format v14\n[General]\nMode:0\n[Difficulty]\nCircleSize:4\n[TimingPoints]\n0,500,4,1,0,100,1,0\n[HitObjects]\n100,100,1000,1,0\n").unwrap();
        let formats = [OutputFormat::Png, OutputFormat::Gif, OutputFormat::Mp4];
        for enabled_format in formats {
            let mut config = crate::config::CoreConfig::default();
            config.render.standard.png.SCALE = 0.75;
            config.render.standard.gif.style.GAMEPLAY_CURSOR_SIZE = 1.25;
            config.render.standard.gif.style.AUTO_CURSOR_SIZE = false;
            config.render.standard.mp4.style.GAMEPLAY_CURSOR_SIZE = 0.8;
            config.render.standard.png.style.SHOW_CURSOR = enabled_format == OutputFormat::Png;
            config.render.standard.gif.style.SHOW_CURSOR = enabled_format == OutputFormat::Gif;
            config.render.standard.mp4.style.SHOW_CURSOR = enabled_format == OutputFormat::Mp4;
            crate::config::with_config(std::sync::Arc::new(config), || {
                for format in formats {
                    let context = build_video_render_context(
                        &beatmap,
                        standard_objects(&beatmap).unwrap(),
                        None,
                        TimeAxis::new(0),
                        format,
                    );
                    let expected = match format {
                        OutputFormat::Png => 0.75 * 1.026,
                        OutputFormat::Gif => 1.25,
                        OutputFormat::Mp4 => 0.8 * 1.026,
                    };
                    assert!((context.cursor_scale() - 0.8 * expected).abs() < 1e-6);
                    assert_eq!(context.show_cursor, format == enabled_format);
                    assert_eq!(context.autoplay.is_some(), format == enabled_format);
                }
            });
        }
    }

    #[test]
    fn disabled_cursor_does_not_allocate_cursor_cache() {
        assert!(
            context_with_cursor("100,100,1000,1,0", &ModSettings::new(), false)
                .autoplay
                .is_none()
        );
    }

    #[test]
    fn trail_fades_stops_and_is_independent_of_query_order() {
        let mods = ModSettings::new();
        let context = context("100,192,1000,1,0\n400,192,2000,1,0", &mods);
        let cursor = context.autoplay.as_ref().unwrap().get(&context);
        let collect = |time| {
            let mut lines = Vec::new();
            cursor.visit_trail(time as f64, None, |position, width, alpha| {
                lines.push((position, width, alpha));
            });
            lines
        };
        let moving = collect(1900);
        assert!(!moving.is_empty());
        assert!(moving.iter().all(|line| line.2 <= 204 && line.1 > 0.0));
        assert!(moving.first().unwrap().2 > moving.last().unwrap().2);
        assert!(collect(2500).is_empty());
        assert_eq!(collect(1900), moving);
        assert!(collect(-1000).is_empty());
        let fl = parse_mods(&["FL".into()]).unwrap();
        let hidden = context_with_cursor("100,192,1000,1,0\n400,192,2000,1,0", &fl, false);
        let mut count = 0;
        hidden
            .autoplay
            .as_ref()
            .unwrap()
            .get(&hidden)
            .visit_trail(1900.0, None, |_, _, _| count += 1);
        assert_eq!(count, 0);
    }

    #[test]
    fn click_expands_outer_ring_and_release_contracts_it() {
        let mods = ModSettings::new();
        let context = context("100,192,1000,2,0,L|400:192,1,300", &mods);
        let cursor = context.autoplay.as_ref().unwrap().get(&context);
        assert_eq!(cursor.expansion_at(999.0), 1.0);
        assert!((cursor.expansion_at(1400.0) - 1.2).abs() < 0.00001);
        let release = context.hit_objects[0].end_time as f64 + 50.0;
        assert!((cursor.expansion_at(release + 400.0) - 1.0).abs() < 0.00001);
        let before = cursor.sprite_at(999).unwrap();
        let pressed = cursor.sprite_at(1400).unwrap();
        assert_ne!(before.data, pressed.data);
        assert_eq!(before.get(before.w / 2, before.h / 2), [255, 255, 255, 255]);
        assert_eq!(
            pressed.get(pressed.w / 2, pressed.h / 2),
            [255, 255, 255, 255]
        );
    }

    #[cfg(feature = "replay")]
    #[test]
    fn replay_restarts_expansion_on_second_button_and_contracts_on_last_release() {
        use crate::replay::{ReplayFrame, ReplayTimeline};
        let ctx = context("100,100,1000,1,0", &parse_mods(&["DT".into()]).unwrap());
        let input = ReplayTimeline::new(
            [(0, 1), (100, 3), (125, 2), (150, 0)]
                .into_iter()
                .enumerate()
                .map(|(sequence, (time_ms, keys))| ReplayFrame {
                    time_ms,
                    keys,
                    sequence,
                    delta_ms: 0,
                    cursor: [100.0; 2],
                })
                .collect(),
        );
        let cursor = AutoplayCursor::from_replay(&ctx, &input, None);
        for (time, expected) in [(100., 1.), (150., 1.225), (200., 1.05625), (250., 1.)] {
            assert!((cursor.legacy_expansion_at(time) - expected).abs() < 1e-6);
        }
    }

    #[test]
    fn legacy_cursor_keeps_middle_fixed_and_uses_the_active_trail_mode() {
        use crate::render::scene::{DrawCommand, FrameSceneBuilder};
        use crate::skin::{Skin, SkinSprite};
        let ctx = context("100,192,1000,2,0,L|400:192,1,300", &ModSettings::new());
        let path = ctx.autoplay.as_ref().unwrap().get(&ctx);
        let sprite = SkinSprite::new(Arc::new(Img::new(64, 32, [255; 4])), true);
        let mut skin = Skin::default();
        skin.config.general.cursor_centre = false;
        skin.common.cursor = Some(sprite.clone());
        skin.common.cursor_trail = Some(sprite.clone());
        let frame = |skin: &Skin, time: i64| {
            let skin = Arc::new(skin.clone());
            let mut scene = FrameSceneBuilder::new(800, 600, time).with_skin(Some(&skin));
            path.draw(
                &mut scene,
                time as f64,
                &ctx,
                path.position_at(time),
                |_, _| true,
                |_, _, _, _| panic!("不应使用默认光标"),
            );
            scene.finish().commands
        };
        let commands = frame(&skin, 1250);
        assert_eq!(commands.len(), 10);
        let base = (32.0 * ctx.cursor_scale() / 1.6) as f32;
        for (i, cmd) in commands.iter().enumerate() {
            let DrawCommand::TransformedSprite {
                origin,
                size,
                rotation,
                color,
                additive,
                ..
            } = cmd
            else {
                panic!()
            };
            assert!(!additive);
            assert_eq!(*origin, [0.; 2]);
            assert!((rotation - std::f32::consts::FRAC_PI_4).abs() < 1e-5);
            assert!((size[0] - 1.3 * base).abs() < 1e-4);
            if i < 9 {
                assert!((f32::from(color[3]) - 255.0 * (i + 1) as f32 / 9.0).abs() <= 1.0);
            }
        }
        skin.common.cursor_middle = Some(sprite);
        skin.config.general.cursor_rotate = false;
        let commands = frame(&skin, 1650);
        let [trail @ .., outer, middle] = &commands[..] else {
            panic!()
        };
        assert!(!trail.is_empty());
        assert!(trail.iter().all(|cmd| matches!(cmd,
            DrawCommand::TransformedSprite {additive: true, origin, rotation: 0.0, ..} if *origin == [0.5; 2])));
        assert!(
            matches!(outer, DrawCommand::TransformedSprite { size, .. } if (size[0]-base*1.3).abs() < 1e-4)
        );
        assert!(
            matches!(middle, DrawCommand::TransformedSprite { size, rotation: 0.0, .. } if (size[0]-base).abs() < 1e-4)
        );
        assert_eq!(frame(&skin, 3000).len(), 2);
        assert_eq!(frame(&skin, 1650).len(), commands.len());
    }

    #[test]
    fn kiai_cursor_particles_require_tracking_and_expire_after_seek() {
        use crate::render::scene::FrameSceneBuilder;
        let objects = "100,192,1000,2,0,L|400:192,1,300";
        let ctx = context(objects, &ModSettings::new());
        let path = ctx.autoplay.as_ref().unwrap().get(&ctx);
        let raw = format!("osu file format v14\n[General]\nMode:0\n[Difficulty]\nSliderMultiplier:1.4\n[TimingPoints]\n0,500,4,1,0,100,1,1\n[HitObjects]\n{objects}\n");
        let map = parse_beatmap_bytes(raw.as_bytes()).unwrap();
        let sources = particles::Sources::new(&map, &ctx.hit_objects);
        let mut skin = crate::skin::Skin::default();
        skin.common.cursor_particles = Some(crate::skin::SkinSprite::new(
            Arc::new(Img::new(16, 16, [255; 4])),
            false,
        ));
        let count = |time, tracking| {
            let mut scene = FrameSceneBuilder::new(800, 600, time);
            sources.draw(
                &mut scene,
                &skin,
                path,
                time as f64,
                ctx.frame_layout.scale,
                |_, _| tracking,
            );
            scene.finish().commands.len()
        };
        assert_eq!(count(1080, false), 0);
        assert_eq!(count(1080, true), 5);
        assert_eq!(count(3500, true), 0);
        assert_eq!(count(1080, true), 5);
    }

    #[test]
    fn flashlight_only_shares_motion_without_allocating_sprites() {
        let fl = parse_mods(&["FL".into()]).unwrap();
        let objects = "100,192,1000,1,0\n400,192,2000,1,0";
        let hidden = context_with_cursor(objects, &fl, false);
        let shown = context(objects, &fl);
        assert!(!hidden.show_cursor && shown.show_cursor);
        let hidden_cursor = hidden.autoplay.as_ref().unwrap().get(&hidden);
        assert!(hidden_cursor.sprites.is_empty());
        assert!(hidden_cursor.sprite_at(1000).is_none());
        let shown_cursor = shown.autoplay.as_ref().unwrap().get(&shown);
        for time in [1900, 1000, 1800, 5000, 1900] {
            assert_eq!(
                hidden_cursor.position_at(time),
                shown_cursor.position_at(time)
            );
            let a = hidden
                .flashlight
                .as_ref()
                .unwrap()
                .get(&hidden)
                .at(&hidden, time);
            let b = shown
                .flashlight
                .as_ref()
                .unwrap()
                .get(&shown)
                .at(&shown, time);
            assert_eq!(a.center, b.center);
        }
        let center = hidden
            .flashlight
            .as_ref()
            .unwrap()
            .get(&hidden)
            .at(&hidden, 1900)
            .center;
        let cursor = hidden_cursor.position_at(1900).unwrap();
        assert!(center[0] < cursor[0]);
    }
}

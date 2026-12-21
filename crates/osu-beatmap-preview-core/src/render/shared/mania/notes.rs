//! Legacy Mania 音符的贴图尺寸、长条锚点和裁剪，供整谱、动画与回放共用。

use crate::render::canvas::Rgba;
use crate::render::scene::SceneRect;
use crate::render::shared::draw::OverlayCanvas;
use crate::render::skin::centered;
use crate::skin::{
    ManiaColumnAssets, ManiaNoteBodyStyle, Skin, SkinAnimation, SkinAnimationMode, SkinSprite,
};

pub(crate) struct NoteStyle {
    height_width: f32,
    fallback_height: i64,
    padding: i64,
    body_style: ManiaNoteBodyStyle,
    scale: f32,
    direction: f32,
    flip: f32,
}

pub(crate) struct NotePosition {
    pub start: i64,
    /// 跨列长图仅在起始列绘制头部。
    pub head: Option<i64>,
    pub tail: i64,
}

pub(crate) struct NoteColors {
    pub tint: Rgba,
    pub head: Rgba,
    pub body: Rgba,
}

pub(crate) struct NoteParts<'a> {
    head: Option<&'a SkinSprite>,
    body: Option<&'a SkinSprite>,
    tail: Option<&'a SkinSprite>,
    is_hold: bool,
}

impl<'a> NoteParts<'a> {
    pub fn new(
        column: Option<&'a ManiaColumnAssets>,
        is_hold: bool,
        time: f64,
        fps: f64,
        held_ms: f64,
    ) -> Self {
        let note = column.and_then(|c| c.note.as_ref());
        let head = if is_hold {
            column.and_then(|c| c.note_head.as_ref()).or(note)
        } else {
            note
        };
        let frame = |anim: &'a SkinAnimation| anim.frame_at(time, fps, SkinAnimationMode::Loop);
        let head_sprite = head.and_then(frame);
        if !is_hold {
            return Self {
                head: head_sprite,
                tail: None,
                body: None,
                is_hold,
            };
        }
        let tail = column.and_then(|c| c.note_tail.as_ref()).or(head);
        Self {
            head: head_sprite,
            tail: tail.and_then(frame),
            body: column.and_then(|c| c.note_body.as_ref()).and_then(|anim| {
                // LegacyBodyPiece 仅在按住期间以每帧 30 ms 播放。
                let frames = anim.frames();
                frames.get((held_ms.max(0.0) / 30.0) as usize % frames.len())
            }),
            is_hold,
        }
    }
}

impl NoteStyle {
    pub fn for_columns(
        skin: &Skin,
        widths: &[i64],
        unit_scale: f32,
        upside_down: bool,
        fallback_height: i64,
        padding: i64,
    ) -> Vec<Self> {
        let config = skin.config.mania_keys.get(&(widths.len() as u8));
        let version = skin.config.version;
        let default_style = if version.0 >= 2.5 {
            ManiaNoteBodyStyle::CascadeFromTop
        } else {
            ManiaNoteBodyStyle::Stretch
        };
        let height_width = config
            .and_then(|c| c.width_for_note_height_scale)
            .filter(|w| w.is_finite() && *w > 0.0)
            .map(|w| w.min(480.0) * unit_scale);
        let direction = if upside_down { -1.0 } else { 1.0 };
        let flip = if config
            .and_then(|c| c.note_flip_when_upside_down)
            .unwrap_or(true)
        {
            direction
        } else {
            1.0
        };
        widths
            .iter()
            .enumerate()
            .map(|(lane, &width)| Self {
                height_width: height_width.unwrap_or(width as f32),
                fallback_height,
                padding,
                body_style: config.map_or(default_style, |c| {
                    c.effective_note_body_style(version, lane as u8)
                }),
                scale: unit_scale / 1.6,
                direction,
                flip,
            })
            .collect()
    }

    fn height(&self, sprite: &SkinSprite) -> f32 {
        let [w, h] = sprite.logical_size();
        h * (self.height_width / w.max(0.5))
    }

    pub fn draw(
        &self,
        scene: &mut impl OverlayCanvas,
        lane: SceneRect,
        parts: &NoteParts<'_>,
        pos: NotePosition,
        colors: NoteColors,
        alpha: impl Fn(i64, u8) -> u8,
    ) {
        let head_h = parts
            .head
            .map_or(self.fallback_height as f32, |s| self.height(s));
        let head_y = pos.head.unwrap_or(pos.start) as f32 - self.direction * head_h * 0.5;
        let cx = lane.x + lane.width * 0.5;
        let tint = |mut color: Rgba, y| {
            color[3] = alpha(y, color[3]);
            color
        };
        let fallback = |scene: &mut _, clip: SceneRect, color| {
            OverlayCanvas::fill_rect_size(
                scene,
                lane.x as i64 + self.padding,
                clip.y as i64,
                (lane.width as i64 - self.padding * 2).max(1),
                clip.height as i64,
                color,
            );
        };

        if parts.is_hold {
            let tail_h = parts.tail.map_or(0.0, |s| self.height(s));
            let tail_y = pos.tail as f32 - self.direction * tail_h * 0.5;
            // 主体始终从尾部中心开始，按住时仅移动遮罩和头部，保留原始纹理比例。
            let length = (pos.start - pos.tail) as f32 * self.direction + (tail_h - head_h) * 0.5;
            if length > 0.0 && (head_y - tail_y) * self.direction > 0.0 {
                let clip = vertical_clip(lane, tail_y, head_y);
                if clip.height > 0.0 {
                    let sample = (clip.y + clip.height * 0.5) as i64;
                    if let Some(sprite) = parts.body {
                        // lazer 的两种非拉伸样式均从尾部沿滚动方向展开到至少 32800 个逻辑单位。
                        let height = match self.body_style {
                            ManiaNoteBodyStyle::Stretch => length,
                            _ => length.max(32800.0 * self.scale),
                        };
                        let mut spec =
                            centered([cx, tail_y], [lane.width, height * self.direction]);
                        spec.origin[1] = 0.0;
                        spec.color = tint(colors.tint, sample);
                        scene.skin_sprite_clipped(sprite, spec, clip);
                    } else {
                        fallback(scene, clip, tint(colors.body, sample));
                    }
                }
            }
            if let Some(sprite) = parts.tail.filter(|s| !s.transparent) {
                let mut spec = centered([cx, tail_y], [lane.width, -tail_h * self.flip]);
                spec.color = tint(colors.tint, pos.tail);
                scene.skin_sprite_clipped(sprite, spec, lane);
            }
        }

        let Some(head) = pos.head else { return };
        if let Some(sprite) = parts.head {
            let mut spec = centered([cx, head_y], [lane.width, head_h * self.flip]);
            spec.color = tint(colors.tint, head);
            scene.skin_sprite_clipped(sprite, spec, lane);
        } else {
            let clip = vertical_clip(lane, head as f32, head as f32 - self.direction * head_h);
            if clip.height > 0.0 {
                fallback(scene, clip, tint(colors.head, head_y as i64));
            }
        }
    }
}

fn vertical_clip(lane: SceneRect, a: f32, b: f32) -> SceneRect {
    // CPU 裁剪取整，GPU 剪刀矩形四舍五入，先统一半像素边界。
    let y = a.min(b).round();
    lane.intersect(SceneRect {
        y,
        height: a.max(b).round() - y,
        ..lane
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::{canvas::Img, scene::FrameSceneBuilder};
    use crate::skin::ManiaKeySkinConfig;
    use std::sync::Arc;

    #[test]
    fn body_joins_centres_and_keeps_texture_origin_while_held() {
        let mut texture = Img::new(2, 32800, [255; 4]);
        texture.set_rect_size(0, 0, 2, 16, [0; 4]);
        let body = SkinSprite::new(Arc::new(texture), false);
        let head = SkinSprite::new(Arc::new(Img::new(8, 8, [0; 4])), true);
        let tail = SkinSprite::new(Arc::new(Img::new(8, 4, [0; 4])), false);
        let parts = NoteParts {
            head: Some(&head),
            tail: Some(&tail),
            body: Some(&body),
            is_hold: true,
        };
        for (keys, up, style) in [
            (4, false, ManiaNoteBodyStyle::Stretch),
            (7, false, ManiaNoteBodyStyle::CascadeFromTop),
            (4, true, ManiaNoteBodyStyle::CascadeFromBottom),
        ] {
            let mut skin = Skin::default();
            let mut config = ManiaKeySkinConfig::new(keys);
            config.width_for_note_height_scale = Some(20.0);
            config.note_body_style = Some(style);
            skin.config.mania_keys.insert(keys, config);
            let notes = NoteStyle::for_columns(&skin, &vec![32; keys as usize], 0.8, up, 5, 0);
            let lane = SceneRect {
                x: 0.0,
                y: 0.0,
                width: 32.0,
                height: 100.0,
            };
            let y = |v| if up { 100 - v } else { v };
            let draw = |target: &mut Img, head| {
                notes[0].draw(
                    target,
                    lane,
                    &parts,
                    NotePosition {
                        start: y(90),
                        head: Some(y(head)),
                        tail: y(24),
                    },
                    NoteColors {
                        tint: [255; 4],
                        head: [0; 4],
                        body: [0; 4],
                    },
                    |_, a| a,
                );
            };
            let mut image = Img::new(32, 100, [0; 4]);
            draw(&mut image, 90);
            let mut held = Img::new(32, 100, [0; 4]);
            draw(&mut held, 70);
            let first = if style == ManiaNoteBodyStyle::Stretch {
                20
            } else {
                28
            };
            for row in 0..100 {
                let pixel_y = if up { 99 - row } else { row };
                assert_eq!(image.get(16, pixel_y)[3] > 0, (first..82).contains(&row));
                assert_eq!(held.get(16, pixel_y)[3] > 0, (first..62).contains(&row));
            }
        }
    }

    #[test]
    fn tall_body_uploads_only_visible_strips_and_reuses_them() {
        let sprite = SkinSprite::new(Arc::new(Img::new(2, 32800, [255; 4])), false);
        let mut scene = FrameSceneBuilder::new(10, 100, 0);
        let clip = SceneRect {
            x: 0.0,
            y: 0.0,
            width: 10.0,
            height: 100.0,
        };
        for y in [-2000.0, -2010.0] {
            let mut spec = centered([5.0, y], [10.0, 32800.0]);
            spec.origin[1] = 0.0;
            scene.skin_sprite_clipped(&sprite, spec, clip);
        }
        let frame = scene.finish();
        assert_eq!(frame.resources.len(), 2);
        assert!(frame.resources.values().all(|image| image.h <= 8192));
    }
}

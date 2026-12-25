//! Legacy 分数、连击和转盘数字的对齐、字距与贴图绘制。
use super::centered;
use crate::render::shared::draw::OverlayCanvas;
use crate::skin::{DigitSprites, SkinSprite};

#[derive(Clone, Copy)]
pub(crate) enum TextAlign {
    #[cfg(feature = "replay")]
    BottomLeft,
    Center,
    TopRight,
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_digits(
    target: &mut impl OverlayCanvas,
    sprites: &DigitSprites,
    text: &str,
    overlap: i32,
    anchor: [f32; 2],
    align: TextAlign,
    glyph_scale: f32,
    color: [u8; 4],
) -> Option<f32> {
    if text.is_empty() || glyph_scale <= 0.0 {
        return None;
    }

    let overlap_px = overlap as f32 * glyph_scale;
    let mut max_h = 0.0_f32;
    let mut total_w = 0.0_f32;

    for (index, ch) in text.chars().enumerate() {
        let [lw, lh] = sprite_for_char(sprites, ch)?.logical_size();
        if index > 0 {
            total_w -= overlap_px;
        }
        total_w += lw * glyph_scale;
        max_h = max_h.max(lh * glyph_scale);
    }

    let mut cursor_x = match align {
        #[cfg(feature = "replay")]
        TextAlign::BottomLeft => anchor[0],
        TextAlign::Center => anchor[0] - total_w * 0.5,
        TextAlign::TopRight => anchor[0] - total_w,
    };
    let top_y = match align {
        TextAlign::Center => anchor[1] - max_h * 0.5,
        #[cfg(feature = "replay")]
        TextAlign::BottomLeft => anchor[1] - max_h,
        TextAlign::TopRight => anchor[1],
    };

    for (index, ch) in text.chars().enumerate() {
        let Some(sprite) = sprite_for_char(sprites, ch) else {
            continue;
        };
        let [lw, lh] = sprite.logical_size();
        let w = lw * glyph_scale;
        let h = lh * glyph_scale;
        if index > 0 {
            cursor_x -= overlap_px;
        }
        // 小数点与 `x` 通常矮于数字, 按底边对齐保持基线一致.
        let mut spec = centered([cursor_x + w * 0.5, top_y + max_h - h * 0.5], [w, h]);
        spec.color = color;
        target.skin_sprite(sprite, spec);
        cursor_x += w;
    }

    Some(total_w.max(0.0))
}

fn sprite_for_char(sprites: &DigitSprites, ch: char) -> Option<&SkinSprite> {
    match ch {
        '0'..='9' => sprites.digits[(ch as u8 - b'0') as usize].as_ref(),
        ',' => sprites.comma.as_ref(),
        '.' => sprites.dot.as_ref(),
        '%' => sprites.percent.as_ref(),
        'x' | 'X' => sprites.x.as_ref(),
        _ => None,
    }
}

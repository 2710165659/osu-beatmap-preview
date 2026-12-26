//! Legacy 分数、连击和转盘数字的对齐、字距与贴图绘制。
use super::centered;
use crate::render::shared::draw::OverlayCanvas;
use crate::skin::{DigitSprites, SkinSprite};

#[derive(Clone, Copy)]
pub(crate) enum TextAlign {
    #[cfg(feature = "replay")]
    BottomLeft,
    #[cfg(feature = "replay")]
    ScoreRight,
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
    [sx, sy]: [f32; 2],
    color: [u8; 4],
    additive: bool,
) -> Option<[f32; 2]> {
    if text.is_empty() || sx <= 0.0 || sy <= 0.0 {
        return None;
    }

    // 有些皮肤用超宽全透明百分号定位整行。预览固定右对齐，保留隐藏效果但不占位。
    #[cfg(feature = "replay")]
    let text = if matches!(align, TextAlign::ScoreRight)
        && sprites
            .percent
            .as_ref()
            .is_some_and(|sprite| sprite.transparent)
    {
        text.strip_suffix('%').unwrap_or(text)
    } else {
        text
    };
    let overlap_px = overlap as f32 * sx;
    let mut max_h = 0.0_f32;
    let mut total_w = 0.0_f32;

    for (index, ch) in text.chars().enumerate() {
        let [lw, lh] = sprite_for_char(sprites, ch)?.logical_size();
        if index > 0 {
            total_w -= overlap_px;
        }
        total_w += lw * sx;
        max_h = max_h.max(lh * sy);
    }

    let mut cursor_x = match align {
        #[cfg(feature = "replay")]
        TextAlign::BottomLeft => anchor[0],
        #[cfg(feature = "replay")]
        TextAlign::ScoreRight => anchor[0] - total_w,
        TextAlign::Center => anchor[0] - total_w * 0.5,
        TextAlign::TopRight => anchor[0] - total_w,
    };
    let (top_y, height) = match align {
        TextAlign::Center => (anchor[1] - max_h * 0.5, max_h),
        #[cfg(feature = "replay")]
        TextAlign::BottomLeft => (anchor[1] - max_h, max_h),
        #[cfg(feature = "replay")]
        TextAlign::ScoreRight => {
            // 用 LegacySpriteText 的参照字 5，避免数字变化时评级上下跳动。
            let digit = sprites.digits[5]
                .as_ref()
                .or_else(|| sprites.digits.iter().flatten().next())?;
            let [top, bottom] = digit.glyph_bounds();
            let baseline = anchor[1] + (digit.logical_size()[1] - top) * sy;
            (baseline - max_h, (bottom - top) * sy)
        }
        TextAlign::TopRight => (anchor[1], max_h),
    };

    for (index, ch) in text.chars().enumerate() {
        let Some(sprite) = sprite_for_char(sprites, ch) else {
            continue;
        };
        let [lw, lh] = sprite.logical_size();
        let w = lw * sx;
        let h = lh * sy;
        if index > 0 {
            cursor_x -= overlap_px;
        }
        // 小数点与 `x` 通常矮于数字, 按底边对齐保持基线一致.
        let mut spec = centered([cursor_x + w * 0.5, top_y + max_h - h * 0.5], [w, h]);
        spec.color = color;
        spec.additive = additive;
        target.skin_sprite(sprite, spec);
        cursor_x += w;
    }

    Some([total_w.max(0.0), height])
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

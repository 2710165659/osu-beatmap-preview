//! 准备阶段解析当前格式的绘制样式，逐帧不再依赖调用线程的配置作用域。

use crate::render::cpu::modes::standard::constants as standard_constants;

use crate::render::geometry::OutputFormat;

#[derive(Clone, Copy)]
pub struct StandardRenderStyle {
    pub background_color: [u8; 4],
    pub slider_supersample: i64,
    pub show_cursor: bool,
    pub cursor_scale: f64,
    pub auto_cursor_size: bool,
}

impl StandardRenderStyle {
    pub(crate) fn current(format: OutputFormat) -> Self {
        let config = crate::config::current();
        let standard = &config.render.standard;
        let (background_color, slider_supersample) = match format {
            OutputFormat::Png => (
                standard_constants::png::style::IMAGE_BACKGROUND_COLOR,
                standard.png.style.SLIDER_BODY_SUPERSAMPLE,
            ),
            OutputFormat::Gif => (
                standard_constants::gif::style::IMAGE_BACKGROUND_COLOR,
                standard.gif.style.SLIDER_BODY_SUPERSAMPLE,
            ),
            // 视频没有独立超采样配置，保留默认 2 倍，不借用 PNG 的独立设置。
            OutputFormat::Mp4 => (standard_constants::mp4::style::IMAGE_BACKGROUND_COLOR, 2),
        };
        let (show_cursor, size, auto_cursor_size) = match format {
            OutputFormat::Png => {
                let style = &standard.png.style;
                (
                    style.SHOW_CURSOR,
                    style.GAMEPLAY_CURSOR_SIZE,
                    style.AUTO_CURSOR_SIZE,
                )
            }
            OutputFormat::Gif => {
                let style = &standard.gif.style;
                (
                    style.SHOW_CURSOR,
                    style.GAMEPLAY_CURSOR_SIZE,
                    style.AUTO_CURSOR_SIZE,
                )
            }
            OutputFormat::Mp4 => {
                let style = &standard.mp4.style;
                (
                    style.SHOW_CURSOR,
                    style.GAMEPLAY_CURSOR_SIZE,
                    style.AUTO_CURSOR_SIZE,
                )
            }
        };
        Self {
            background_color,
            slider_supersample,
            show_cursor,
            cursor_scale: if size.is_finite() {
                size.clamp(0.1, 2.0)
            } else {
                1.0
            },
            auto_cursor_size,
        }
    }
}

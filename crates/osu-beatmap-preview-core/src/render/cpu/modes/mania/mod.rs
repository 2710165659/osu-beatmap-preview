//! osu!mania 渲染器：纵向多列 PNG 谱面和四段 GIF。
//! 移植自 beatmap_preview/mania/{renderer,gif_renderer,skin,config}.py。

pub mod animation;
pub use crate::render::shared::mania::{constants, utils};
pub mod hit_flash;
pub mod png;
pub use crate::render::shared::mania::config as skin;

pub use utils::*;

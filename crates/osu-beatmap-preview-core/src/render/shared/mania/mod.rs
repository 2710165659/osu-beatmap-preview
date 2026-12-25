//! Mania 的配置、布局、滚动时间轴、舞台和回放绘制。
pub(crate) mod activity;
pub mod animation;
pub mod config;
pub mod constants;
#[cfg(feature = "replay")]
pub(crate) mod feedback;
#[cfg(feature = "replay")]
mod hit_effects;
pub(crate) mod layout;
mod lighting;
pub(crate) mod notes;
#[cfg(feature = "replay")]
pub mod replay;
pub mod scroll;
pub(crate) mod stage;
pub mod utils;

//! 四模式 WGPU 实时场景共享的已准备帧源。

use std::sync::Arc;

use crate::domain::errors::Result;
use crate::render::geometry::GameMode;
use crate::render::scene::FrameScene;
use crate::skin::Skin;

type RenderFrame = dyn Fn(i64, Option<&Arc<Skin>>) -> Result<FrameScene> + Send + Sync;

#[derive(Clone)]
pub struct RealtimeFrameSource {
    pub mode: GameMode,
    skin: Option<Arc<Skin>>,
    render: Arc<RenderFrame>,
}

impl std::fmt::Debug for RealtimeFrameSource {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("RealtimeFrameSource")
            .field("mode", &self.mode)
            .field("has_skin", &self.skin.is_some())
            .finish_non_exhaustive()
    }
}

impl RealtimeFrameSource {
    pub fn new(
        mode: GameMode,
        render: impl Fn(i64) -> Result<FrameScene> + Send + Sync + 'static,
    ) -> Self {
        Self::new_with_skin(mode, move |time, _| render(time))
    }

    pub fn new_with_skin(
        mode: GameMode,
        render: impl Fn(i64, Option<&Arc<Skin>>) -> Result<FrameScene> + Send + Sync + 'static,
    ) -> Self {
        Self {
            mode,
            skin: None,
            render: Arc::new(render),
        }
    }

    pub fn with_skin(mut self, skin: Option<Arc<Skin>>) -> Self {
        self.skin = skin;
        self
    }

    pub(crate) fn set_skin(&mut self, skin: Option<Arc<Skin>>) {
        self.skin = skin;
    }

    pub fn skin(&self) -> Option<&Arc<Skin>> {
        self.skin.as_ref()
    }

    pub fn render(&self, absolute_time_ms: i64) -> Result<FrameScene> {
        (self.render)(absolute_time_ms, self.skin.as_ref())
    }
}

//! 单次渲染请求的应用服务入口。

use crate::application::request::RenderRequest;
use osu_beatmap_preview_core::support::error::{PreviewError, Result};

pub(crate) fn execute(request: RenderRequest) -> Result<serde_json::Value> {
    let mut validated = request.validate()?;
    crate::config::initialize(
        validated.execution.config.as_deref(),
        validated.output.scale,
    )
    .map_err(|error| PreviewError::new(format!("configuration error: {error}")))?;
    validated.skin.beatmap_override |= crate::config::current().legacy_skin.ENABLE_BEATMAP_SKIN;
    if validated.execution.logging {
        crate::logging::config::init();
    }
    match validated.kind {
        super::request::RequestKind::Osu => super::legacy::generate_preview(validated),
        super::request::RequestKind::Osr { .. } => super::osr::execute(validated),
    }
}

//! 渲染产物文件名；请求差异在文件名中表达，不参与配置目录哈希。

use crate::application::output_plan::{OutputFormat, RenderPlan};
use osu_beatmap_preview_core::model::mods::ModSettings;
use osu_beatmap_preview_core::processing::validation::TimePoint;

pub(crate) struct ArtifactName(String);

impl ArtifactName {
    pub(crate) fn from_plan(plan: &RenderPlan) -> Self {
        let mut parts = vec![mode_name(plan.target_mode).to_string(), plan.bid.clone()];
        if plan.convert_used {
            parts.push("convert".to_string());
        }
        if let Some(mods) = &plan.mods {
            if mods.has_any_mod() {
                parts.push(format_mod_suffix(mods));
            }
        }
        if plan.format == OutputFormat::Mp4 {
            if has_explicit_video_time_options(&plan.time_points, plan.duration_seconds) {
                parts.push(format_video_time_suffix(
                    plan.time_points.first().copied(),
                    plan.duration_seconds,
                ));
            }
        } else {
            if let Some(times) = &plan.selected_times {
                // 使用实际起点，包含 Preview Time 和随机补点；整数毫秒避免浮点格式歧义。
                parts.push(format!(
                    "time-points{}",
                    times
                        .iter()
                        .map(|time| format!("{time}ms"))
                        .collect::<Vec<_>>()
                        .join("-")
                ));
            } else if !plan.time_points.is_empty() {
                parts.push(format_time_points_suffix(&plan.time_points));
            }
            // GIF 的分段时长与区间段 PNG 的时长都要进文件名；
            // Standard PNG 不接受 --duration-time，不会走到这里。
            if let Some(duration) = plan.duration_seconds {
                parts.push(format_duration_suffix(duration));
            }
        }
        if let Some(fps) = plan.fps {
            parts.push(format!("fps{fps}"));
        }
        if let Some(skin_tag) = &plan.skin_tag {
            parts.push(skin_tag.clone());
        }
        let scale = plan
            .requested_scale
            .map(format_scale_suffix)
            .unwrap_or_default();
        Self(format!(
            "{}{}.{}",
            parts.join("_"),
            scale,
            plan.format.as_str()
        ))
    }

    pub(crate) fn as_str(&self) -> &str {
        &self.0
    }
}

fn mode_name(mode: i32) -> &'static str {
    match mode {
        0 => "standard",
        1 => "taiko",
        2 => "catch",
        3 => "mania",
        _ => "unknown",
    }
}

fn format_mod_suffix(mods: &ModSettings) -> String {
    mods.tokens.join("-").to_lowercase()
}

fn format_time_points_suffix(points: &[TimePoint]) -> String {
    let values = points
        .iter()
        .map(|point| match point {
            TimePoint::Seconds(value) => sanitize_suffix(&value.to_string()),
            TimePoint::Preview => "preview".to_string(),
        })
        .collect::<Vec<_>>();
    format!("time-points{}", values.join("-"))
}

fn format_video_time_suffix(start: Option<TimePoint>, duration: Option<f64>) -> String {
    let start = match start.unwrap_or(TimePoint::Seconds(0.0)) {
        TimePoint::Seconds(value) => value.to_string(),
        TimePoint::Preview => "preview".to_string(),
    };
    format!(
        "video-start{}-duration{}",
        sanitize_suffix(&start),
        sanitize_suffix(&duration.unwrap_or(600.0).to_string())
    )
}

fn format_duration_suffix(duration: f64) -> String {
    format!("duration{}", sanitize_suffix(&duration.to_string()))
}

fn format_scale_suffix(scale: f64) -> String {
    format!("@{}x", sanitize_suffix(&scale.to_string()))
}

fn sanitize_suffix(value: &str) -> String {
    value
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || matches!(character, '.' | '-') {
                character
            } else {
                '-'
            }
        })
        .collect()
}

fn has_explicit_video_time_options(points: &[TimePoint], duration: Option<f64>) -> bool {
    !points.is_empty() || duration.is_some()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::request::RenderRequest;

    fn plan(fps: Option<u32>, scale: Option<f64>, no_cache: bool, logging: bool) -> RenderPlan {
        let mut request = RenderRequest::new("123");
        request.output.format = Some("gif".to_string());
        request.output.fps = fps;
        request.output.scale = scale;
        request.execution.no_cache = no_cache;
        request.execution.logging = logging;
        RenderPlan::build(request.validate().unwrap(), 0, false).unwrap()
    }

    #[test]
    fn visual_request_options_change_file_name() {
        assert_eq!(
            ArtifactName::from_plan(&plan(None, None, false, true)).as_str(),
            "standard_123.gif"
        );
        assert_eq!(
            ArtifactName::from_plan(&plan(Some(30), None, false, true)).as_str(),
            "standard_123_fps30.gif"
        );
        assert_eq!(
            ArtifactName::from_plan(&plan(None, Some(1.5), false, true)).as_str(),
            "standard_123@1.5x.gif"
        );
        assert_eq!(
            ArtifactName::from_plan(&plan(None, Some(1.0), false, true)).as_str(),
            "standard_123@1x.gif"
        );
    }

    #[test]
    fn existing_time_suffixes_remain_compatible() {
        let mut gif_request = RenderRequest::new("123");
        gif_request.output.format = Some("gif".to_string());
        gif_request.view.time_points = vec![TimePoint::Seconds(12.5), TimePoint::Preview];
        gif_request.view.duration_seconds = Some(3.5);
        let gif_plan = RenderPlan::build(gif_request.validate().unwrap(), 0, false).unwrap();
        assert_eq!(
            ArtifactName::from_plan(&gif_plan).as_str(),
            "standard_123_time-points12.5-preview_duration3.5.gif"
        );

        let mut video_request = RenderRequest::new("123");
        video_request.output.format = Some("mp4".to_string());
        video_request.view.time_points = vec![TimePoint::Preview];
        let video_plan = RenderPlan::build(video_request.validate().unwrap(), 0, false).unwrap();
        assert_eq!(
            ArtifactName::from_plan(&video_plan).as_str(),
            "standard_123_video-startpreview-duration600.mp4"
        );
    }

    #[test]
    fn segment_png_names_carry_time_range() {
        let mut png_request = RenderRequest::new("123");
        png_request.output.format = Some("png".to_string());
        png_request.view.time_points = vec![TimePoint::Seconds(30.0)];
        png_request.view.duration_seconds = Some(20.0);
        let png_plan = RenderPlan::build(png_request.validate().unwrap(), 1, false).unwrap();
        assert_eq!(
            ArtifactName::from_plan(&png_plan).as_str(),
            "taiko_123_time-points30_duration20.png"
        );

        // 整谱 PNG（无时间参数）文件名保持不变。
        let mut full_request = RenderRequest::new("123");
        full_request.output.format = Some("png".to_string());
        let full_plan = RenderPlan::build(full_request.validate().unwrap(), 1, false).unwrap();
        assert_eq!(
            ArtifactName::from_plan(&full_plan).as_str(),
            "taiko_123.png"
        );
    }

    #[test]
    fn execution_options_do_not_change_file_name() {
        assert_eq!(
            ArtifactName::from_plan(&plan(None, None, false, true)).as_str(),
            ArtifactName::from_plan(&plan(None, None, true, false)).as_str()
        );
    }

    #[test]
    fn selected_points_determine_cache_name_instead_of_requested_points() {
        let mut plan = plan(None, None, false, true);
        plan.time_points = vec![TimePoint::Preview];
        plan.selected_times = Some(vec![1000, 12_345, 20_000, 30_000]);
        assert_eq!(
            ArtifactName::from_plan(&plan).as_str(),
            "standard_123_time-points1000ms-12345ms-20000ms-30000ms.gif"
        );
        let first = ArtifactName::from_plan(&plan).as_str().to_string();
        plan.selected_times.as_mut().unwrap()[1] += 1;
        assert_ne!(ArtifactName::from_plan(&plan).as_str(), first);
        plan.selected_times.as_mut().unwrap().pop();
        assert_eq!(
            ArtifactName::from_plan(&plan).as_str(),
            "standard_123_time-points1000ms-12346ms-20000ms.gif"
        );
    }
}

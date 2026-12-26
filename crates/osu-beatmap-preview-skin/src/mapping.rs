//! 四模式与通用皮肤素材映射，仅加载当前模式与键数所需贴图并处理同类回退。

mod mania;

use osu_beatmap_preview_core::render::geometry::GameMode;
use osu_beatmap_preview_core::skin::*;

use crate::{Loader, SkinTarget, SkinUsage};

/// 按当前模式和 Mania 键数映射皮肤素材，未使用的模式保留默认空集合。
pub(crate) fn map_skin(
    loader: &mut Loader<'_>,
    config: SkinConfig,
    target: SkinTarget,
    usage: SkinUsage,
) -> Skin {
    let mode = target.mode;
    let common = map_common(loader, &config, mode, usage);
    let mut skin = Skin {
        config,
        common,
        ..Skin::default()
    };

    match mode {
        GameMode::Standard => {
            skin.standard = map_standard(
                loader,
                &skin.config,
                target.has_spinner || usage == SkinUsage::Full,
            );
            if usage.feedback() {
                skin.standard.tick_miss = loader.animation("slidertickmiss");
                skin.standard.end_miss = loader.animation("sliderendmiss");
                skin.standard.particle_50 = loader.sprite("particle50");
                skin.standard.particle_100 = loader.sprite("particle100");
                skin.standard.particle_300 = loader.sprite("particle300");
            }
            if !usage.feedback()
                && (skin.standard.spinner_background.is_some()
                    || skin.standard.spinner_top.is_some())
            {
                skin.common.score_digits.digits =
                    load_digits(loader, &skin.config.fonts.score_prefix, "score");
            }
        }
        GameMode::Taiko => {
            skin.taiko = map_taiko(loader, &skin.common, usage);
            if target.has_spinner || usage == SkinUsage::Full {
                skin.taiko.spinner_circle = loader.sprite("spinner-circle");
                skin.taiko.spinner_warning = loader.sprite("spinner-warning");
                if usage != SkinUsage::Chart && skin.taiko.spinner_circle.is_some() {
                    skin.taiko.spinner_approach_circle = loader.sprite("spinner-approachcircle");
                    skin.taiko.spinner_osu = loader.sprite("spinner-osu");
                    if !usage.feedback() {
                        skin.common.score_digits.digits =
                            load_digits(loader, &skin.config.fonts.score_prefix, "score");
                    }
                }
            }
        }
        GameMode::Catch => skin.catch = map_catch(loader, usage),
        GameMode::Mania => {
            skin.mania = mania::map_mania(loader, &skin.config, &skin.common, target, usage)
        }
    }

    skin
}

fn map_common(
    loader: &mut Loader<'_>,
    config: &SkinConfig,
    mode: GameMode,
    usage: SkinUsage,
) -> CommonSkinAssets {
    let mut common = CommonSkinAssets::default();
    if usage == SkinUsage::Full || (mode == GameMode::Standard && usage.player()) {
        common.cursor = loader.sprite("cursor");
        // 中层必须来自主光标所在的皮肤，透明占位也会启用连续拖影。拖影贴图独立回退。
        common.cursor_middle = common
            .cursor
            .as_ref()
            .and_then(|cursor| loader.sprite_from(cursor.origin, "cursormiddle"));
        common.cursor_trail = loader.sprite("cursortrail");
        common.cursor_particles = loader.sprite("star2");
    }
    if usage == SkinUsage::Full || (mode == GameMode::Standard && usage == SkinUsage::Replay) {
        common.cursor_smoke = loader.sprite("cursor-smoke");
    }
    if usage.feedback() {
        let fonts = &config.fonts;
        common.score_digits = load_digit_sprites(loader, &fonts.score_prefix);
        common.combo_digits = if fonts.combo_prefix == fonts.score_prefix {
            common.score_digits.clone()
        } else {
            let mut combo = load_digit_sprites(loader, &fonts.combo_prefix);
            // 部分皮肤只为连击提供数字，缺少 x 时保留自定义数字和字距。
            if combo.x.is_none() {
                combo.x = common.score_digits.x.clone();
            }
            combo
        };
        common.scorebar_bg = loader.sprite("scorebar-bg").map(trim_scorebar_background);
        common.scorebar_colour = loader.animation("scorebar-colour");
        common.scorebar_ki = loader.sprite("scorebar-ki");
        common.scorebar_kidanger = loader.sprite("scorebar-kidanger");
        common.scorebar_kidanger2 = loader.sprite("scorebar-kidanger2");
        common.scorebar_marker = loader.sprite("scorebar-marker");
        for rank in ["XH", "X", "SH", "S", "A", "B", "C", "D", "F"] {
            if let Some(sprite) =
                loader.sprite(&format!("ranking-{}-small", rank.to_ascii_lowercase()))
            {
                common.ranks.insert(rank, sprite);
            }
        }
        // 专用判定存在时不解码整组通用动画。Catch 使用漏果下落和接盘状态反馈。
        if mode == GameMode::Standard || usage == SkinUsage::Full {
            common.hit_0 = loader.animation("hit0");
            common.hit_50 = loader.animation("hit50");
            common.hit_100 = loader.animation("hit100");
            common.hit_300 = loader.animation("hit300");
        }
    }
    if usage == SkinUsage::Full {
        common.hit_300g = loader.animation("hit300g");
        common.hit_100k = loader.animation("hit100k");
        common.hit_300k = loader.animation("hit300k");
        common.count_ready = loader.sprite("ready");
        common.count_3 = loader.sprite("count3");
        common.count_2 = loader.sprite("count2");
        common.count_1 = loader.sprite("count1");
        common.count_go = loader.sprite("go");
        common.section_pass = loader.sprite("section-pass");
        common.section_fail = loader.sprite("section-fail");
        common.play_skip = loader.animation("play-skip");
        common.play_warning_arrow = loader.sprite("play-warningarrow");
    }
    common
}

/// 血条背景以左上角为原点。只去掉右侧和下方连续透明区，留一像素供双线性采样。
/// 避免每帧在全屏画布上采样仅左上角有装饰的背景，带边框的皮肤则保持原样。
fn trim_scorebar_background(sprite: SkinSprite) -> SkinSprite {
    let image = &sprite.image;
    let Some((_, _, right, bottom)) = image.alpha_bbox() else {
        return sprite;
    };
    let width = (right + 1).min(image.w);
    let height = (bottom + 1).min(image.h);
    if width == image.w && height == image.h {
        return sprite;
    }
    let mut cropped = SkinSprite::new(
        std::sync::Arc::new(image.crop(0, 0, width, height)),
        sprite.is_2x,
    );
    cropped.origin = sprite.origin;
    cropped
}

fn map_standard(
    loader: &mut Loader<'_>,
    config: &SkinConfig,
    has_spinner: bool,
) -> StandardSkinAssets {
    let hit_circle = loader.sprite("hitcircle");
    let hit_circle_overlay = loader.sprite("hitcircleoverlay");
    // 提供 hitcircle 的层只决定名称，底图和外框仍各自在完整层级查找。
    let use_start = match &hit_circle {
        Some(base) => loader
            .sprite_from(base.origin, "sliderstartcircle")
            .is_some(),
        None => loader.sprite("sliderstartcircle").is_some(),
    };
    let (slider_start_circle, slider_start_circle_overlay) = if use_start {
        (
            loader.sprite("sliderstartcircle"),
            loader.sprite("sliderstartcircleoverlay"),
        )
    } else {
        (hit_circle.clone(), hit_circle_overlay.clone())
    };
    let digit_prefix = &config.fonts.hit_circle_prefix;

    let mut assets = StandardSkinAssets {
        approach_circle: loader.sprite("approachcircle"),
        hit_circle_digits: load_digits(loader, digit_prefix, "default"),
        lighting: loader.sprite("lighting"),
        slider_start_circle,
        slider_start_circle_overlay,
        slider_end_circle: loader.sprite("sliderendcircle"),
        slider_end_circle_overlay: loader.sprite("sliderendcircleoverlay"),
        slider_ball: loader.animation("sliderb"),
        slider_ball_nd: loader.sprite("sliderb-nd"),
        slider_ball_spec: loader.sprite("sliderb-spec"),
        slider_follow_circle: loader.animation("sliderfollowcircle"),
        reverse_arrow: loader.sprite("reversearrow"),
        slider_score_point: loader.sprite("sliderscorepoint"),
        follow_point: loader
            .animation("followpoint")
            .map(|anim| limit_follow_point(anim, config.general.animation_framerate)),
        hit_circle,
        hit_circle_overlay,
        ..Default::default()
    };
    if has_spinner {
        assets.spinner_background = loader.sprite("spinner-background");
        assets.spinner_circle = loader.sprite("spinner-circle");
        assets.spinner_approach_circle = loader.sprite("spinner-approachcircle");
        assets.spinner_rpm = loader.sprite("spinner-rpm");
        assets.spinner_clear = loader.sprite("spinner-clear");
        assets.spinner_spin = loader.sprite("spinner-spin");
        assets.spinner_metre = loader.sprite("spinner-metre");
        assets.spinner_osu = loader.sprite("spinner-osu");
        assets.spinner_top = loader.sprite("spinner-top");
        assets.spinner_bottom = loader.sprite("spinner-bottom");
        assets.spinner_middle = loader.sprite("spinner-middle");
        assets.spinner_middle2 = loader.sprite("spinner-middle2");
        assets.spinner_glow = loader.sprite("spinner-glow");
    }
    assets
}

// lazer 在旋转前按逻辑尺寸居中裁剪每一帧，屏幕轴对齐的裁剪框无法随图像转动。
fn limit_follow_point(animation: SkinAnimation, fps: Option<f64>) -> SkinAnimation {
    if animation.frames().iter().all(|frame| {
        let [w, h] = frame.logical_size();
        w <= 128.0 && h <= 64.0
    }) {
        return animation;
    }
    let frames = animation
        .frames()
        .iter()
        .map(|frame| {
            let image = &frame.image;
            let limit = if frame.is_2x { 256 } else { 128 };
            let w = image.w.min(limit);
            let h = image.h.min(limit / 2);
            if w == image.w && h == image.h {
                return frame.clone();
            }
            let x = (image.w - w) / 2;
            let y = (image.h - h) / 2;
            let mut sprite = SkinSprite::new(
                std::sync::Arc::new(image.crop(x, y, x + w, y + h)),
                frame.is_2x,
            );
            sprite.origin = frame.origin;
            sprite
        })
        .collect();
    SkinAnimation::new(frames, fps)
}

fn map_taiko(
    loader: &mut Loader<'_>,
    common: &CommonSkinAssets,
    usage: SkinUsage,
) -> TaikoSkinAssets {
    let hit_circle = loader.sprite("taikohitcircle");
    let hit_circle_overlay = loader.animation("taikohitcircleoverlay");
    let mut taiko = TaikoSkinAssets {
        big_circle: loader
            .sprite("taikobigcircle")
            .or_else(|| hit_circle.clone()),
        big_circle_overlay: loader
            .animation("taikobigcircleoverlay")
            .or_else(|| hit_circle_overlay.clone()),
        roll_middle: loader.sprite_with_default(Some("taiko-roll-middle"), "taikorollmiddle"),
        roll_end: loader.sprite_with_default(Some("taiko-roll-end"), "taikorollend"),
        hit_circle,
        hit_circle_overlay,
        ..Default::default()
    };
    if usage != SkinUsage::Chart {
        taiko.bar_line = loader.sprite("taiko-barline");
        taiko.bar_left = loader.sprite("taiko-bar-left");
        taiko.bar_right = loader.sprite("taiko-bar-right");
        taiko.bar_right_glow = loader.sprite("taiko-bar-right-glow");
        taiko.drum_inner = loader.sprite("taiko-drum-inner");
        taiko.drum_outer = loader.sprite("taiko-drum-outer");
        taiko.glow = loader.sprite("taiko-glow");
        taiko.hit_target = loader.sprite("approachcircle");
    }
    if usage == SkinUsage::Full {
        taiko.slider = loader.sprite_with_default(Some("taiko-slider"), "taikoslider");
        taiko.slider_fail =
            loader.sprite_with_default(Some("taiko-slider-fail"), "taikoslider-fail");
    }
    if usage.feedback() {
        let hit_100 = loader
            .animation("taiko-hit100")
            .or_else(|| common.hit_100.clone())
            .or_else(|| loader.animation("hit100"));
        let hit_300 = loader
            .animation("taiko-hit300")
            .or_else(|| common.hit_300.clone())
            .or_else(|| loader.animation("hit300"));

        taiko.hit_0 = loader
            .animation("taiko-hit0")
            .or_else(|| common.hit_0.clone())
            .or_else(|| loader.animation("hit0"));
        taiko.hit_100k = loader.animation("taiko-hit100k");
        taiko.hit_300k = loader.animation("taiko-hit300k");
        taiko.hit_100 = hit_100;
        taiko.hit_300 = hit_300;
    }
    taiko
}

fn map_catch(loader: &mut Loader<'_>, usage: SkinUsage) -> CatchSkinAssets {
    let mut catch = CatchSkinAssets {
        fruit_pear: loader.sprite("fruit-pear"),
        fruit_pear_overlay: loader.sprite("fruit-pear-overlay"),
        fruit_grapes: loader.sprite("fruit-grapes"),
        fruit_grapes_overlay: loader.sprite("fruit-grapes-overlay"),
        fruit_apple: loader.sprite("fruit-apple"),
        fruit_apple_overlay: loader.sprite("fruit-apple-overlay"),
        fruit_orange: loader.sprite("fruit-orange"),
        fruit_orange_overlay: loader.sprite("fruit-orange-overlay"),
        fruit_bananas: loader.sprite("fruit-bananas"),
        fruit_bananas_overlay: loader.sprite("fruit-bananas-overlay"),
        fruit_drop: loader.sprite("fruit-drop"),
        fruit_drop_overlay: loader.sprite("fruit-drop-overlay"),
        fruit_ryuuta: loader.sprite("fruit-ryuuta"),
        ..Default::default()
    };
    if usage.player() {
        if usage.feedback() {
            catch.explosion_1 = loader.sprite_from(SkinOrigin::Classic, "scoreboard-explosion-1");
            catch.explosion_2 = loader.sprite_from(SkinOrigin::Classic, "scoreboard-explosion-2");
        }
        let catcher_idle = loader.animation("fruit-catcher-idle");
        catch.catcher_fail = loader
            .animation("fruit-catcher-fail")
            .or_else(|| catcher_idle.clone());
        catch.catcher_kiai = loader
            .animation("fruit-catcher-kiai")
            .or_else(|| catcher_idle.clone());
        catch.catcher_idle = catcher_idle;
    }
    catch
}

fn load_digit(
    loader: &mut Loader<'_>,
    prefix: &str,
    default: &str,
    suffix: &str,
) -> Option<SkinSprite> {
    let custom = (prefix != default).then(|| format!("{prefix}-{suffix}"));
    loader.sprite_with_default(custom.as_deref(), &format!("{default}-{suffix}"))
}

fn load_digits(loader: &mut Loader<'_>, prefix: &str, default: &str) -> [Option<SkinSprite>; 10] {
    std::array::from_fn(|digit| load_digit(loader, prefix, default, &digit.to_string()))
}

fn load_digit_sprites(loader: &mut Loader<'_>, prefix: &str) -> DigitSprites {
    DigitSprites {
        digits: load_digits(loader, prefix, "score"),
        comma: load_digit(loader, prefix, "score", "comma"),
        dot: load_digit(loader, prefix, "score", "dot"),
        percent: load_digit(loader, prefix, "score", "percent"),
        x: load_digit(loader, prefix, "score", "x"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{load_skin, MemorySkinSource};
    use image::{ImageFormat, RgbaImage};
    use std::io::Cursor;

    #[test]
    fn taiko_numbered_overlays_static_fallback_and_roll_aliases() {
        let mut source = MemorySkinSource::new();
        for (name, width) in [
            ("taikohitcircleoverlay.png", 1),
            ("TaikoHitCircleOverlay-0@2x.png", 4),
            ("taikohitcircleoverlay-1@2x.png", 6),
            ("taikobigcircleoverlay.png", 7),
            ("taiko-roll-middle.png", 8),
            ("taikorollmiddle.png", 9),
            ("taikorollend.png", 10),
        ] {
            let mut data = Cursor::new(Vec::new());
            RgbaImage::new(width, 2)
                .write_to(&mut data, ImageFormat::Png)
                .unwrap();
            source.insert(name, data.into_inner()).unwrap();
        }
        let taiko = load_skin(Some(&mut source), None, GameMode::Taiko, 0)
            .skin
            .taiko;
        let normal = taiko.hit_circle_overlay.unwrap();
        assert_eq!(normal.frames().len(), 2);
        assert_eq!(normal.frames()[1].logical_size(), [3.0, 1.0]);
        assert_eq!(taiko.big_circle_overlay.unwrap().frames()[0].image.w, 7);
        assert_eq!(taiko.roll_middle.unwrap().image.w, 8);
        assert_eq!(taiko.roll_end.unwrap().image.w, 10);
    }
}

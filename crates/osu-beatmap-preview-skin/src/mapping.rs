//! 四模式与通用皮肤素材映射, 仅加载当前模式与键数所需贴图并处理同类回退.

use osu_beatmap_preview_core::render::geometry::GameMode;
use osu_beatmap_preview_core::skin::*;

use crate::{Loader, SkinUsage};

/// 按当前模式和 Mania 键数映射皮肤素材, 未使用的模式保留默认空集合.
pub(crate) fn map_skin(
    loader: &mut Loader<'_>,
    config: SkinConfig,
    mode: GameMode,
    keys: u8,
    usage: SkinUsage,
) -> Skin {
    let common = map_common(loader, &config, mode, usage);
    let mut skin = Skin {
        config,
        common,
        ..Skin::default()
    };

    match mode {
        GameMode::Standard => skin.standard = map_standard(loader, &skin.config),
        GameMode::Taiko => skin.taiko = map_taiko(loader, &skin.common, usage),
        GameMode::Catch => skin.catch = map_catch(loader, usage),
        GameMode::Mania => skin.mania = map_mania(loader, &skin.config, &skin.common, keys, usage),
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
        common.cursor_middle = loader.sprite("cursormiddle");
        common.cursor_trail = loader.sprite("cursortrail");
    }
    if usage.feedback() {
        let fonts = &config.fonts;
        common.score_digits = load_digit_sprites(loader, &fonts.score_prefix);
        common.combo_digits = if fonts.combo_prefix == fonts.score_prefix {
            common.score_digits.clone()
        } else {
            load_digit_sprites(loader, &fonts.combo_prefix)
        };
        common.scorebar_bg = loader.sprite("scorebar-bg");
        common.scorebar_colour = loader.animation("scorebar-colour");
        common.scorebar_ki = loader.sprite("scorebar-ki");
        common.scorebar_kidanger = loader.sprite("scorebar-kidanger");
        common.scorebar_kidanger2 = loader.sprite("scorebar-kidanger2");
        common.scorebar_marker = loader.sprite("scorebar-marker");
        common.hit_0 = loader.animation("hit0");
        common.hit_50 = loader.animation("hit50");
        common.hit_100 = loader.animation("hit100");
        common.hit_300 = loader.animation("hit300");
        if mode == GameMode::Mania || usage == SkinUsage::Full {
            common.hit_300g = loader.animation("hit300g");
        }
    }
    if usage == SkinUsage::Full {
        common.cursor_smoke = loader.sprite("cursor-smoke");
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

fn map_standard(loader: &mut Loader<'_>, config: &SkinConfig) -> StandardSkinAssets {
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

    StandardSkinAssets {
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
        follow_point: loader.animation("followpoint"),
        spinner_background: loader.sprite("spinner-background"),
        spinner_circle: loader.sprite("spinner-circle"),
        spinner_approach_circle: loader.sprite("spinner-approachcircle"),
        spinner_rpm: loader.sprite("spinner-rpm"),
        spinner_clear: loader.sprite("spinner-clear"),
        spinner_spin: loader.sprite("spinner-spin"),
        spinner_metre: loader.sprite("spinner-metre"),
        spinner_osu: loader.sprite("spinner-osu"),
        spinner_top: loader.sprite("spinner-top"),
        spinner_bottom: loader.sprite("spinner-bottom"),
        spinner_middle: loader.sprite("spinner-middle"),
        spinner_middle2: loader.sprite("spinner-middle2"),
        spinner_glow: loader.sprite("spinner-glow"),
        hit_circle,
        hit_circle_overlay,
    }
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
        spinner_circle: loader.sprite("spinner-circle"),
        spinner_warning: loader.sprite("spinner-warning"),
        hit_circle,
        hit_circle_overlay,
        ..Default::default()
    };
    if usage != SkinUsage::Chart {
        taiko.bar_left = loader.sprite("taiko-bar-left");
        taiko.bar_right = loader.sprite("taiko-bar-right");
        taiko.bar_right_glow = loader.sprite("taiko-bar-right-glow");
        taiko.drum_inner = loader.sprite("taiko-drum-inner");
        taiko.drum_outer = loader.sprite("taiko-drum-outer");
        taiko.glow = loader.sprite("taiko-glow");
        taiko.hit_target = loader.sprite("approachcircle");
    }
    if usage == SkinUsage::Full {
        taiko.slider = loader.sprite("taikoslider");
        taiko.slider_fail = loader.sprite("taikoslider-fail");
    }
    if usage.feedback() {
        let hit_100 = loader
            .animation("taiko-hit100")
            .or_else(|| common.hit_100.clone());
        let hit_300 = loader
            .animation("taiko-hit300")
            .or_else(|| common.hit_300.clone());

        taiko.hit_0 = loader
            .animation("taiko-hit0")
            .or_else(|| common.hit_0.clone());
        taiko.hit_100k = loader
            .animation("taiko-hit100k")
            .or_else(|| hit_100.clone());
        taiko.hit_300k = loader
            .animation("taiko-hit300k")
            .or_else(|| hit_300.clone());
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

fn map_mania(
    loader: &mut Loader<'_>,
    config: &SkinConfig,
    common: &CommonSkinAssets,
    keys: u8,
    usage: SkinUsage,
) -> ManiaSkinAssets {
    let mania_cfg = config.mania_keys.get(&keys);
    let special_style = mania_cfg
        .and_then(|cfg| cfg.special_style)
        .unwrap_or_default();

    let columns = (0..keys)
        .map(|col| {
            let kind = mania_column_kind(keys, col, special_style);
            let (key, key_down) = if usage == SkinUsage::Chart {
                (None, None)
            } else {
                let key = loader.sprite_with_default(
                    mania_cfg.and_then(|cfg| cfg.key_images.get(&col).map(String::as_str)),
                    &format!("mania-key{kind}"),
                );
                let key_down = loader
                    .sprite_with_default(
                        mania_cfg.and_then(|cfg| cfg.key_images_down.get(&col).map(String::as_str)),
                        &format!("mania-key{kind}D"),
                    )
                    .or_else(|| key.clone());
                (key, key_down)
            };
            let note = loader.animation_with_default(
                mania_cfg.and_then(|cfg| cfg.note_images.get(&col).map(String::as_str)),
                &format!("mania-note{kind}"),
            );
            let note_head = loader
                .animation_with_default(
                    mania_cfg.and_then(|cfg| cfg.note_images_head.get(&col).map(String::as_str)),
                    &format!("mania-note{kind}H"),
                )
                .or_else(|| note.clone());
            let note_body = loader.mania_body(
                mania_cfg.and_then(|cfg| cfg.note_images_body.get(&col).map(String::as_str)),
                &format!("mania-note{kind}L"),
            );
            let note_tail = loader
                .animation_with_default(
                    mania_cfg.and_then(|cfg| cfg.note_images_tail.get(&col).map(String::as_str)),
                    &format!("mania-note{kind}T"),
                )
                .or_else(|| note_head.clone());

            ManiaColumnAssets {
                key,
                key_down,
                note,
                note_head,
                note_body,
                note_tail,
            }
        })
        .collect();

    let mut mania = ManiaSkinAssets {
        columns,
        ..Default::default()
    };
    if usage == SkinUsage::Chart {
        return mania;
    }
    mania.stage_left = loader.sprite_with_default(
        mania_cfg.and_then(|cfg| cfg.stage_left.as_deref()),
        "mania-stage-left",
    );
    mania.stage_right = loader.sprite_with_default(
        mania_cfg.and_then(|cfg| cfg.stage_right.as_deref()),
        "mania-stage-right",
    );
    mania.stage_bottom = loader.sprite_with_default(
        mania_cfg.and_then(|cfg| cfg.stage_bottom.as_deref()),
        "mania-stage-bottom",
    );
    mania.stage_hint = loader.sprite_with_default(
        mania_cfg.and_then(|cfg| cfg.stage_hint.as_deref()),
        "mania-stage-hint",
    );
    mania.stage_light = loader.sprite_with_default(
        mania_cfg.and_then(|cfg| cfg.stage_light.as_deref()),
        "mania-stage-light",
    );
    mania.lighting_n = loader.animation_with_default(
        mania_cfg.and_then(|cfg| cfg.lighting_n.as_deref()),
        "lightingN",
    );
    mania.lighting_l = loader.animation_with_default(
        mania_cfg.and_then(|cfg| cfg.lighting_l.as_deref()),
        "lightingL",
    );
    if usage == SkinUsage::Full {
        mania.warning_arrow = loader
            .sprite_with_default(
                mania_cfg.and_then(|cfg| cfg.warning_arrow.as_deref()),
                "mania-warningarrow",
            )
            .or_else(|| common.play_warning_arrow.clone());
    }
    if usage.feedback() {
        mania.hit_0 = loader
            .animation_with_default(mania_cfg.and_then(|cfg| cfg.hit_0.as_deref()), "mania-hit0")
            .or_else(|| common.hit_0.clone());
        mania.hit_50 = loader
            .animation_with_default(
                mania_cfg.and_then(|cfg| cfg.hit_50.as_deref()),
                "mania-hit50",
            )
            .or_else(|| common.hit_50.clone());
        mania.hit_100 = loader
            .animation_with_default(
                mania_cfg.and_then(|cfg| cfg.hit_100.as_deref()),
                "mania-hit100",
            )
            .or_else(|| common.hit_100.clone());
        mania.hit_200 = loader.animation_with_default(
            mania_cfg.and_then(|cfg| cfg.hit_200.as_deref()),
            "mania-hit200",
        );
        mania.hit_300 = loader
            .animation_with_default(
                mania_cfg.and_then(|cfg| cfg.hit_300.as_deref()),
                "mania-hit300",
            )
            .or_else(|| common.hit_300.clone());
        mania.hit_300g = loader
            .animation_with_default(
                mania_cfg.and_then(|cfg| cfg.hit_300g.as_deref()),
                "mania-hit300g",
            )
            .or_else(|| common.hit_300g.clone());
    }
    mania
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

/// 按 osu!stable 规则推导 Mania 列默认素材后缀 (`1` / `2` / `S`).
fn mania_column_kind(keys: u8, col: u8, special_style: ManiaSpecialStyle) -> &'static str {
    let last = keys.saturating_sub(1);
    match special_style {
        ManiaSpecialStyle::Left if col == 0 => return "S",
        ManiaSpecialStyle::Right if col == last => return "S",
        _ => {}
    }

    if keys % 2 == 1 && col == keys / 2 && special_style == ManiaSpecialStyle::None {
        return "S";
    }

    let dist_from_edge = col.min(last.saturating_sub(col));
    if dist_from_edge.is_multiple_of(2) {
        "1"
    } else {
        "2"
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

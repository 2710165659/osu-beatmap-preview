#![cfg(test)]
//! 验证皮肤来源、模式触发条件与关联素材的回退顺序。

use super::*;
use image::{ImageFormat, RgbaImage};
use std::io::Cursor;

fn textures(names: &[&str]) -> MemorySkinSource {
    let mut data = Cursor::new(Vec::new());
    RgbaImage::new(4, 2)
        .write_to(&mut data, ImageFormat::Png)
        .unwrap();
    MemorySkinSource::from_entries(
        names
            .iter()
            .map(|name| (format!("{name}.png"), data.get_ref().clone())),
    )
    .unwrap()
}

const STANDARD: SkinTarget = SkinTarget {
    mode: GameMode::Standard,
    keys: 0,
};

#[test]
fn empty_config_only_and_broken_user_skin() {
    let mut user = textures(&[]);
    let mut classic = textures(&["hitcircle@2x", "hitcircleoverlay"]);
    assert!(STANDARD
        .load(Some(&mut user), None, None, SkinUsage::Full)
        .into_skin()
        .is_none());
    assert!(STANDARD
        .load(None, None, Some(&mut classic), SkinUsage::Full)
        .into_skin()
        .is_none());
    let empty = STANDARD.load(Some(&mut user), None, Some(&mut classic), SkinUsage::Full);
    assert_eq!(
        empty.skin.standard.hit_circle.unwrap().origin,
        SkinOrigin::Classic
    );

    user.insert("SKIN.INI", b"[Colours]\nSliderBorder: 9,8,7".to_vec())
        .unwrap();
    let ini = STANDARD
        .load(Some(&mut user), None, None, SkinUsage::Full)
        .into_skin()
        .unwrap();
    assert_eq!(ini.config.colours.slider_border, Some([9, 8, 7, 255]));
    assert!(ini.standard.hit_circle.is_none());
    user.insert("hitcircle.png", vec![1, 2, 3]).unwrap();
    let loaded = STANDARD.load(Some(&mut user), None, Some(&mut classic), SkinUsage::Full);
    assert_eq!(loaded.diagnostics.len(), 1);
    assert_eq!(loaded.skin.config, ini.config);
    let base = loaded.skin.standard.hit_circle.unwrap();
    assert_eq!(base.origin, SkinOrigin::Classic);
    assert_eq!(base.logical_size(), [2., 1.]);
}

#[test]
fn only_mode_specific_beatmap_resources_or_combo_font_enable_classic() {
    use GameMode::*;
    for (mode, trigger) in [
        (Standard, "hitcircle"),
        (Taiko, "taikohitcircle"),
        (Taiko, "taiko-bar-left"),
        (Catch, "fruit-pear"),
        (Mania, "mania-key1"),
        (Mania, "mania-key1-0"),
    ] {
        let target = SkinTarget { mode, keys: 4 };
        for name in [
            trigger,
            "score-0",
            "count1",
            "score-1",
            "mania-note1",
            "hitcircleoverlay",
            "hitcircle@2x",
        ] {
            let mut map = textures(&[name, "count1"]);
            let mut classic = textures(&["cursor"]);
            let loaded = target.load(None, Some(&mut map), Some(&mut classic), SkinUsage::Full);
            assert_eq!(
                loaded.skin.common.count_1.unwrap().origin,
                SkinOrigin::Beatmap
            );
            assert_eq!(
                loaded.skin.common.cursor.is_some(),
                name == trigger || name == "score-0",
                "{mode:?} {name}"
            );
        }
        let mut broken = MemorySkinSource::new();
        broken.insert(&format!("{trigger}.png"), vec![0]).unwrap();
        let mut classic = textures(&["cursor"]);
        assert!(target
            .load(None, Some(&mut broken), Some(&mut classic), SkinUsage::Full)
            .into_skin()
            .is_none());
    }
}

#[test]
fn slider_prefix_uses_circle_provider_but_lookups_cross_layers() {
    let mut user = textures(&["hitcircle", "sliderstartcircle", "hitcircleoverlay"]);
    let mut map = textures(&["hitcircleoverlay"]);
    let circles = load_skin(Some(&mut user), Some(&mut map), GameMode::Standard, 0)
        .skin
        .standard;
    assert_eq!(circles.hit_circle.unwrap().origin, SkinOrigin::User);
    assert_eq!(
        circles.hit_circle_overlay.unwrap().origin,
        SkinOrigin::Beatmap
    );
    assert!(circles.slider_start_circle_overlay.is_none());

    let mut map = textures(&["hitcircle", "sliderstartcircleoverlay"]);
    let circles = load_skin(Some(&mut user), Some(&mut map), GameMode::Standard, 0)
        .skin
        .standard;
    assert_eq!(
        circles.slider_start_circle.unwrap().origin,
        SkinOrigin::Beatmap
    );
    assert_eq!(
        circles.slider_start_circle_overlay.unwrap().origin,
        SkinOrigin::User
    );

    let mut map = textures(&["hitcircleoverlay", "sliderstartcircle"]);
    let mut user = textures(&["sliderstartcircleoverlay"]);
    let mut classic = textures(&["hitcircle", "sliderstartcircle"]);
    let circles = STANDARD
        .load(
            Some(&mut user),
            Some(&mut map),
            Some(&mut classic),
            SkinUsage::Full,
        )
        .skin
        .standard;
    assert_eq!(circles.hit_circle.unwrap().origin, SkinOrigin::Classic);
    assert_eq!(
        circles.hit_circle_overlay.unwrap().origin,
        SkinOrigin::Beatmap
    );
    assert_eq!(
        circles.slider_start_circle.unwrap().origin,
        SkinOrigin::Beatmap
    );
    assert_eq!(
        circles.slider_start_circle_overlay.unwrap().origin,
        SkinOrigin::User
    );
}

#[test]
fn mania_chart_uses_current_key_count_and_skips_hud_and_stage() {
    let mut user = textures(&[
        "Four/HEAD@2x",
        "four/head",
        "seven",
        "mania-stage-left",
        "score-0",
        "cursor",
    ]);
    user.insert("Skin.ini", b"\xef\xbb\xbf[Mania]\nKeys:4\nNoteImage0: Four\\Head.png\n[mania]\nKeys:7\nNoteImage0: seven".to_vec()).unwrap();
    for keys in [4, 7] {
        let target = SkinTarget {
            mode: GameMode::Mania,
            keys,
        };
        let loaded = target.load(Some(&mut user), None, None, SkinUsage::Chart);
        let skin = loaded.skin;
        let head = skin.mania.columns[0].note_head.as_ref().unwrap();
        assert_eq!(head.frames()[0].is_2x, keys == 4);
        assert!(skin.common.score_digits.digits[0].is_none());
        assert!(skin.common.cursor.is_none());
        assert!(skin.mania.stage_left.is_none());
    }
}

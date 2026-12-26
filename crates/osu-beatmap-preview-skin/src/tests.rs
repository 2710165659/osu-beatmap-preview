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
    stage_columns: 0,
    has_holds: true,
    has_spinner: true,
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
        let target = SkinTarget {
            mode,
            keys: 4,
            stage_columns: 4,
            ..STANDARD
        };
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
fn cursor_middle_stays_with_cursor_while_trail_and_smoke_fall_back_independently() {
    let mut user = textures(&["cursor", "cursor@2x", "cursor-smoke@2x", "star2"]);
    let mut classic = textures(&["cursormiddle", "cursortrail"]);
    let load = |user: &mut MemorySkinSource, classic: &mut MemorySkinSource| {
        STANDARD
            .load(Some(user), None, Some(classic), SkinUsage::Replay)
            .skin
            .common
    };
    let assets = load(&mut user, &mut classic);
    assert_eq!(assets.cursor.unwrap().logical_size(), [2., 1.]);
    assert!(assets.cursor_middle.is_none());
    assert_eq!(assets.cursor_trail.unwrap().origin, SkinOrigin::Classic);
    assert_eq!(assets.cursor_smoke.unwrap().logical_size(), [2., 1.]);
    assert!(assets.cursor_particles.is_some());

    // 透明中层仍标识连续拖影。谱面只覆盖主光标时不能沿用用户皮肤的中层。
    let mut user = textures(&["cursor", "cursormiddle@2x"]);
    assert!(load(&mut user, &mut classic).cursor_middle.is_some());
    let mut map = textures(&["cursor"]);
    let assets = STANDARD
        .load(Some(&mut user), Some(&mut map), None, SkinUsage::Replay)
        .skin
        .common;
    assert_eq!(assets.cursor.unwrap().origin, SkinOrigin::Beatmap);
    assert!(assets.cursor_middle.is_none());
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
fn invalid_light_width_preserves_the_other_lanes() {
    let config = crate::parse_skin_ini(
        b"[Mania]\nKeys:4\nLightingNWidth:55,,invalid,42\nLightingLWidth:0,36",
    );
    let keys = &config.mania_keys[&4];
    assert_eq!(keys.lighting_n_width, [55., 0., 0., 42.]);
    assert_eq!(keys.lighting_l_width, [0., 36.]);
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
            stage_columns: keys,
            ..STANDARD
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

#[test]
fn ten_key_and_five_key_dual_keep_global_overrides_but_use_different_fallbacks() {
    let map = osu_beatmap_preview_core::parse_beatmap_bytes(
        b"osu file format v14\n[General]\nMode:0\n[Difficulty]\nCircleSize:4\nSliderMultiplier:1.4\n[TimingPoints]\n0,500,4,1,0,100,1,0\n[HitObjects]\n64,192,1000,1,0\n",
    ).unwrap();
    let target = |keys, dual_stage| {
        let mods = ModSettings {
            mania_keys: Some(keys),
            dual_stage,
            ..Default::default()
        };
        let converted = osu_beatmap_preview_core::mania_convert(&map, 3, Some(&mods)).unwrap();
        SkinTarget::new(GameMode::Mania, &converted)
    };
    let single = target(10, false);
    let dual = target(5, true);
    assert_ne!(single, dual);
    let mut user = textures(&["mania-keyS", "custom@2x"]);
    user.insert("skin.ini", b"[Mania]\nKeys:10\nKeyImage8:custom\n".to_vec())
        .unwrap();
    for (target, expected) in [(single, vec![8]), (dual, vec![2, 7, 8])] {
        let skin = target
            .load(Some(&mut user), None, None, SkinUsage::Full)
            .skin;
        let columns = skin
            .mania
            .columns
            .iter()
            .enumerate()
            .filter_map(|(i, col)| col.key.as_ref().map(|_| i))
            .collect::<Vec<_>>();
        assert_eq!(columns, expected);
        assert!(skin.mania.columns[8].key.as_ref().unwrap().is_2x);
    }
}

#[test]
fn chart_loads_only_visible_animation_frames_and_respects_hold_mods() {
    use osu_beatmap_preview_core::model::mods::ModSettings;
    let beatmap = osu_beatmap_preview_core::parse_beatmap_bytes(
        b"osu file format v14\n\
           [General]\nMode:3\n\
           [Difficulty]\nCircleSize:4\n\
           [TimingPoints]\n0,500,4,1,0,100,1,0\n\
           [HitObjects]\n64,192,1000,1,0\n64,192,1500,1,0\n",
    )
    .unwrap();
    let mut source = textures(&[
        "mania-note1-0",
        "mania-note1-1",
        "mania-note1L",
        "mania-key1",
        "mania-stage-bottom",
        "mania-stage-light-0",
        "mania-stage-light-1",
        "score-0",
    ]);
    let target = SkinTarget::for_preview(GameMode::Mania, &beatmap, None);
    let chart = target
        .load(Some(&mut source), None, None, SkinUsage::Chart)
        .skin;
    let lane = &chart.mania.columns[0];
    assert_eq!(lane.note.as_ref().unwrap().frames().len(), 1);
    assert!(lane.note_body.is_none() && lane.key.is_none());
    let inverse = ModSettings {
        inverse: true,
        ..Default::default()
    };
    let target = SkinTarget::for_preview(GameMode::Mania, &beatmap, Some(&inverse));
    let preview = target
        .load(
            Some(&mut source),
            None,
            None,
            SkinUsage::Preview { show_player: false },
        )
        .skin;
    let lane = &preview.mania.columns[0];
    assert_eq!(lane.note.as_ref().unwrap().frames().len(), 2);
    assert!(lane.note_body.is_some() && lane.key.is_some());
    assert!(preview.mania.stage_bottom.is_some());
    assert_eq!(preview.mania.stage_light.unwrap().frames().len(), 2);
    assert!(preview.common.score_digits.digits[0].is_none());
}

#[test]
fn switching_archive_layers_reuses_the_same_user_entries() {
    use std::io::Write;
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    zip.start_file("Skin.ini", zip::write::SimpleFileOptions::default())
        .unwrap();
    zip.write_all(b"[Colours]\nSliderBorder: 17,34,51").unwrap();
    let mut archive = SkinArchive::new(zip.finish().unwrap().into_inner());
    let mut map = textures(&["hitcircle"]);
    for enabled in [false, true, false] {
        let loaded = STANDARD.load(
            Some(archive.begin_load().unwrap()),
            enabled.then_some(&mut map as &mut dyn SkinSource),
            None,
            SkinUsage::Preview { show_player: false },
        );
        assert_eq!(
            loaded.skin.config.colours.slider_border,
            Some([17, 34, 51, 255])
        );
        assert_eq!(loaded.skin.standard.hit_circle.is_some(), enabled);
    }
}

#[test]
fn standard_preview_crops_hd_follow_frames_and_loads_spinner_digits() {
    let mut source = textures(&[
        "followpoint-0@2x",
        "spinner-background",
        "spinner-top",
        "score-4",
    ]);
    let mut frame = RgbaImage::new(300, 160);
    frame.put_pixel(22, 16, image::Rgba([255; 4]));
    let mut encoded = Cursor::new(Vec::new());
    frame.write_to(&mut encoded, ImageFormat::Png).unwrap();
    source
        .insert("followpoint-1@2x.png", encoded.into_inner())
        .unwrap();
    let skin = STANDARD
        .load(
            Some(&mut source),
            None,
            None,
            SkinUsage::Preview { show_player: false },
        )
        .skin;
    let animation = skin.standard.follow_point.unwrap();
    let [first, second] = animation.frames() else {
        panic!("透明帧必须保留")
    };
    assert_eq!(first.logical_size(), [2.0, 1.0]);
    assert_eq!(second.logical_size(), [128.0, 64.0]);
    assert_eq!(&second.image.data[..4], &[255; 4]);
    assert!(skin.common.score_digits.digits[4].is_some());
}

#[test]
fn replay_uses_mode_results_before_decoding_fallbacks_and_respects_empty_sprites() {
    let mut user = textures(&[
        "mania-hit300-0",
        "hit100",
        "ranking-SH-small@2x",
        "Fonts/combo-1",
        "Fonts/score-x",
    ]);
    user.insert(
        "skin.ini",
        b"[Fonts]\nComboPrefix: Fonts/combo\nScorePrefix: Fonts/score".to_vec(),
    )
    .unwrap();
    user.insert("hit300-0.png", vec![1, 2, 3]).unwrap();
    for mode in [GameMode::Mania, GameMode::Catch] {
        let loaded = SkinTarget {
            mode,
            keys: 4,
            stage_columns: 4,
            ..STANDARD
        }
        .load(Some(&mut user), None, None, SkinUsage::Replay);
        assert!(loaded.diagnostics.is_empty(), "{:?}", loaded.diagnostics);
        let skin = loaded.skin;
        assert!(skin.common.ranks["SH"].is_2x);
        assert!(
            skin.common.combo_digits.digits[1].is_some() && skin.common.combo_digits.x.is_some()
        );
        assert!(skin.common.hit_100.is_none());
        if mode == GameMode::Mania {
            assert!(skin.mania.hit_300.is_some() && skin.mania.hit_100.is_some());
        }
    }
}

#[test]
fn scorebar_preserves_top_left_offsets_and_nearly_transparent_frame_edges() {
    for (x, y, expected) in [(60, 14, (62, 16)), (255, 127, (256, 128))] {
        let mut source = MemorySkinSource::new();
        let mut img = RgbaImage::new(256, 128);
        img.put_pixel(x, y, image::Rgba([40, 40, 40, 1]));
        let mut encoded = Cursor::new(Vec::new());
        img.write_to(&mut encoded, ImageFormat::Png).unwrap();
        source
            .insert("scorebar-bg@2x.png", encoded.into_inner())
            .unwrap();
        let loaded = STANDARD.load(Some(&mut source), None, None, SkinUsage::Replay);
        let bg = loaded.skin.common.scorebar_bg.unwrap();
        assert!(bg.is_2x);
        assert_eq!((bg.image.w, bg.image.h), expected);
        assert_eq!(bg.image.get(x, y)[3], 1);
    }
}

//! `skin.ini` 容错解析器, 负责将原始字节归一化为 `SkinConfig`.

use osu_beatmap_preview_core::render::Rgba;
use osu_beatmap_preview_core::skin::{
    ManiaKeySkinConfig, ManiaNoteBodyStyle, ManiaSpecialStyle, SkinConfig, SkinVersion,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Section {
    None,
    General,
    Colours,
    Fonts,
    CatchTheBeat,
    Mania,
}

/// 解析 `skin.ini` 原始字节; 对大小写, BOM, 注释, 重复节和非法字段保持容错.
pub fn parse_skin_ini(bytes: &[u8]) -> SkinConfig {
    let text = String::from_utf8_lossy(bytes);
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);

    let mut config = SkinConfig::default();
    let mut combo_slots: [Option<Rgba>; 8] = [None; 8];
    let mut section = Section::None;
    let mut pending_mania: Vec<(String, &str)> = Vec::new();

    for raw_line in text.lines() {
        let line = strip_comment(raw_line).trim();
        if line.is_empty() {
            continue;
        }

        if let Some(header) = line.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
            if section == Section::Mania {
                flush_mania_section(&mut config, &mut pending_mania);
            }
            section = match header.trim().to_ascii_lowercase().as_str() {
                "general" => Section::General,
                "colours" | "colors" => Section::Colours,
                "fonts" => Section::Fonts,
                "catchthebeat" => Section::CatchTheBeat,
                "mania" => Section::Mania,
                _ => Section::None,
            };
            continue;
        }

        let Some((raw_key, raw_val)) = line.split_once(':') else {
            continue;
        };
        let key = raw_key.trim().to_ascii_lowercase();
        let val = raw_val.trim();
        if key.is_empty() {
            continue;
        }

        match section {
            Section::General => apply_general(&mut config, &key, val),
            Section::Colours => apply_colours(&mut config, &mut combo_slots, &key, val),
            Section::Fonts => apply_fonts(&mut config, &key, val),
            Section::CatchTheBeat => apply_catch(&mut config, &key, val),
            Section::Mania => pending_mania.push((key, val)),
            Section::None => {}
        }
    }

    if section == Section::Mania {
        flush_mania_section(&mut config, &mut pending_mania);
    }

    config.colours.combo_colours = combo_slots.into_iter().flatten().collect();
    config
}

fn strip_comment(line: &str) -> &str {
    line.split_once("//").map_or(line, |(before, _)| before)
}

fn apply_general(config: &mut SkinConfig, key: &str, val: &str) {
    match key {
        "name" if !val.is_empty() => config.general.name = Some(val.to_string()),
        "author" if !val.is_empty() => config.general.author = Some(val.to_string()),
        "version" => {
            if let Some(version) = parse_version(val) {
                config.version = version;
            }
        }
        "sliderballflip" => assign_bool(&mut config.general.slider_ball_flip, val),
        "cursorrotate" => assign_bool(&mut config.general.cursor_rotate, val),
        "cursorexpand" => assign_bool(&mut config.general.cursor_expand, val),
        "cursorcentre" => assign_bool(&mut config.general.cursor_centre, val),
        "cursortrailrotate" => assign_bool(&mut config.general.cursor_trail_rotate, val),
        "sliderballframes" => {
            if let Ok(frames) = val.parse::<u32>() {
                if frames > 0 {
                    config.general.slider_ball_frames = Some(frames);
                }
            }
        }
        // osu!stable 历史拼写兼容: HitCircleOverlayAboveNumer.
        "hitcircleoverlayabovenumber" | "hitcircleoverlayabovenumer" => {
            assign_bool(&mut config.general.hit_circle_overlay_above_number, val);
        }
        "spinnerfadeplayfield" => assign_bool(&mut config.general.spinner_fade_playfield, val),
        "spinnernoblink" => assign_bool(&mut config.general.spinner_no_blink, val),
        "allowsliderballtint" => assign_bool(&mut config.general.allow_slider_ball_tint, val),
        "animationframerate" => {
            if let Ok(fps) = val.parse::<f64>() {
                config.general.animation_framerate = (fps.is_finite() && fps > 0.0).then_some(fps);
            }
        }
        "comboburstrandom" => assign_bool(&mut config.general.combo_burst_random, val),
        "sliderstyle" => {
            if let Ok(style @ (1 | 2)) = val.parse::<u8>() {
                config.general.slider_style = style;
            }
        }
        _ => {}
    }
}

fn apply_colours(
    config: &mut SkinConfig,
    combo_slots: &mut [Option<Rgba>; 8],
    key: &str,
    val: &str,
) {
    let Some(color) = parse_rgba(val) else {
        return;
    };
    if let Some(idx_str) = key.strip_prefix("combo") {
        if let Ok(idx @ 1..=8) = idx_str.parse::<usize>() {
            combo_slots[idx - 1] = Some(color);
        }
        return;
    }
    match key {
        "sliderball" => config.colours.slider_ball = Some(color),
        "sliderborder" => config.colours.slider_border = Some(color),
        "slidertrackoverride" => config.colours.slider_track_override = Some(color),
        "spinnerbackground" => config.colours.spinner_background = Some(color),
        "spinnerapproachcircle" => config.colours.spinner_approach_circle = Some(color),
        "starbreakadditive" => config.colours.star_break_additive = Some(color),
        _ => {}
    }
}

fn apply_fonts(config: &mut SkinConfig, key: &str, val: &str) {
    match key {
        "hitcircleprefix" => {
            if let Some(path) = normalize_asset_path(val) {
                config.fonts.hit_circle_prefix = path;
            }
        }
        "hitcircleoverlap" => {
            if let Ok(v) = val.parse::<i32>() {
                config.fonts.hit_circle_overlap = v;
            }
        }
        "scoreprefix" => {
            if let Some(path) = normalize_asset_path(val) {
                config.fonts.score_prefix = path;
            }
        }
        "scoreoverlap" => {
            if let Ok(v) = val.parse::<i32>() {
                config.fonts.score_overlap = v;
            }
        }
        "comboprefix" => {
            if let Some(path) = normalize_asset_path(val) {
                config.fonts.combo_prefix = path;
            }
        }
        "combooverlap" => {
            if let Ok(v) = val.parse::<i32>() {
                config.fonts.combo_overlap = v;
            }
        }
        _ => {}
    }
}

fn apply_catch(config: &mut SkinConfig, key: &str, val: &str) {
    let Some(color) = parse_rgba(val) else {
        return;
    };
    match key {
        "hyperdash" => config.catch.hyper_dash = Some(color),
        "hyperdashfruit" => config.catch.hyper_dash_fruit = Some(color),
        "hyperdashafterimage" => config.catch.hyper_dash_after_image = Some(color),
        _ => {}
    }
}

fn flush_mania_section(config: &mut SkinConfig, entries: &mut Vec<(String, &str)>) {
    let keys = entries
        .iter()
        .rev()
        .find(|(k, _)| k == "keys")
        .and_then(|(_, v)| v.parse::<u8>().ok())
        .filter(|&k| (1..=18).contains(&k));

    let Some(keys) = keys else {
        entries.clear();
        return;
    };

    let mania = config
        .mania_keys
        .entry(keys)
        .or_insert_with(|| ManiaKeySkinConfig::new(keys));

    for (key, val) in entries.drain(..) {
        apply_mania_field(mania, &key, val);
    }
}

fn apply_mania_field(mania: &mut ManiaKeySkinConfig, key: &str, val: &str) {
    match key {
        "keys" => {}
        "columnstart" => mania.column_start = parse_f32(val).or(mania.column_start),
        "columnright" => mania.column_right = parse_f32(val).or(mania.column_right),
        "columnspacing" => {
            let list = parse_f32_list(val);
            if !list.is_empty() {
                mania.column_spacing = list;
            }
        }
        "columnwidth" => {
            let list = parse_f32_list(val);
            if !list.is_empty() {
                mania.column_width = list;
            }
        }
        "columnlinewidth" => {
            let list = parse_f32_list(val);
            if !list.is_empty() {
                mania.column_line_width = list;
            }
        }
        "barlineheight" => mania.barline_height = parse_f32(val).or(mania.barline_height),
        "lightingnwidth" => {
            let list = parse_f32_list(val);
            if !list.is_empty() {
                mania.lighting_n_width = list;
            }
        }
        "lightinglwidth" => {
            let list = parse_f32_list(val);
            if !list.is_empty() {
                mania.lighting_l_width = list;
            }
        }
        "widthfornoteheightscale" => {
            mania.width_for_note_height_scale =
                parse_f32(val).or(mania.width_for_note_height_scale);
        }
        "hitposition" => mania.hit_position = parse_f32(val).or(mania.hit_position),
        "lightposition" => mania.light_position = parse_f32(val).or(mania.light_position),
        "scoreposition" => mania.score_position = parse_f32(val).or(mania.score_position),
        "comboposition" => mania.combo_position = parse_f32(val).or(mania.combo_position),
        "judgementline" => mania.judgement_line = parse_bool(val).or(mania.judgement_line),
        "lightframepersecond" => {
            if let Ok(fps) = val.parse::<f64>() {
                if fps.is_finite() && fps > 0.0 {
                    mania.light_frame_per_second = Some(fps);
                }
            }
        }
        "specialstyle" => mania.special_style = parse_special_style(val).or(mania.special_style),
        "comboburststyle" => {
            if let Ok(v) = val.parse::<u8>() {
                mania.combo_burst_style = Some(v);
            }
        }
        "splitstages" => mania.split_stages = parse_bool(val).or(mania.split_stages),
        "stageseparation" => mania.stage_separation = parse_f32(val).or(mania.stage_separation),
        "separatescore" => mania.separate_score = parse_bool(val).or(mania.separate_score),
        "keysundernotes" => mania.keys_under_notes = parse_bool(val).or(mania.keys_under_notes),
        "upsidedown" => mania.upside_down = parse_bool(val).or(mania.upside_down),
        "keyflipwhenupsidedown" => {
            mania.key_flip_when_upside_down = parse_bool(val).or(mania.key_flip_when_upside_down);
        }
        "noteflipwhenupsidedown" => {
            mania.note_flip_when_upside_down = parse_bool(val).or(mania.note_flip_when_upside_down);
        }
        "notebodystyle" => {
            mania.note_body_style = parse_note_body_style(val).or(mania.note_body_style);
        }
        "colourcolumnline" => {
            mania.colour_column_line = parse_rgba(val).or(mania.colour_column_line)
        }
        "colourbarline" => mania.colour_barline = parse_rgba(val).or(mania.colour_barline),
        "colourjudgementline" => {
            mania.colour_judgement_line = parse_rgba(val).or(mania.colour_judgement_line);
        }
        "colourkeywarning" => {
            mania.colour_key_warning = parse_rgba(val).or(mania.colour_key_warning)
        }
        "colourhold" => mania.colour_hold = parse_rgba(val).or(mania.colour_hold),
        "colourbreak" => mania.colour_break = parse_rgba(val).or(mania.colour_break),
        "stageleft" => assign_path(&mut mania.stage_left, val),
        "stageright" => assign_path(&mut mania.stage_right, val),
        "stagebottom" => {
            assign_path(&mut mania.stage_bottom, val);
        }
        "stagehint" => assign_path(&mut mania.stage_hint, val),
        "stagelight" => assign_path(&mut mania.stage_light, val),
        "lightingn" => assign_path(&mut mania.lighting_n, val),
        "lightingl" => assign_path(&mut mania.lighting_l, val),
        "warningarrow" => {
            assign_path(&mut mania.warning_arrow, val);
        }
        "hit0" => assign_path(&mut mania.hit_0, val),
        "hit50" => assign_path(&mut mania.hit_50, val),
        "hit100" => assign_path(&mut mania.hit_100, val),
        "hit200" => assign_path(&mut mania.hit_200, val),
        "hit300" => assign_path(&mut mania.hit_300, val),
        "hit300g" => assign_path(&mut mania.hit_300g, val),
        _ => apply_mania_indexed_field(mania, key, val),
    }
}

fn apply_mania_indexed_field(mania: &mut ManiaKeySkinConfig, key: &str, val: &str) {
    if let Some(rest) = key.strip_prefix("colourlight") {
        if let (Some(col), Some(color)) = (parse_one_based_col(rest, mania.keys), parse_rgba(val)) {
            mania.colour_lights.insert(col, color);
        }
        return;
    }
    if let Some(rest) = key.strip_prefix("colour") {
        if let (Some(col), Some(color)) = (parse_one_based_col(rest, mania.keys), parse_rgba(val)) {
            mania.colour_columns.insert(col, color);
        }
        return;
    }
    if let Some(rest) = key.strip_prefix("notebodystyle") {
        if let (Some(col), Some(style)) = (
            parse_zero_based_col(rest, mania.keys),
            parse_note_body_style(val),
        ) {
            mania.note_body_style_cols.insert(col, style);
        }
        return;
    }
    if let Some(rest) = key.strip_prefix("keyimage") {
        let Some(path) = normalize_asset_path(val) else {
            return;
        };
        if let Some(col_str) = rest.strip_suffix('d') {
            if let Some(col) = parse_zero_based_col(col_str, mania.keys) {
                mania.key_images_down.insert(col, path);
            }
        } else if let Some(col) = parse_zero_based_col(rest, mania.keys) {
            mania.key_images.insert(col, path);
        }
        return;
    }
    if let Some(rest) = key.strip_prefix("noteimage") {
        let Some(path) = normalize_asset_path(val) else {
            return;
        };
        if let Some(col_str) = rest.strip_suffix('h') {
            if let Some(col) = parse_zero_based_col(col_str, mania.keys) {
                mania.note_images_head.insert(col, path);
            }
        } else if let Some(col_str) = rest.strip_suffix('l') {
            if let Some(col) = parse_zero_based_col(col_str, mania.keys) {
                mania.note_images_body.insert(col, path);
            }
        } else if let Some(col_str) = rest.strip_suffix('t') {
            if let Some(col) = parse_zero_based_col(col_str, mania.keys) {
                mania.note_images_tail.insert(col, path);
            }
        } else if let Some(col) = parse_zero_based_col(rest, mania.keys) {
            mania.note_images.insert(col, path);
        }
    }
}

fn parse_version(val: &str) -> Option<SkinVersion> {
    if val.eq_ignore_ascii_case("latest") {
        return Some(SkinVersion::LATEST);
    }
    let v = val.parse::<f32>().ok()?;
    (v.is_finite() && v > 0.0).then_some(SkinVersion(v))
}

fn parse_bool(val: &str) -> Option<bool> {
    if val == "1" || val.eq_ignore_ascii_case("true") {
        Some(true)
    } else if val == "0" || val.eq_ignore_ascii_case("false") {
        Some(false)
    } else {
        None
    }
}

fn assign_bool(target: &mut bool, val: &str) {
    if let Some(parsed) = parse_bool(val) {
        *target = parsed;
    }
}

fn parse_f32(val: &str) -> Option<f32> {
    let v = val.parse::<f32>().ok()?;
    v.is_finite().then_some(v)
}

fn parse_f32_list(val: &str) -> Vec<f32> {
    val.split(',')
        .map(|s| parse_f32(s.trim()))
        .collect::<Option<_>>()
        .unwrap_or_default()
}

fn parse_rgba(val: &str) -> Option<Rgba> {
    let mut parts = val
        .split(',')
        .map(|s| s.trim().parse::<i32>().ok().map(|v| v.clamp(0, 255) as u8));
    let r = parts.next()??;
    let g = parts.next()??;
    let b = parts.next()??;
    let a = match parts.next() {
        Some(Some(a)) => a,
        Some(None) => return None,
        None => 255,
    };
    if parts.next().is_some() {
        return None;
    }
    Some([r, g, b, a])
}

fn parse_special_style(val: &str) -> Option<ManiaSpecialStyle> {
    match val {
        "0" => Some(ManiaSpecialStyle::None),
        "1" => Some(ManiaSpecialStyle::Left),
        "2" => Some(ManiaSpecialStyle::Right),
        _ => None,
    }
}

fn parse_note_body_style(val: &str) -> Option<ManiaNoteBodyStyle> {
    match val {
        "0" => Some(ManiaNoteBodyStyle::Stretch),
        "1" => Some(ManiaNoteBodyStyle::CascadeFromTop),
        "2" | "3" => Some(ManiaNoteBodyStyle::CascadeFromBottom),
        _ => None,
    }
}

fn parse_one_based_col(s: &str, keys: u8) -> Option<u8> {
    let idx = s.parse::<u8>().ok()?;
    (1..=keys).contains(&idx).then(|| idx - 1)
}

fn parse_zero_based_col(s: &str, keys: u8) -> Option<u8> {
    let idx = s.parse::<u8>().ok()?;
    (idx < keys).then_some(idx)
}

fn normalize_asset_path(val: &str) -> Option<String> {
    let path = crate::source::normalize_path(val.trim())?;
    let stem = [".png", ".jpg", ".jpeg"]
        .into_iter()
        .find_map(|ext| path.strip_suffix(ext))
        .unwrap_or(&path);
    (!stem.is_empty() && stem.len() <= 1000).then(|| stem.to_owned())
}

fn assign_path(target: &mut Option<String>, val: &str) {
    if let Some(path) = normalize_asset_path(val) {
        *target = Some(path);
    }
}

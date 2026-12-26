//! 按实际键数和列类型解析 Mania 的音符、舞台与判定素材。
use super::*;
pub(super) fn map_mania(
    loader: &mut Loader<'_>,
    config: &SkinConfig,
    common: &CommonSkinAssets,
    target: SkinTarget,
    usage: SkinUsage,
) -> ManiaSkinAssets {
    let keys = target.keys;
    let mania_cfg = config.mania_keys.get(&keys);
    let special_style = mania_cfg
        .and_then(|cfg| cfg.special_style)
        .unwrap_or_default();

    let columns = (0..keys)
        .map(|col| {
            // 显式 NoteImage / KeyImage 用全局列号，缺省素材按所在舞台的列型回退。
            let kind = mania_column_kind(
                target.stage_columns,
                col % target.stage_columns,
                special_style,
            );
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
            if !target.has_holds && usage != SkinUsage::Full {
                return ManiaColumnAssets {
                    key,
                    key_down,
                    note,
                    ..Default::default()
                };
            }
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
    mania.stage_light = loader.animation_with_default(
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
            .or_else(|| common.hit_0.clone())
            .or_else(|| loader.animation("hit0"));
        mania.hit_50 = loader
            .animation_with_default(
                mania_cfg.and_then(|cfg| cfg.hit_50.as_deref()),
                "mania-hit50",
            )
            .or_else(|| common.hit_50.clone())
            .or_else(|| loader.animation("hit50"));
        mania.hit_100 = loader
            .animation_with_default(
                mania_cfg.and_then(|cfg| cfg.hit_100.as_deref()),
                "mania-hit100",
            )
            .or_else(|| common.hit_100.clone())
            .or_else(|| loader.animation("hit100"));
        mania.hit_200 = loader.animation_with_default(
            mania_cfg.and_then(|cfg| cfg.hit_200.as_deref()),
            "mania-hit200",
        );
        mania.hit_300 = loader
            .animation_with_default(
                mania_cfg.and_then(|cfg| cfg.hit_300.as_deref()),
                "mania-hit300",
            )
            .or_else(|| common.hit_300.clone())
            .or_else(|| loader.animation("hit300"));
        mania.hit_300g = loader
            .animation_with_default(
                mania_cfg.and_then(|cfg| cfg.hit_300g.as_deref()),
                "mania-hit300g",
            )
            .or_else(|| common.hit_300g.clone())
            .or_else(|| loader.animation("hit300g"));
    }
    mania
}

/// 按 osu!stable 规则推导 Mania 列默认素材后缀 (`1` / `2` / `S`)。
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

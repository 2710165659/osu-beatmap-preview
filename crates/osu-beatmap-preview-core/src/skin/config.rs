//! `skin.ini` 归一化后的强类型皮肤配置模型.

use std::collections::HashMap;

use crate::render::Rgba;

/// `skin.ini` 版本号, 影响滑条, 转盘与 Mania 长条默认行为.
#[derive(Debug, Clone, Copy, PartialEq, PartialOrd)]
pub struct SkinVersion(pub f32);

impl SkinVersion {
    pub const V1: Self = Self(1.0);
    pub const V2: Self = Self(2.0);
    pub const LATEST: Self = Self(2.7);

    pub fn is_v2(self) -> bool {
        self.0 >= 2.0
    }
}

impl Default for SkinVersion {
    fn default() -> Self {
        Self::V1
    }
}

/// 归一化后的 `skin.ini` 完整配置.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SkinConfig {
    pub version: SkinVersion,
    pub general: SkinGeneralConfig,
    pub colours: SkinColoursConfig,
    pub fonts: SkinFontsConfig,
    pub catch: SkinCatchConfig,
    /// 按键数 (`Keys`) 索引的 Mania 配置; 重复 `[Mania]` 段按字段合并.
    pub mania_keys: HashMap<u8, ManiaKeySkinConfig>,
}

/// `[General]` 中与谱面渲染和 HUD 相关的配置.
#[derive(Debug, Clone, PartialEq)]
pub struct SkinGeneralConfig {
    pub name: Option<String>,
    pub author: Option<String>,
    pub slider_ball_flip: bool,
    pub cursor_rotate: bool,
    pub cursor_expand: bool,
    pub cursor_centre: bool,
    pub cursor_trail_rotate: bool,
    pub slider_ball_frames: Option<u32>,
    pub hit_circle_overlay_above_number: bool,
    pub spinner_fade_playfield: bool,
    pub spinner_no_blink: bool,
    pub allow_slider_ball_tint: bool,
    /// 仅保留有限正值; 未配置或 `<= 0` 时为 `None`, 由各素材使用默认帧率.
    pub animation_framerate: Option<f64>,
    pub combo_burst_random: bool,
    pub slider_style: u8,
}

impl Default for SkinGeneralConfig {
    fn default() -> Self {
        Self {
            name: None,
            author: None,
            slider_ball_flip: true,
            cursor_rotate: true,
            cursor_expand: true,
            cursor_centre: true,
            cursor_trail_rotate: true,
            slider_ball_frames: None,
            hit_circle_overlay_above_number: true,
            spinner_fade_playfield: false,
            spinner_no_blink: false,
            allow_slider_ball_tint: false,
            animation_framerate: None,
            combo_burst_random: false,
            slider_style: 2,
        }
    }
}

/// `[Colours]` 中与游玩物件相关的配色.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SkinColoursConfig {
    /// `Combo1`..`Combo8` 按序号升序排列; 为空时回退到默认连击配色.
    pub combo_colours: Vec<Rgba>,
    pub slider_ball: Option<Rgba>,
    pub slider_border: Option<Rgba>,
    pub slider_track_override: Option<Rgba>,
    pub spinner_background: Option<Rgba>,
    pub spinner_approach_circle: Option<Rgba>,
    pub star_break_additive: Option<Rgba>,
}

/// `[Fonts]` 中的数字前缀与字距配置.
#[derive(Debug, Clone, PartialEq)]
pub struct SkinFontsConfig {
    pub hit_circle_prefix: String,
    pub hit_circle_overlap: i32,
    pub score_prefix: String,
    pub score_overlap: i32,
    pub combo_prefix: String,
    pub combo_overlap: i32,
}

impl Default for SkinFontsConfig {
    fn default() -> Self {
        Self {
            hit_circle_prefix: "default".to_string(),
            hit_circle_overlap: -2,
            score_prefix: "score".to_string(),
            score_overlap: 0,
            combo_prefix: "score".to_string(),
            combo_overlap: 0,
        }
    }
}

/// `[CatchTheBeat]` 中的 Hyperdash 配色覆盖.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SkinCatchConfig {
    pub hyper_dash: Option<Rgba>,
    pub hyper_dash_fruit: Option<Rgba>,
    pub hyper_dash_after_image: Option<Rgba>,
}

/// Mania 特殊轨位置 (`SpecialStyle`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ManiaSpecialStyle {
    #[default]
    None,
    Left,
    Right,
}

/// Mania 长条身部绘制方式 (`NoteBodyStyle`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ManiaNoteBodyStyle {
    Stretch,
    CascadeFromTop,
    CascadeFromBottom,
}

/// 单个键数对应的 `[Mania]` 配置.
///
/// 布局与开关保留 `Option` 以区分缺省与显式配置; 所有按列索引的 `HashMap` 均统一为 0-based 列号.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ManiaKeySkinConfig {
    pub keys: u8,
    pub column_start: Option<f32>,
    pub column_right: Option<f32>,
    pub column_spacing: Vec<f32>,
    pub column_width: Vec<f32>,
    pub column_line_width: Vec<f32>,
    pub barline_height: Option<f32>,
    pub lighting_n_width: Vec<f32>,
    pub lighting_l_width: Vec<f32>,
    pub width_for_note_height_scale: Option<f32>,
    pub hit_position: Option<f32>,
    pub light_position: Option<f32>,
    pub score_position: Option<f32>,
    pub combo_position: Option<f32>,
    pub judgement_line: Option<bool>,
    pub light_frame_per_second: Option<f64>,
    pub special_style: Option<ManiaSpecialStyle>,
    pub combo_burst_style: Option<u8>,
    pub split_stages: Option<bool>,
    pub stage_separation: Option<f32>,
    pub separate_score: Option<bool>,
    pub keys_under_notes: Option<bool>,
    pub upside_down: Option<bool>,
    pub key_flip_when_upside_down: Option<bool>,
    pub note_flip_when_upside_down: Option<bool>,
    pub note_body_style: Option<ManiaNoteBodyStyle>,
    pub note_body_style_cols: HashMap<u8, ManiaNoteBodyStyle>,
    /// 对应 `Colour1`..`ColourN`, 归一化为 0-based 列号.
    pub colour_columns: HashMap<u8, Rgba>,
    /// 对应 `ColourLight1`..`ColourLightN`, 归一化为 0-based 列号.
    pub colour_lights: HashMap<u8, Rgba>,
    pub colour_column_line: Option<Rgba>,
    pub colour_barline: Option<Rgba>,
    pub colour_judgement_line: Option<Rgba>,
    pub colour_key_warning: Option<Rgba>,
    pub colour_hold: Option<Rgba>,
    pub colour_break: Option<Rgba>,
    pub stage_left: Option<String>,
    pub stage_right: Option<String>,
    pub stage_bottom: Option<String>,
    pub stage_hint: Option<String>,
    pub stage_light: Option<String>,
    pub lighting_n: Option<String>,
    pub lighting_l: Option<String>,
    pub warning_arrow: Option<String>,
    pub hit_0: Option<String>,
    pub hit_50: Option<String>,
    pub hit_100: Option<String>,
    pub hit_200: Option<String>,
    pub hit_300: Option<String>,
    pub hit_300g: Option<String>,
    pub key_images: HashMap<u8, String>,
    pub key_images_down: HashMap<u8, String>,
    pub note_images: HashMap<u8, String>,
    pub note_images_head: HashMap<u8, String>,
    pub note_images_body: HashMap<u8, String>,
    pub note_images_tail: HashMap<u8, String>,
}

impl ManiaKeySkinConfig {
    pub fn new(keys: u8) -> Self {
        Self {
            keys,
            ..Self::default()
        }
    }

    /// 按列解析生效的长条身部样式; v2.5+ 默认顶部平铺, 更早版本默认拉伸.
    pub fn effective_note_body_style(&self, version: SkinVersion, col: u8) -> ManiaNoteBodyStyle {
        self.note_body_style_cols
            .get(&col)
            .copied()
            .or(self.note_body_style)
            .unwrap_or(if version.0 >= 2.5 {
                ManiaNoteBodyStyle::CascadeFromTop
            } else {
                ManiaNoteBodyStyle::Stretch
            })
    }
}

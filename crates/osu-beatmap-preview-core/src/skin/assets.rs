//! 四模式与通用皮肤素材的强类型集合。

use super::{SkinAnimation, SkinConfig, SkinSprite};

/// 已加载并按模块分类的皮肤数据与配置。
#[derive(Debug, Clone, Default)]
pub struct Skin {
    pub config: SkinConfig,
    pub common: CommonSkinAssets,
    pub standard: StandardSkinAssets,
    pub taiko: TaikoSkinAssets,
    pub catch: CatchSkinAssets,
    pub mania: ManiaSkinAssets,
}

impl Skin {
    /// 仅提供 HUD、光标等独立素材时，保留默认滑条样式。
    pub(crate) fn uses_legacy_slider(&self) -> bool {
        self.standard.hit_circle.is_some()
            || self.config.colours.slider_border.is_some()
            || self.config.colours.slider_track_override.is_some()
    }
}

/// 分数或连击使用的数字与符号贴图。
#[derive(Debug, Clone, Default)]
pub struct DigitSprites {
    pub digits: [Option<SkinSprite>; 10],
    pub comma: Option<SkinSprite>,
    pub dot: Option<SkinSprite>,
    pub percent: Option<SkinSprite>,
    pub x: Option<SkinSprite>,
}

/// 跨模式共用的 HUD，光标与通用判定素材。
#[derive(Debug, Clone, Default)]
pub struct CommonSkinAssets {
    pub cursor: Option<SkinSprite>,
    pub cursor_middle: Option<SkinSprite>,
    pub cursor_trail: Option<SkinSprite>,
    pub cursor_smoke: Option<SkinSprite>,
    pub cursor_particles: Option<SkinSprite>,
    pub scorebar_bg: Option<SkinSprite>,
    pub scorebar_colour: Option<SkinAnimation>,
    pub scorebar_ki: Option<SkinSprite>,
    pub scorebar_kidanger: Option<SkinSprite>,
    pub scorebar_kidanger2: Option<SkinSprite>,
    pub scorebar_marker: Option<SkinSprite>,
    pub score_digits: DigitSprites,
    pub combo_digits: DigitSprites,
    pub ranks: std::collections::HashMap<&'static str, SkinSprite>,
    pub hit_0: Option<SkinAnimation>,
    pub hit_50: Option<SkinAnimation>,
    pub hit_100: Option<SkinAnimation>,
    pub hit_100k: Option<SkinAnimation>,
    pub hit_300: Option<SkinAnimation>,
    pub hit_300g: Option<SkinAnimation>,
    pub hit_300k: Option<SkinAnimation>,
    pub count_ready: Option<SkinSprite>,
    pub count_3: Option<SkinSprite>,
    pub count_2: Option<SkinSprite>,
    pub count_1: Option<SkinSprite>,
    pub count_go: Option<SkinSprite>,
    pub section_pass: Option<SkinSprite>,
    pub section_fail: Option<SkinSprite>,
    pub play_skip: Option<SkinAnimation>,
    pub play_warning_arrow: Option<SkinSprite>,
}

/// Standard 模式游玩物件素材。
#[derive(Debug, Clone, Default)]
pub struct StandardSkinAssets {
    pub hit_circle: Option<SkinSprite>,
    pub hit_circle_overlay: Option<SkinSprite>,
    pub approach_circle: Option<SkinSprite>,
    pub hit_circle_digits: [Option<SkinSprite>; 10],
    pub lighting: Option<SkinSprite>,
    pub tick_miss: Option<SkinAnimation>,
    pub end_miss: Option<SkinAnimation>,
    pub particle_50: Option<SkinSprite>,
    pub particle_100: Option<SkinSprite>,
    pub particle_300: Option<SkinSprite>,
    pub slider_start_circle: Option<SkinSprite>,
    pub slider_start_circle_overlay: Option<SkinSprite>,
    pub slider_end_circle: Option<SkinSprite>,
    pub slider_end_circle_overlay: Option<SkinSprite>,
    pub slider_ball: Option<SkinAnimation>,
    pub slider_ball_nd: Option<SkinSprite>,
    pub slider_ball_spec: Option<SkinSprite>,
    pub slider_follow_circle: Option<SkinAnimation>,
    pub reverse_arrow: Option<SkinSprite>,
    pub slider_score_point: Option<SkinSprite>,
    pub follow_point: Option<SkinAnimation>,
    pub spinner_background: Option<SkinSprite>,
    pub spinner_circle: Option<SkinSprite>,
    pub spinner_approach_circle: Option<SkinSprite>,
    pub spinner_rpm: Option<SkinSprite>,
    pub spinner_clear: Option<SkinSprite>,
    pub spinner_spin: Option<SkinSprite>,
    pub spinner_metre: Option<SkinSprite>,
    pub spinner_osu: Option<SkinSprite>,
    pub spinner_top: Option<SkinSprite>,
    pub spinner_bottom: Option<SkinSprite>,
    pub spinner_middle: Option<SkinSprite>,
    pub spinner_middle2: Option<SkinSprite>,
    pub spinner_glow: Option<SkinSprite>,
}

/// Taiko 模式游玩物件，鼓面与专属判定素材。
#[derive(Debug, Clone, Default)]
pub struct TaikoSkinAssets {
    pub hit_circle: Option<SkinSprite>,
    pub hit_circle_overlay: Option<SkinAnimation>,
    pub big_circle: Option<SkinSprite>,
    pub big_circle_overlay: Option<SkinAnimation>,
    pub slider: Option<SkinSprite>,
    pub slider_fail: Option<SkinSprite>,
    pub roll_middle: Option<SkinSprite>,
    pub roll_end: Option<SkinSprite>,
    pub bar_line: Option<SkinSprite>,
    pub bar_left: Option<SkinSprite>,
    pub bar_right: Option<SkinSprite>,
    pub bar_right_glow: Option<SkinSprite>,
    pub drum_inner: Option<SkinSprite>,
    pub drum_outer: Option<SkinSprite>,
    pub glow: Option<SkinSprite>,
    pub hit_target: Option<SkinSprite>,
    pub hit_0: Option<SkinAnimation>,
    pub hit_100: Option<SkinAnimation>,
    pub hit_100k: Option<SkinAnimation>,
    pub hit_300: Option<SkinAnimation>,
    pub hit_300k: Option<SkinAnimation>,
    pub spinner_circle: Option<SkinSprite>,
    pub spinner_warning: Option<SkinSprite>,
    pub spinner_approach_circle: Option<SkinSprite>,
    pub spinner_osu: Option<SkinSprite>,
}

/// Catch 模式水果与接盘角色素材。
#[derive(Debug, Clone, Default)]
pub struct CatchSkinAssets {
    pub fruit_pear: Option<SkinSprite>,
    pub fruit_pear_overlay: Option<SkinSprite>,
    pub fruit_grapes: Option<SkinSprite>,
    pub fruit_grapes_overlay: Option<SkinSprite>,
    pub fruit_apple: Option<SkinSprite>,
    pub fruit_apple_overlay: Option<SkinSprite>,
    pub fruit_orange: Option<SkinSprite>,
    pub fruit_orange_overlay: Option<SkinSprite>,
    pub fruit_bananas: Option<SkinSprite>,
    pub fruit_bananas_overlay: Option<SkinSprite>,
    pub fruit_drop: Option<SkinSprite>,
    pub fruit_drop_overlay: Option<SkinSprite>,
    pub fruit_ryuuta: Option<SkinSprite>,
    pub explosion_1: Option<SkinSprite>,
    pub explosion_2: Option<SkinSprite>,
    pub catcher_idle: Option<SkinAnimation>,
    pub catcher_fail: Option<SkinAnimation>,
    pub catcher_kiai: Option<SkinAnimation>,
}

/// Mania 模式单列按键与音符素材。
#[derive(Debug, Clone, Default)]
pub struct ManiaColumnAssets {
    pub key: Option<SkinSprite>,
    pub key_down: Option<SkinSprite>,
    pub note: Option<SkinAnimation>,
    pub note_head: Option<SkinAnimation>,
    pub note_body: Option<SkinAnimation>,
    pub note_tail: Option<SkinAnimation>,
}

/// Mania 模式分列音符，轨道，光效与专属判定素材。
#[derive(Debug, Clone, Default)]
pub struct ManiaSkinAssets {
    pub columns: Vec<ManiaColumnAssets>,
    pub stage_left: Option<SkinSprite>,
    pub stage_right: Option<SkinSprite>,
    pub stage_bottom: Option<SkinSprite>,
    pub stage_hint: Option<SkinSprite>,
    pub stage_light: Option<SkinAnimation>,
    pub warning_arrow: Option<SkinSprite>,
    pub lighting_n: Option<SkinAnimation>,
    pub lighting_l: Option<SkinAnimation>,
    pub hit_0: Option<SkinAnimation>,
    pub hit_50: Option<SkinAnimation>,
    pub hit_100: Option<SkinAnimation>,
    pub hit_200: Option<SkinAnimation>,
    pub hit_300: Option<SkinAnimation>,
    pub hit_300g: Option<SkinAnimation>,
}

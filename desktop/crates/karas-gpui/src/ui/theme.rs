use std::collections::BTreeSet;

use gpui::{
    Hsla, SharedString, TextSystem, WindowAppearance, WindowBackgroundAppearance, font, px, rgb,
};
use karas_core::system::config::KarasConfig;
use parking_lot::Mutex;

use crate::platform::{fonts, frame};

/// Complete design-token palette matching Karas's 7 authentic themes.
#[derive(Debug, Clone, Copy)]
#[allow(dead_code)]
pub struct KarasTheme {
    pub dark: bool,
    pub id: &'static str,
    pub bg: Hsla,
    pub canvas_bg: Hsla,
    pub sidebar_bg: Hsla,
    pub card: Hsla,
    pub popover: Hsla,
    pub composer_bg: Hsla,
    pub code_bg: Hsla,
    pub code_border: Hsla,

    pub fg: Hsla,
    pub fg_secondary: Hsla,
    pub muted_fg: Hsla,
    pub row_fg: Hsla,

    pub primary: Hsla,
    pub primary_fg: Hsla,
    /// The cursor of the terminal.
    pub cursor: Hsla,
    pub muted: Hsla,
    pub hover: Hsla,
    pub selected: Hsla,
    pub border: Hsla,
    pub divider: Hsla,

    pub user_bubble_bg: Hsla,
    pub user_bubble_fg: Hsla,

    pub success: Hsla,
    pub warning: Hsla,
    pub danger: Hsla,
    pub amber: Hsla,

    pub fonts: Fonts,
}

fn hex(v: u32) -> Hsla {
    rgb(v).into()
}

pub fn with_alpha(mut c: Hsla, a: f32) -> Hsla {
    c.a = a.clamp(0.0, 1.0);
    c
}

/// The family to ask the platform for, given a font setting. "System" is the setting's name for
/// the platform font; asked for as a family it resolves to a fallback that has no bold.
pub fn font_family(setting: &str) -> SharedString {
    let name = setting.trim();
    if name.is_empty() || name.eq_ignore_ascii_case("system") {
        SharedString::new_static(fonts::of_system())
    } else {
        name.to_string().into()
    }
}

const BUNDLED_MONO_FONT: &str = "JetBrainsMono Nerd Font Mono";

/// The same for the font of the terminal, which has to be of fixed width.
pub fn resolve_terminal_font(raw: &str) -> SharedString {
    let first = raw
        .split(',')
        .next()
        .unwrap_or("")
        .trim()
        .trim_matches(|c| c == '"' || c == '\'');
    let lower = first.to_ascii_lowercase();
    if lower.is_empty()
        || lower == "jetbrains mono"
        || lower == "jetbrainsmono"
        || lower == "jetbrains mono nerd font"
        || lower == "jetbrainsmono nerd font"
        || lower == "monospace"
        || lower == "ui-monospace"
    {
        BUNDLED_MONO_FONT.into()
    } else {
        SharedString::from(first.to_string())
    }
}

/// The families of what isn't in the font of the conversation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fonts {
    pub ui: &'static str,
    /// Of the terminal, of code, and of the small times, counts, paths and keys beside other text.
    pub mono: &'static str,
    /// How wide a digit is in `mono`, for a size of one.
    digit: f32,
}

impl Fonts {
    fn bundled() -> Self {
        Self { ui: fonts::of_system(), mono: BUNDLED_MONO_FONT, digit: 0.6 }
    }

    fn of(cfg: &KarasConfig, system: &TextSystem) -> Self {
        let ui = keep(font_family(&cfg.ui.font));
        let mono = resolve_terminal_font(&cfg.terminal.font);
        let id = system.resolve_font(&font(mono.clone()));
        let width = |ch| system.advance(id, px(100.0), ch).map_or(0.0, |it| f32::from(it.width));
        // A font that isn't there is replaced by one that isn't of fixed width either.
        if width('0') == 0.0 || (width('M') - width('i')).abs() > 1.0 {
            return Self { ui, ..Self::bundled() };
        }
        Self { ui, mono: keep(mono), digit: width('0') / 100.0 }
    }

    pub fn digit_width(self, size: f32) -> f32 {
        size * self.digit
    }
}

/// Keeps a name for good, so that a theme can be copied. There are as many as fonts were chosen.
fn keep(name: SharedString) -> &'static str {
    static NAMES: Mutex<BTreeSet<&'static str>> = Mutex::new(BTreeSet::new());
    let mut names = NAMES.lock();
    if let Some(kept) = names.get(name.as_ref()) {
        return kept;
    }
    let kept: &'static str = Box::leak(name.as_ref().into());
    names.insert(kept);
    kept
}

pub fn hex_to_hsla(raw: &str) -> Hsla {
    let clean = raw.trim().trim_start_matches('#');
    let val = u32::from_str_radix(clean, 16).unwrap_or(0x7aa2f7);
    hex(val)
}

impl KarasTheme {
    pub fn resolve(cfg: &KarasConfig, os_appearance: WindowAppearance) -> Self {
        let mut theme = Self::preset(cfg, os_appearance);
        let window = &cfg.window;
        if let Some(color) = &window.sidebar_color {
            theme.sidebar_bg = theme.readable_ground(hex_to_hsla(color));
        }
        if let Some(color) = &window.main_color {
            theme.recolor_main(theme.readable_ground(hex_to_hsla(color)));
        }
        if window.sidebar_color.is_some() || window.main_color.is_some() {
            // Rows lie on either pane, so what marks them can't have a color of its own.
            theme.hover = with_alpha(theme.fg, 0.055);
            theme.selected = with_alpha(theme.fg, 0.105);
        }
        theme
    }

    /// With the fonts of the settings rather than the usual ones.
    pub fn with_fonts(self, cfg: &KarasConfig, system: &TextSystem) -> Self {
        Self { fonts: Fonts::of(cfg, system), ..self }
    }

    /// The same without the colors of one's own, for what lies over both panes.
    pub fn plain(&self, cfg: &KarasConfig) -> Self {
        let appearance = if self.dark { WindowAppearance::Dark } else { WindowAppearance::Light };
        Self { fonts: self.fonts, ..Self::preset(cfg, appearance) }
    }

    fn preset(cfg: &KarasConfig, os_appearance: WindowAppearance) -> Self {
        let os_dark = matches!(
            os_appearance,
            WindowAppearance::Dark | WindowAppearance::VibrantDark
        );
        let dark = match cfg.appearance.as_str() {
            "light" => false,
            "dark" => true,
            _ => os_dark,
        };
        if !dark {
            return Self::paper();
        }
        match cfg.theme.as_str() {
            "catppuccin-mocha" => Self::catppuccin_mocha(),
            "graphite" => Self::graphite(),
            "ink" => Self::ink(),
            "moss" => Self::moss(),
            "atom-one-dark" => Self::atom_one_dark(),
            "paper" => Self::herdr(),
            _ => Self::herdr(),
        }
    }

    /// For what is drawn for a phone, in the colours it has there.
    pub fn of_phone(dark: bool, ink: &str, ground: &str) -> Self {
        let preset = if dark { Self::herdr() } else { Self::paper() };
        Self { fg: hex_to_hsla(ink), code_bg: hex_to_hsla(ground), ..preset }
    }

    /// `color` as dark, or in a light theme as light, as the text on it needs it to be.
    pub fn readable_ground(&self, mut color: Hsla) -> Hsla {
        color.l = if self.dark { color.l.min(0.2) } else { color.l.max(0.9) };
        color
    }

    /// Gives the main pane a color, and what lies on it the same one, as much lighter or darker
    /// than the pane as before.
    fn recolor_main(&mut self, color: Hsla) {
        let was = self.canvas_bg.l;
        for surface in [
            &mut self.card,
            &mut self.composer_bg,
            &mut self.code_bg,
            &mut self.code_border,
            &mut self.user_bubble_bg,
        ] {
            let l = (color.l + surface.l - was).clamp(0.0, 1.0);
            *surface = Hsla { l, a: surface.a, ..color };
        }
        self.bg = color;
        self.canvas_bg = color;
    }

    pub fn herdr() -> Self {
        Self::dark_preset(
            "herdr",
            0x141417, // sidebar (slightly deeper charcoal like reference)
            0x1a1a1e, // main canvas
            0x232327, // card
            0x26262b, // popover
            0x212126, // composer
            0x1f1f24, // code_bg
            0x2e2e35, // code_border
            0xededf1, // fg
            0xb9b9c1, // fg_secondary
            0x8b8b94, // muted_fg
            0x6aa6ff, // primary
            0x111318, // primary_fg
            0x2d2d33, // muted
            0x26262d, // hover
            0x2f3038, // selected
            0x303038, // border
            0x27272e, // divider
            0x2a2a30, // user bubble
        )
    }

    /// The colors of the Catppuccin Mocha theme people use in Herdr.
    pub fn catppuccin_mocha() -> Self {
        let mocha = Self::dark_preset(
            "catppuccin-mocha",
            0x181825,
            0x1e1e2e,
            0x26263a,
            0x181825,
            0x252538,
            0x181825,
            0x313244,
            0xcdd6f4,
            0xbac2de,
            0x9399b2,
            0xcba6f7,
            0x1e1e2e,
            0x2a2b3c,
            0x313244,
            0x45475a,
            0x313244,
            0x313244,
            0x313244,
        );
        Self {
            cursor: hex(0xf5c2e7),
            success: hex(0xa6e3a1),
            warning: hex(0xf9e2af),
            danger: hex(0xf38ba8),
            ..mocha
        }
    }

    pub fn graphite() -> Self {
        Self::dark_preset(
            "graphite",
            0x131519,
            0x17191d,
            0x202329,
            0x242830,
            0x1e2127,
            0x1c1f25,
            0x2c3039,
            0xe8ecf2,
            0xb7c0ce,
            0x8891a0,
            0x96b2d7,
            0x12151a,
            0x2a2e36,
            0x242830,
            0x2d323c,
            0x313640,
            0x272b33,
            0x272b33,
        )
    }

    pub fn ink() -> Self {
        Self::dark_preset(
            "ink",
            0x101216,
            0x14161a,
            0x1c2028,
            0x202530,
            0x1a1e26,
            0x181b22,
            0x272d3c,
            0xe6ebf5,
            0xb2bdd4,
            0x7f8aa3,
            0x7aa2f7,
            0x0f1218,
            0x242936,
            0x1f2430,
            0x282e3d,
            0x2b3142,
            0x222735,
            0x222735,
        )
    }

    pub fn moss() -> Self {
        Self::dark_preset(
            "moss",
            0x141816,
            0x181d1a,
            0x212824,
            0x262e29,
            0x1e2521,
            0x1c221e,
            0x2d3730,
            0xe5eee7,
            0xb5c5b9,
            0x889a8e,
            0x8bc48a,
            0x111713,
            0x2a332d,
            0x242d27,
            0x2c3630,
            0x323d36,
            0x28312b,
            0x27302a,
        )
    }

    pub fn atom_one_dark() -> Self {
        Self::dark_preset(
            "atom-one-dark",
            0x1c2026,
            0x21252b,
            0x282c34,
            0x2c313a,
            0x262a32,
            0x1d2026,
            0x313640,
            0xdcdfe4,
            0xabb2bf,
            0x8b94a5,
            0x61afef,
            0x181b20,
            0x323842,
            0x2c313b,
            0x333944,
            0x393f4a,
            0x2e333d,
            0x2e343e,
        )
    }

    pub fn paper() -> Self {
        Self {
            dark: false,
            id: "paper",
            bg: hex(0xf5f6f8),
            canvas_bg: hex(0xffffff),
            sidebar_bg: hex(0xf4f5f7),
            card: hex(0xffffff),
            popover: hex(0xffffff),
            composer_bg: hex(0xffffff),
            code_bg: hex(0xf7f8fa),
            code_border: hex(0xe6e7ec),
            fg: hex(0x1c1c21),
            fg_secondary: hex(0x4b4b53),
            muted_fg: hex(0x7c7c86),
            row_fg: hex(0x4b4b53),
            primary: hex(0x4078f2),
            primary_fg: hex(0xffffff),
            cursor: hex(0x4078f2),
            muted: hex(0xf0f1f4),
            hover: hex(0xebedf1),
            selected: hex(0xe7ecf8),
            border: hex(0xe3e4e9),
            divider: hex(0xe8e9ee),
            user_bubble_bg: hex(0xf1f2f5),
            user_bubble_fg: hex(0x1c1c21),
            success: hex(0x3a9d5c),
            warning: hex(0xc18401),
            danger: hex(0xd64545),
            amber: hex(0xc48b2d),
            fonts: Fonts::bundled(),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn dark_preset(
        id: &'static str,
        sidebar_bg: u32,
        canvas_bg: u32,
        card: u32,
        popover: u32,
        composer_bg: u32,
        code_bg: u32,
        code_border: u32,
        fg: u32,
        fg_secondary: u32,
        muted_fg: u32,
        primary: u32,
        primary_fg: u32,
        muted: u32,
        hover: u32,
        selected: u32,
        border: u32,
        divider: u32,
        user_bubble_bg: u32,
    ) -> Self {
        Self {
            dark: true,
            id,
            bg: hex(canvas_bg),
            canvas_bg: hex(canvas_bg),
            sidebar_bg: hex(sidebar_bg),
            card: hex(card),
            popover: hex(popover),
            composer_bg: hex(composer_bg),
            code_bg: hex(code_bg),
            code_border: hex(code_border),
            fg: hex(fg),
            fg_secondary: hex(fg_secondary),
            muted_fg: hex(muted_fg),
            row_fg: hex(fg_secondary),
            primary: hex(primary),
            primary_fg: hex(primary_fg),
            cursor: hex(primary),
            muted: hex(muted),
            hover: hex(hover),
            selected: hex(selected),
            border: hex(border),
            divider: hex(divider),
            user_bubble_bg: hex(user_bubble_bg),
            user_bubble_fg: hex(fg),
            success: hex(0x58c98a),
            warning: hex(0xe5b567),
            danger: hex(0xf07178),
            amber: hex(0xc79f62),
            fonts: Fonts::bundled(),
        }
    }

    /// What groups rows in a dialog, without a border. Light cards are as white as the dialog.
    pub fn group_bg(&self) -> Hsla {
        if self.dark { self.card } else { self.bg }
    }

    /// Context usage tier color matching Karas's 50% / 75% / 90% progression.
    pub fn context_tier_color(&self, pct: f64) -> Hsla {
        if pct >= 90.0 {
            if self.dark {
                hex(0xc97b74)
            } else {
                hex(0xb84a45)
            }
        } else if pct >= 75.0 {
            if self.dark {
                hex(0xd4966e)
            } else {
                hex(0xb86f3e)
            }
        } else if pct >= 50.0 {
            if self.dark {
                hex(0xc7b48b)
            } else {
                hex(0xac9371)
            }
        } else {
            self.primary
        }
    }

    /// WindowBackgroundAppearance driven by settings.jsonc `window.material`.
    pub fn window_background_appearance(cfg: &KarasConfig) -> WindowBackgroundAppearance {
        if cfg.window.image.is_none() && Self::is_see_through(cfg) {
            WindowBackgroundAppearance::Blurred
        } else {
            WindowBackgroundAppearance::Opaque
        }
    }

    /// Whether the panes let what is behind them through: the desktop or a picture.
    pub fn is_see_through(cfg: &KarasConfig) -> bool {
        cfg.window.image.is_some()
            || frame::has_glass() && matches!(cfg.window.material.as_str(), "sidebar" | "frosted" | "glass" | "glass-clear")
    }

    /// The ground of the window, around the main pane. The sidebar is part of it.
    pub fn ground_fill(&self, cfg: &KarasConfig) -> Hsla {
        with_alpha(self.sidebar_bg, Self::ground_cover(cfg) as f32)
    }

    /// How much of the blurred desktop the ground covers.
    pub fn ground_cover(cfg: &KarasConfig) -> f64 {
        let op = cfg.window.opacity.clamp(0.35, 1.0);
        match cfg.window.material.as_str() {
            _ if cfg.window.image.is_some() => op,
            "sidebar" | "frosted" => op,
            "glass" => op * 0.88,
            "glass-clear" => op * 0.74,
            _ => 1.0,
        }
    }

    /// How much of the blurred desktop the main pane covers. Left to itself it is more than the
    /// ground, for the text to read there. As much as the ground keeps the two colors as far apart
    /// as they are in the theme, whatever is behind the window.
    pub fn main_cover(cfg: &KarasConfig) -> f64 {
        let op = cfg.window.opacity.clamp(0.35, 1.0);
        let usual = match cfg.window.material.as_str() {
            _ if cfg.window.image.is_some() => op,
            "frosted" => 1.0 - (1.0 - op) * 0.45,
            "glass" => 1.0 - (1.0 - op) * 0.75,
            "glass-clear" => op * 0.9,
            _ => return 1.0,
        };
        cfg.window.main_opacity.unwrap_or(usual).clamp(0.35, 1.0)
    }

    pub fn main_fill(&self, cfg: &KarasConfig) -> Hsla {
        with_alpha(self.canvas_bg, Self::main_cover(cfg) as f32)
    }

    /// Curated 16-color ANSI palette tailored for each of Karas's 7 authentic themes.
    /// Ensures ANSI-0..15 remain vivid and legible against both dark and Paper Light canvases.
    pub fn terminal_ansi16(&self) -> [u32; 16] {
        if !self.dark {
            // Paper Light: deep ink-calibrated ANSI tones with strong WCAG contrast on #f7f7f8.
            return [
                0x1f2328, // 0 black
                0xcf222e, // 1 red
                0x1a7f37, // 2 green
                0x9a6700, // 3 yellow/ochre
                0x0969da, // 4 blue
                0x8250df, // 5 magenta
                0x0e7490, // 6 cyan
                0x57606a, // 7 white (slate ink on paper)
                0x4b5563, // 8 bright black (graphite)
                0xa40e26, // 9 bright red
                0x116329, // 10 bright green
                0x7d4e00, // 11 bright yellow
                0x0550ae, // 12 bright blue
                0x6639ba, // 13 bright magenta
                0x155e75, // 14 bright cyan
                0x24292f, // 15 bright white (deep charcoal ink on paper)
            ];
        }
        match self.id {
            "catppuccin-mocha" => [
                0x45475a, 0xf38ba8, 0xa6e3a1, 0xf9e2af, 0x89b4fa, 0xf5c2e7, 0x94e2d5, 0xbac2de,
                0x585b70, 0xf7aec2, 0xc2ecbf, 0xfcd682, 0xaeccfc, 0xf398da, 0xb1eae1, 0xa6adc8,
            ],
            "atom-one-dark" => [
                0x4b5263, 0xe06c75, 0x98c379, 0xe5c07b, 0x61afef, 0xc678dd, 0x56b6c2, 0xabb2bf,
                0x636d83, 0xe06c75, 0x98c379, 0xe5c07b, 0x61afef, 0xc678dd, 0x56b6c2, 0xdce0e8,
            ],
            "moss" => [
                0x3e4b45, 0xe57a82, 0x73c991, 0xdcc07a, 0x6fa8dc, 0xc394d8, 0x66c2b4, 0xc6d1cb,
                0x586860, 0xf08f96, 0x8ad8a6, 0xead193, 0x8bc0ef, 0xd5ace8, 0x81d6c8, 0xe8efe9,
            ],
            "graphite" => [
                0x484b52, 0xe87b80, 0x72c693, 0xe2be74, 0x7aa2f7, 0xc492e8, 0x67c4c9, 0xc9cdd4,
                0x686d78, 0xf49196, 0x8bd6a8, 0xefcf8c, 0x94b6fb, 0xd4aaf2, 0x80d7dc, 0xebedf2,
            ],
            "ink" => [
                0x444954, 0xea7a84, 0x6fd099, 0xe5c176, 0x74a4f8, 0xc391eb, 0x67c9d1, 0xc8ceda,
                0x636a7a, 0xf59099, 0x8be0ae, 0xf1d38e, 0x8fb9fc, 0xd4aaf5, 0x82dce3, 0xeaf0fa,
            ],
            // Default: Herdr dark
            _ => [
                0x4a4e57, 0xf07178, 0x73d096, 0xe5c07b, 0x7aa2f7, 0xc792ea, 0x73daca, 0xc8ccd4,
                0x69707d, 0xff8b92, 0x92e0af, 0xf2d394, 0x95b7ff, 0xd9acf5, 0x8fe8da, 0xededf1,
            ],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_terminal_font_maps_jetbrains_and_css_stacks_to_bundled_mono() {
        assert_eq!(resolve_terminal_font("").as_ref(), BUNDLED_MONO_FONT);
        assert_eq!(resolve_terminal_font("JetBrains Mono").as_ref(), BUNDLED_MONO_FONT);
        assert_eq!(
            resolve_terminal_font("\"JetBrains Mono\", Menlo, monospace").as_ref(),
            BUNDLED_MONO_FONT
        );
        assert_eq!(resolve_terminal_font("monospace").as_ref(), BUNDLED_MONO_FONT);
        assert_eq!(resolve_terminal_font("Menlo").as_ref(), "Menlo");
    }

    #[test]
    fn each_pane_takes_a_color_that_its_text_can_be_read_on() {
        let theme = |appearance: &str, sidebar: Option<&str>, main: Option<&str>| {
            let mut cfg = KarasConfig { appearance: appearance.to_string(), ..Default::default() };
            cfg.window.sidebar_color = sidebar.map(str::to_string);
            cfg.window.main_color = main.map(str::to_string);
            KarasTheme::resolve(&cfg, WindowAppearance::Dark)
        };
        let plain = theme("dark", None, None);
        let sidebar = theme("dark", Some("#16213d"), None);
        assert_eq!(sidebar.sidebar_bg, hex(0x16213d));
        assert_eq!((sidebar.canvas_bg, sidebar.card), (plain.canvas_bg, plain.card));

        let main = theme("dark", None, Some("#ff8800"));
        assert_eq!(main.sidebar_bg, plain.sidebar_bg);
        assert_eq!((main.canvas_bg.l, main.canvas_bg.h), (0.2, hex(0xff8800).h));
        assert!(main.card.l > main.canvas_bg.l);
        assert!(theme("light", None, Some("#16213d")).canvas_bg.l >= 0.9);
    }
}

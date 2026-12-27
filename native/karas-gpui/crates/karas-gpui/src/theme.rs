use gpui::{Hsla, WindowAppearance, WindowBackgroundAppearance, hsla, rgb};
use karas_core::config::KarasConfig;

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
}

fn hex(v: u32) -> Hsla {
    rgb(v).into()
}

pub fn with_alpha(mut c: Hsla, a: f32) -> Hsla {
    c.a = a.clamp(0.0, 1.0);
    c
}

pub fn hex_to_hsla(raw: &str) -> Hsla {
    let clean = raw.trim().trim_start_matches('#');
    let val = u32::from_str_radix(clean, 16).unwrap_or(0x7aa2f7);
    hex(val)
}

impl KarasTheme {
    pub fn resolve(cfg: &KarasConfig, os_appearance: WindowAppearance) -> Self {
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

    pub fn catppuccin_mocha() -> Self {
        Self::dark_preset(
            "catppuccin-mocha",
            0x181825,
            0x1e1e2e,
            0x26263a,
            0x2a2a40,
            0x252538,
            0x181825,
            0x313244,
            0xcdd6f4,
            0xbac2de,
            0x9399b2,
            0x89b4fa,
            0x11111b,
            0x313244,
            0x2b2c40,
            0x363850,
            0x3c3e56,
            0x313244,
            0x313244,
        )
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
        }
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
        match cfg.window.material.as_str() {
            "sidebar" | "frosted" | "glass" | "glass-clear" => WindowBackgroundAppearance::Blurred,
            _ => WindowBackgroundAppearance::Opaque,
        }
    }

    #[allow(dead_code)]
    pub fn root_fill(&self, cfg: &KarasConfig) -> Hsla {
        match cfg.window.material.as_str() {
            "sidebar" | "frosted" | "glass" | "glass-clear" => hsla(0.0, 0.0, 0.0, 0.0),
            _ => self.bg,
        }
    }

    pub fn sidebar_fill(&self, cfg: &KarasConfig) -> Hsla {
        let op = cfg.window.opacity.clamp(0.35, 1.0) as f32;
        match cfg.window.material.as_str() {
            "sidebar" => with_alpha(self.sidebar_bg, (op * 0.72).min(0.92)),
            "frosted" => with_alpha(self.sidebar_bg, (op * 0.68).min(0.92)),
            "glass" | "glass-clear" => with_alpha(self.sidebar_bg, (op * 0.56).min(0.86)),
            _ => self.sidebar_bg,
        }
    }

    pub fn main_fill(&self, cfg: &KarasConfig) -> Hsla {
        let op = cfg.window.opacity.clamp(0.35, 1.0) as f32;
        match cfg.window.material.as_str() {
            "sidebar" => self.canvas_bg,
            "frosted" => with_alpha(self.canvas_bg, op),
            "glass" => with_alpha(self.canvas_bg, (op * 0.88).min(0.94)),
            "glass-clear" => with_alpha(self.canvas_bg, (op * 0.76).min(0.88)),
            _ => self.canvas_bg,
        }
    }
}

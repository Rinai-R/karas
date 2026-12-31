//! Native GPUI Rich Media & Typography Suite:
//! - LaTeX: display `$$...$$` typeset by RaTeX (KaTeX layout), inline `$...$` as Unicode
//! - Theme-aware SVG CSS-variable resolver (`var(--fg)`, `var(--accent)`, `currentColor`, ...) -> GPUI `SvgRenderer` Retina BGRA cache
//! - Unified `diff` colored gutter block renderer (`+added` / `-removed` / `@@ hunk`)

use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::sync::{Arc, LazyLock};

use gpui::{
    AnyElement, CursorStyle, FontWeight, Hsla, ImageSource, ObjectFit, RenderImage,
    SharedString, SvgRenderer, div, hsla, img, prelude::*, px, relative,
};
use karas_core::i18n::{Lang, tr};
use parking_lot::Mutex;
use ratex_layout::LayoutOptions;
use ratex_svg::{SvgColorSyntax, SvgOptions};
use ratex_types::color::Color as MathColor;
use ratex_types::math_style::MathStyle;
use regex::Regex;

use crate::chat_selection::tell_lines;
use crate::mark::Key;
use crate::components::svg_icon;
use crate::image_cache::CachedImage;
use crate::mermaid::diagram_now;
use crate::theme::{KarasTheme, with_alpha};
const MONO_FONT: &str = "JetBrainsMono Nerd Font Mono";
const MAX_SVG_CACHE: usize = 256;

static SVG_CACHE: LazyLock<Mutex<HashMap<(u64, &'static str, bool), Option<CachedImage>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// A picture to be seen on its own.
#[derive(Clone)]
pub struct LightboxItem {
    pub title: String,
    pub render: Arc<RenderImage>,
    pub width: u32,
    pub height: u32,
    pub source_path: Option<String>,
    /// What it is drawn from, if that isn't pixels.
    pub drawing: Option<Drawing>,
}

/// The source of a picture that is sharp at any size.
#[derive(Clone)]
pub enum Drawing {
    Mermaid(Arc<str>),
    Svg(Arc<str>),
}

impl Drawing {
    pub fn source(&self) -> &str {
        match self {
            Self::Mermaid(source) | Self::Svg(source) => source,
        }
    }

    /// Its SVG, which may still name colours of the theme.
    pub fn svg(&self, th: KarasTheme, renderer: &SvgRenderer) -> Option<Arc<str>> {
        match self {
            Self::Mermaid(source) => diagram_now(source, th, renderer),
            Self::Svg(source) => Some(source.clone()),
        }
    }
}

pub fn fast_hash(s: &str) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    s.hash(&mut h);
    h.finish()
}

pub fn hsla_to_hex(c: Hsla) -> String {
    let rgb = c.to_rgb();
    let r = (rgb.r.clamp(0.0, 1.0) * 255.0).round() as u8;
    let g = (rgb.g.clamp(0.0, 1.0) * 255.0).round() as u8;
    let b = (rgb.b.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("#{r:02x}{g:02x}{b:02x}")
}

// =========================================================================
// 1. LaTeX Math Engine (Inline $...$ + Display $$...$$)
// =========================================================================

/// Whether the text between two `$` is prose between two prices (`$99 or $199`).
pub fn looks_like_currency(inner: &str) -> bool {
    inner.starts_with(|c: char| c.is_ascii_digit())
        && !inner.contains(['\\', '^', '_', '='])
        && inner.contains(|c: char| c.is_whitespace() || c > '\x7f')
}

static RE_BEGIN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\\begin\{(?:array|tabular)\}\{[^}]*\}|\\begin\{[^}]*\}").expect("valid regex")
});
static RE_END: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\\end\{[^}]*\}").expect("valid regex"));
static RE_COMMAND: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\\([A-Za-z]+)").expect("valid regex"));
static RE_ESCAPED: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\\([%$&#_ ])").expect("valid regex"));

/// Stand-ins for literal `\{` `\}` while grouping braces are stripped.
const LBRACE: &str = "\u{E000}";
const RBRACE: &str = "\u{E001}";

/// Approximates inline LaTeX in Unicode, since it has to flow within a line of text.
pub fn latex_to_unicode(src: &str) -> String {
    let mut s = src
        .trim()
        .replace("\\{", LBRACE)
        .replace("\\}", RBRACE)
        .replace("\\|", "‖")
        .replace("\\dfrac", "\\frac")
        .replace("\\tfrac", "\\frac");
    if s.contains("\\begin") {
        s = RE_BEGIN.replace_all(&s, "[ ").into_owned();
        s = RE_END.replace_all(&s, " ]").into_owned();
        s = s.replace("\\\\", " ; ").replace('&', " ");
    }
    // Strip display sizing commands cleanly.
    for cmd in [
        "\\displaystyle",
        "\\textstyle",
        "\\left",
        "\\right",
        "\\big",
        "\\Big",
        "\\bigg",
        "\\Bigg",
    ] {
        s = replace_latex_token(&s, cmd, "");
    }
    for cmd in ["\\quad", "\\qquad"] {
        s = replace_latex_token(&s, cmd, "  ");
    }
    for cmd in ["\\,", "\\;", "\\!", "\\:"] {
        s = s.replace(cmd, " ");
    }

    // Expand \frac{a}{b} -> (a)/(b) or a/b recursively.
    while let Some(pos) = s.find("\\frac") {
        let after = pos + 5;
        if let Some((num, next1)) = read_braced_arg(&s, after)
            && let Some((den, next2)) = read_braced_arg(&s, next1)
        {
            let n = latex_to_unicode(&num);
            let d = latex_to_unicode(&den);
            let nf = if needs_parens(&n) {
                format!("({n})")
            } else {
                n
            };
            let df = if needs_parens(&d) {
                format!("({d})")
            } else {
                d
            };
            s.replace_range(pos..next2, &format!("{nf}/{df}"));
        } else {
            break;
        }
    }

    // Expand \sqrt{x} -> √(x) or √x.
    while let Some(pos) = s.find("\\sqrt") {
        let after = pos + 5;
        if let Some((arg, next)) = read_braced_arg(&s, after) {
            let inner = latex_to_unicode(&arg);
            let rep = if inner.chars().count() <= 2 {
                format!("√{inner}")
            } else {
                format!("√({inner})")
            };
            s.replace_range(pos..next, &rep);
        } else {
            break;
        }
    }

    // Accents become combining marks: \hat{y} -> ŷ. A long base keeps no accent.
    for (cmd, mark) in [
        ("\\widehat", '\u{302}'),
        ("\\widetilde", '\u{303}'),
        ("\\overline", '\u{304}'),
        ("\\hat", '\u{302}'),
        ("\\tilde", '\u{303}'),
        ("\\bar", '\u{304}'),
        ("\\vec", '\u{20D7}'),
        ("\\dot", '\u{307}'),
    ] {
        let mut from = 0;
        while let Some(pos) = s[from..].find(cmd).map(|p| from + p) {
            let after = pos + cmd.len();
            from = after;
            if s[after..].starts_with(|c: char| c.is_ascii_alphabetic()) {
                continue; // A longer command, such as \dots.
            }
            let Some((arg, next)) = read_braced_arg(&s, after) else {
                break;
            };
            let mut inner = latex_to_unicode(&arg);
            if inner.chars().count() == 1 {
                inner.push(mark);
            }
            s.replace_range(pos..next, &inner);
            from = pos + inner.len();
        }
    }

    // Unwrap formatting wrappers: \text{...}, \mathrm{...}, \mathbf{...}, \mathcal{...}, \operatorname{...}.
    for wrap in [
        "\\operatorname",
        "\\boldsymbol",
        "\\mathcal",
        "\\mathbb",
        "\\mathbf",
        "\\mathrm",
        "\\mathit",
        "\\mathsf",
        "\\textbf",
        "\\textrm",
        "\\textit",
        "\\text",
        "\\bm{",
    ] {
        while let Some(pos) = s.find(wrap) {
            let after = pos + wrap.trim_end_matches('{').len();
            if let Some((arg, next)) = read_braced_arg(&s, after) {
                let inner = latex_to_unicode(&arg);
                s.replace_range(pos..next, &inner);
            } else {
                break;
            }
        }
    }

    // Replace Greek letters and standard LaTeX math symbols (longest names first).
    let symbols: &[(&str, &str)] = &[
        ("\\Leftrightarrow", "⇔"),
        ("\\leftrightarrow", "↔"),
        ("\\Rightarrow", "⇒"),
        ("\\Leftarrow", "⇐"),
        ("\\rightarrow", "→"),
        ("\\leftarrow", "←"),
        ("\\subseteq", "⊆"),
        ("\\supseteq", "⊇"),
        ("\\varepsilon", "ε"),
        ("\\varphi", "φ"),
        ("\\vartheta", "ϑ"),
        ("\\partial", "∂"),
        ("\\approx", "≈"),
        ("\\propto", "∝"),
        ("\\forall", "∀"),
        ("\\exists", "∃"),
        ("\\subset", "⊂"),
        ("\\supset", "⊃"),
        ("\\lambda", "λ"),
        ("\\Lambda", "Λ"),
        ("\\mapsto", "↦"),
        ("\\infty", "∞"),
        ("\\nabla", "∇"),
        ("\\equiv", "≡"),
        ("\\times", "×"),
        ("\\notin", "∉"),
        ("\\alpha", "α"),
        ("\\gamma", "γ"),
        ("\\Gamma", "Γ"),
        ("\\delta", "δ"),
        ("\\Delta", "Δ"),
        ("\\theta", "θ"),
        ("\\Theta", "Θ"),
        ("\\kappa", "κ"),
        ("\\sigma", "σ"),
        ("\\Sigma", "Σ"),
        ("\\omega", "ω"),
        ("\\Omega", "Ω"),
        ("\\upsilon", "υ"),
        ("\\cdot", "·"),
        ("\\dots", "…"),
        ("\\ldots", "…"),
        ("\\cdots", "⋯"),
        ("\\prod", "∏"),
        ("\\oint", "∮"),
        ("\\beta", "β"),
        ("\\zeta", "ζ"),
        ("\\iota", "ι"),
        ("\\sum", "∑"),
        ("\\int", "∫"),
        ("\\neq", "≠"),
        ("\\leq", "≤"),
        ("\\geq", "≥"),
        ("\\cup", "∪"),
        ("\\cap", "∩"),
        ("\\eta", "η"),
        ("\\rho", "ρ"),
        ("\\tau", "τ"),
        ("\\phi", "φ"),
        ("\\Phi", "Φ"),
        ("\\chi", "χ"),
        ("\\psi", "ψ"),
        ("\\Psi", "Ψ"),
        ("\\pm", "±"),
        ("\\mp", "∓"),
        ("\\le", "≤"),
        ("\\ge", "≥"),
        ("\\ne", "≠"),
        ("\\in", "∈"),
        ("\\to", "→"),
        ("\\mu", "μ"),
        ("\\nu", "ν"),
        ("\\xi", "ξ"),
        ("\\Xi", "Ξ"),
        ("\\pi", "π"),
        ("\\Pi", "Π"),
        ("\\mid", "|"),
        ("\\ll", "≪"),
        ("\\gg", "≫"),
        ("\\sim", "∼"),
        ("\\circ", "∘"),
        ("\\odot", "⊙"),
        ("\\oplus", "⊕"),
        ("\\otimes", "⊗"),
        ("\\epsilon", "ε"),
        ("\\ell", "ℓ"),
        ("\\top", "ᵀ"),
        ("\\perp", "⊥"),
        ("\\emptyset", "∅"),
        ("\\cong", "≅"),
        ("\\simeq", "≃"),
        ("\\langle", "⟨"),
        ("\\rangle", "⟩"),
        ("\\lceil", "⌈"),
        ("\\rceil", "⌉"),
        ("\\lfloor", "⌊"),
        ("\\rfloor", "⌋"),
        ("\\implies", "⟹"),
        ("\\iff", "⟺"),
        ("\\vdots", "⋮"),
        ("\\ddots", "⋱"),
        ("\\prime", "′"),
        ("\\star", "⋆"),
        ("\\ast", "∗"),
    ];
    for (cmd, uni) in symbols {
        s = replace_latex_token(&s, cmd, uni);
    }

    // Apply superscripts (`^{...}` / `^c`) and subscripts (`_{...}` / `_c`).
    s = apply_scripts(&s);

    // `\log`, `\max`, `\softmax`, ...: the name is the symbol.
    s = RE_COMMAND.replace_all(&s, "$1").into_owned();
    s = RE_ESCAPED.replace_all(&s, "$1").into_owned();

    // Strip any leftover raw braces around single tokens.
    s = s.replace(['{', '}'], "").replace(LBRACE, "{").replace(RBRACE, "}");
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn replace_latex_token(input: &str, cmd: &str, replacement: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(idx) = rest.find(cmd) {
        out.push_str(&rest[..idx]);
        let after = &rest[idx + cmd.len()..];
        let next_is_alpha = after.chars().next().is_some_and(|c| c.is_ascii_alphabetic());
        if next_is_alpha {
            out.push_str(cmd);
        } else {
            out.push_str(replacement);
        }
        rest = after;
    }
    out.push_str(rest);
    out
}

fn read_braced_arg(s: &str, mut idx: usize) -> Option<(String, usize)> {
    let bytes = s.as_bytes();
    while idx < bytes.len() && bytes[idx].is_ascii_whitespace() {
        idx += 1;
    }
    if idx >= bytes.len() {
        return None;
    }
    if bytes[idx] != b'{' {
        let ch = s[idx..].chars().next()?;
        return Some((ch.to_string(), idx + ch.len_utf8()));
    }
    let mut depth = 0usize;
    let start = idx + 1;
    let mut i = idx;
    while i < bytes.len() {
        match bytes[i] {
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return Some((s[start..i].to_string(), i + 1));
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

fn needs_parens(s: &str) -> bool {
    s.contains(' ') || s.contains('+') || s.contains('-')
}

fn to_superscript_char(c: char) -> Option<char> {
    Some(match c {
        '0' => '⁰',
        '1' => '¹',
        '2' => '²',
        '3' => '³',
        '4' => '⁴',
        '5' => '⁵',
        '6' => '⁶',
        '7' => '⁷',
        '8' => '⁸',
        '9' => '⁹',
        '+' => '⁺',
        '-' => '⁻',
        '=' => '⁼',
        '(' => '⁽',
        ')' => '⁾',
        'n' => 'ⁿ',
        'i' => 'ⁱ',
        'T' => 'ᵀ',
        't' => 'ᵗ',
        'x' => 'ˣ',
        'y' => 'ʸ',
        'k' => 'ᵏ',
        // Already raised, or nothing to raise.
        'ᵀ' | '′' | '∗' | '*' | '⋆' | '∘' | ' ' => c,
        _ => return None,
    })
}

fn to_subscript_char(c: char) -> Option<char> {
    Some(match c {
        '0' => '₀',
        '1' => '₁',
        '2' => '₂',
        '3' => '₃',
        '4' => '₄',
        '5' => '₅',
        '6' => '₆',
        '7' => '₇',
        '8' => '₈',
        '9' => '₉',
        '+' => '₊',
        '-' => '₋',
        '=' => '₌',
        '(' => '₍',
        ')' => '₎',
        'a' => 'ₐ',
        'e' => 'ₑ',
        'h' => 'ₕ',
        'i' => 'ᵢ',
        'j' => 'ⱼ',
        'k' => 'ₖ',
        'l' => 'ₗ',
        'm' => 'ₘ',
        'n' => 'ₙ',
        'o' => 'ₒ',
        'p' => 'ₚ',
        'r' => 'ᵣ',
        's' => 'ₛ',
        't' => 'ₜ',
        'u' => 'ᵤ',
        'v' => 'ᵥ',
        'x' => 'ₓ',
        ' ' => ' ',
        _ => return None,
    })
}

fn apply_scripts(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let chars: Vec<(usize, char)> = s.char_indices().collect();
    let mut idx = 0usize;
    while idx < chars.len() {
        let (byte_pos, ch) = chars[idx];
        if (ch == '^' || ch == '_') && idx + 1 < chars.len() {
            let next_byte = chars[idx + 1].0;
            if let Some((arg, after_byte)) = read_braced_arg(s, next_byte) {
                let mapper = if ch == '^' {
                    to_superscript_char
                } else {
                    to_subscript_char
                };
                let converted: Option<String> = arg.chars().map(mapper).collect();
                if let Some(mapped) = converted {
                    out.push_str(&mapped);
                } else {
                    // Converting only some of it would change what the formula says.
                    out.push(ch);
                    if needs_parens(&arg) || (ch == '^' && arg.chars().nth(1).is_some()) {
                        out.push('(');
                        out.push_str(&arg);
                        out.push(')');
                    } else {
                        out.push_str(&arg);
                    }
                }
                while idx < chars.len() && chars[idx].0 < after_byte {
                    idx += 1;
                }
                continue;
            }
        }
        let _ = byte_pos;
        out.push(ch);
        idx += 1;
    }
    out
}

/// Lays out LaTeX as KaTeX would and returns it as SVG outlines, `None` if it doesn't
/// parse (a formula still streaming in, or a mistake in it).
fn math_svg(latex: &str, font_px: f32, color: Hsla) -> Option<String> {
    let rgb = color.to_rgb();
    let options = LayoutOptions::default()
        .with_style(MathStyle::Display)
        .with_color(MathColor::rgb(rgb.r, rgb.g, rgb.b));
    let ast = ratex_parser::parse(latex).ok()?;
    let laid_out = ratex_layout::layout(&ast, &options);
    ratex_layout::validate_layout(&laid_out).ok()?;
    Some(ratex_svg::render_to_svg_with_color_syntax(
        &ratex_layout::to_display_list(&laid_out),
        &SvgOptions {
            // The SVG is sized in points (4/3 px), and is rasterized at twice its size.
            font_size: f64::from(font_px) * 0.75 / 2.0,
            padding: 2.0,
            stroke_width: 1.0,
            embed_glyphs: true,
            font_dir: String::new(),
        },
        SvgColorSyntax::Rgb,
    ))
}

/// Renders a `$$...$$` block as a typeset formula, or as its source while it doesn't parse.
pub fn render_display_math_card(
    raw_latex: &str,
    th: KarasTheme,
    lang: Lang,
    font_size: f32,
    renderer: &SvgRenderer,
    id_key: String,
    on_copy: Arc<dyn Fn(String) + 'static>,
) -> AnyElement {
    let math_size = (font_size + 3.5).clamp(15.0, 24.0);
    let latex = raw_latex.trim();
    let copy_payload = latex.to_string();

    let typeset = rasterize_cached(&format!("math:{math_size}:{latex}"), th, renderer, || {
        math_svg(latex, math_size, th.fg)
    });
    let formula = match typeset {
        Some(cached) => img(ImageSource::Render(cached.render))
            .w(px(cached.width as f32))
            .h(px(cached.height as f32))
            .flex_shrink_0()
            .mx_auto()
            .into_any_element(),
        None => div()
            .font_family(MONO_FONT)
            .text_size(px(font_size - 1.0))
            .text_color(th.muted_fg)
            .child(copy_payload.clone())
            .into_any_element(),
    };

    div()
        .w_full()
        .rounded(px(10.0))
        .bg(th.code_bg)
        .border_1()
        .border_color(th.code_border)
        .overflow_hidden()
        .flex()
        .flex_col()
        .child(
            div()
                .px(px(11.0))
                .py(px(5.0))
                .bg(with_alpha(th.muted, if th.dark { 0.55 } else { 0.72 }))
                .border_b_1()
                .border_color(th.code_border)
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(10.5))
                        .font_weight(FontWeight::MEDIUM)
                        .font_family(MONO_FONT)
                        .text_color(th.muted_fg)
                        .child("LaTeX"),
                )
                .child(
                    div()
                        .key(SharedString::from(format!("math-copy-{id_key}")))
                        .px(px(7.0))
                        .py(px(2.0))
                        .rounded(px(5.0))
                        .cursor(CursorStyle::PointingHand)
                        .flex()
                        .items_center()
                        .gap(px(4.0))
                        .text_size(px(11.0))
                        .text_color(th.muted_fg)
                        .hover(move |s| s.bg(th.hover).text_color(th.fg))
                        .on_click(move |_, _, _| on_copy(copy_payload.clone()))
                        .child(svg_icon("icons/copy.svg", 11.0, th.muted_fg))
                        .child(tr(lang, "Copy", "复制")),
                ),
        )
        .child(
            div()
                .id(SharedString::from(format!("math-body-{id_key}")))
                .w_full()
                .px(px(18.0))
                .py(px(14.0))
                .overflow_x_scroll()
                .restrict_scroll_to_axis()
                .flex()
                .child(formula),
        )
        .into_any_element()
}

// =========================================================================
// 2. Theme-Aware SVG Resolution & Retina Rasterization via GPUI SvgRenderer
// =========================================================================

pub fn resolve_svg_theme_vars(raw_svg: &str, th: KarasTheme) -> String {
    let fg = hsla_to_hex(th.fg);
    let muted = hsla_to_hex(th.muted_fg);
    let border = hsla_to_hex(th.border);
    let surface = hsla_to_hex(th.card);
    let accent = hsla_to_hex(th.primary);
    let success = hsla_to_hex(th.success);
    let warning = hsla_to_hex(th.warning);
    let error = hsla_to_hex(th.danger);

    raw_svg
        .replace("currentColor", &fg)
        .replace("var(--fg)", &fg)
        .replace("var(--muted)", &muted)
        .replace("var(--border)", &border)
        .replace("var(--surface)", &surface)
        .replace("var(--accent)", &accent)
        .replace("var(--success)", &success)
        .replace("var(--warning)", &warning)
        .replace("var(--error)", &error)
        .replace("var(--c1)", &accent)
        .replace("var(--c2)", &success)
        .replace("var(--c3)", &warning)
        .replace("var(--c4)", &error)
        .replace("var(--c5)", "#c792ea")
        .replace("var(--c6)", "#73daca")
}

pub fn rasterize_svg_cached(
    raw_svg: &str,
    th: KarasTheme,
    renderer: &SvgRenderer,
) -> Option<CachedImage> {
    rasterize_cached(raw_svg, th, renderer, || {
        Some(resolve_svg_theme_vars(raw_svg, th))
    })
}

/// Rasterizes what `svg` returns, once per `source` and theme.
fn rasterize_cached(
    source: &str,
    th: KarasTheme,
    renderer: &SvgRenderer,
    svg: impl FnOnce() -> Option<String>,
) -> Option<CachedImage> {
    let key = (fast_hash(source), th.id, th.dark);
    if let Some(hit) = SVG_CACHE.lock().get(&key).cloned() {
        return hit;
    }
    let decoded = svg()
        .and_then(|svg| renderer.render_single_frame(svg.as_bytes(), 2.0).ok())
        .and_then(|render| {
            let sz = render.size(0);
            let w = (sz.width.0.max(1) as u32) / 2;
            let h = (sz.height.0.max(1) as u32) / 2;
            if w == 0 || h == 0 {
                return None;
            }
            Some(CachedImage {
                render,
                width: w.max(1),
                height: h.max(1),
            })
        });

    let mut guard = SVG_CACHE.lock();
    if guard.len() >= MAX_SVG_CACHE {
        guard.clear();
    }
    guard.insert(key, decoded.clone());
    decoded
}

// =========================================================================
// 3. Diagram Cards
// =========================================================================

/// Renders a Mermaid or inline SVG diagram card with Retina Metal preview, click-to-lightbox, and Copy.
pub fn render_vector_diagram_card(
    kind_label: &str,
    drawing: Drawing,
    svg_source: &str,
    th: KarasTheme,
    lang: Lang,
    svg_renderer: &SvgRenderer,
    id_key: String,
    on_copy: Arc<dyn Fn(String) + 'static>,
    on_open_lightbox: Arc<dyn Fn(LightboxItem) + 'static>,
) -> Option<AnyElement> {
    let cached = rasterize_svg_cached(svg_source, th, svg_renderer)?;
    let max_w = 720.0f32;
    let max_h = 380.0f32;
    // It comes at twice its size. The letters of a diagram are as large as the text around it.
    let largest = if matches!(drawing, Drawing::Mermaid(_)) { 0.5 } else { 1.0 };
    let scale = (max_w / cached.width as f32)
        .min(max_h / cached.height as f32)
        .min(largest);
    let dw = (cached.width as f32 * scale).max(160.0);
    let dh = (cached.height as f32 * scale).max(64.0);

    let lb_item = LightboxItem {
        title: format!("{kind_label} {}", tr(lang, "diagram", "图")),
        render: cached.render.clone(),
        width: cached.width,
        height: cached.height,
        source_path: None,
        drawing: Some(drawing.clone()),
    };

    Some(
        div()
            .w_full()
            .rounded(px(10.0))
            .bg(th.code_bg)
            .border_1()
            .border_color(th.code_border)
            .overflow_hidden()
            .flex()
            .flex_col()
            .child(
                div()
                    .px(px(11.0))
                    .py(px(5.5))
                    .bg(with_alpha(th.muted, if th.dark { 0.55 } else { 0.72 }))
                    .border_b_1()
                    .border_color(th.code_border)
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(svg_icon("icons/sparkles.svg", 11.5, th.primary))
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .font_weight(FontWeight::MEDIUM)
                                    .font_family(MONO_FONT)
                                    .text_color(th.muted_fg)
                                    .child(kind_label.to_string()),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .key(SharedString::from(format!("diag-zoom-{id_key}")))
                                    .px(px(7.0))
                                    .py(px(2.0))
                                    .rounded(px(5.0))
                                    .cursor(CursorStyle::PointingHand)
                                    .text_size(px(11.0))
                                    .text_color(th.muted_fg)
                                    .hover(move |s| s.bg(th.hover).text_color(th.fg))
                                    .on_click({
                                        let cb = on_open_lightbox.clone();
                                        let item = lb_item.clone();
                                        move |_, _, _| cb(item.clone())
                                    })
                                    .child(tr(lang, "Expand", "放大")),
                            )
                            .child(
                                div()
                                    .key(SharedString::from(format!("diag-copy-{id_key}")))
                                    .px(px(7.0))
                                    .py(px(2.0))
                                    .rounded(px(5.0))
                                    .cursor(CursorStyle::PointingHand)
                                    .flex()
                                    .items_center()
                                    .gap(px(4.0))
                                    .text_size(px(11.0))
                                    .text_color(th.muted_fg)
                                    .hover(move |s| s.bg(th.hover).text_color(th.fg))
                                    .on_click(move |_, _, _| on_copy(drawing.source().to_string()))
                                    .child(svg_icon("icons/copy.svg", 11.0, th.muted_fg))
                                    .child(tr(lang, "Copy", "复制")),
                            ),
                    ),
            )
            .child(
                div()
                    .key(SharedString::from(format!("diag-body-{id_key}")))
                    .w_full()
                    .p(px(14.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor(CursorStyle::PointingHand)
                    .on_click(move |_, _, _| on_open_lightbox(lb_item.clone()))
                    .child(
                        img(ImageSource::Render(cached.render))
                            .w(px(dw))
                            .h(px(dh))
                            .object_fit(ObjectFit::Contain),
                    ),
            )
            .into_any_element(),
    )
}

// =========================================================================
// 4. Unified Diff Code Block Renderer (+added / -removed / @@ hunk)
// =========================================================================

pub fn render_unified_diff_block(
    raw_code: &str,
    th: KarasTheme,
    lang: Lang,
    font_size: f32,
    id_key: String,
    on_copy: Arc<dyn Fn(String) + 'static>,
) -> AnyElement {
    let normalized = raw_code.replace("\r\n", "\n");
    let trimmed = normalized.strip_suffix('\n').unwrap_or(&normalized);
    let mut added = 0usize;
    let mut removed = 0usize;
    let mut rows: Vec<AnyElement> = Vec::new();
    let mono_sz = (font_size - 1.5).max(11.5);

    for line in trimmed.lines() {
        let (bg, fg, bar) = if line.starts_with("+++") || line.starts_with("---") {
            (None, th.muted_fg, hsla(0.0, 0.0, 0.0, 0.0))
        } else if line.starts_with('+') {
            added += 1;
            (
                Some(with_alpha(th.success, if th.dark { 0.14 } else { 0.16 })),
                th.success,
                th.success,
            )
        } else if line.starts_with('-') {
            removed += 1;
            (
                Some(with_alpha(th.danger, if th.dark { 0.14 } else { 0.16 })),
                th.danger,
                th.danger,
            )
        } else if line.starts_with("@@") {
            (
                Some(with_alpha(th.primary, if th.dark { 0.12 } else { 0.10 })),
                th.primary,
                th.primary,
            )
        } else {
            (None, th.fg_secondary, hsla(0.0, 0.0, 0.0, 0.0))
        };

        let mut row = div()
            .w_full()
            .px(px(10.0))
            .py(px(1.5))
            .border_l_2()
            .border_color(bar)
            .font_family(MONO_FONT)
            .text_size(px(mono_sz))
            .line_height(relative(1.45))
            .text_color(fg)
            .child(if line.is_empty() {
                " ".to_string()
            } else {
                line.to_string()
            });
        if let Some(b) = bg {
            row = row.bg(b);
        }
        rows.push(row.into_any_element());
    }

    let copy_payload = trimmed.to_string();
    div()
        .w_full()
        .rounded(px(9.0))
        .bg(th.code_bg)
        .border_1()
        .border_color(th.code_border)
        .overflow_hidden()
        .flex()
        .flex_col()
        .child(
            div()
                .px(px(11.0))
                .py(px(5.5))
                .bg(with_alpha(th.muted, if th.dark { 0.55 } else { 0.72 }))
                .border_b_1()
                .border_color(th.code_border)
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            div()
                                .text_size(px(11.0))
                                .font_weight(FontWeight::MEDIUM)
                                .font_family(MONO_FONT)
                                .text_color(th.muted_fg)
                                .child("diff"),
                        )
                        .when(added > 0, |d| {
                            d.child(
                                div()
                                    .text_size(px(11.0))
                                    .font_family(MONO_FONT)
                                    .text_color(th.success)
                                    .child(format!("+{added}")),
                            )
                        })
                        .when(removed > 0, |d| {
                            d.child(
                                div()
                                    .text_size(px(11.0))
                                    .font_family(MONO_FONT)
                                    .text_color(th.danger)
                                    .child(format!("-{removed}")),
                            )
                        }),
                )
                .child(
                    div()
                        .key(SharedString::from(format!("diff-copy-{id_key}")))
                        .px(px(7.0))
                        .py(px(2.0))
                        .rounded(px(5.0))
                        .cursor(CursorStyle::PointingHand)
                        .flex()
                        .items_center()
                        .gap(px(4.0))
                        .text_size(px(11.0))
                        .text_color(th.muted_fg)
                        .hover(move |s| s.bg(th.hover).text_color(th.fg))
                        .on_click(move |_, _, _| on_copy(copy_payload.clone()))
                        .child(svg_icon("icons/copy.svg", 11.0, th.muted_fg))
                        .child(tr(lang, "Copy", "复制")),
                ),
        )
        .child(
            div()
                .w_full()
                .py(px(6.0))
                .flex()
                .flex_col()
                .on_children_prepainted(|rows, _, _| tell_lines(&rows))
                .children(rows),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::WindowAppearance;
    use karas_core::config::KarasConfig;

    #[test]
    fn display_math_lays_out_matrices_and_rejects_broken_source() {
        let matrix = r"U_k = \begin{bmatrix} 0.63 & 0.02 \\ 0.01 & 0.99 \end{bmatrix} \begin{array}{l} \leftarrow \text{电脑} \\ \leftarrow \text{苹果} \end{array}";
        let svg = math_svg(matrix, 16.0, gpui::white()).expect("matrix svg");
        assert!(svg.starts_with("<svg ") && svg.contains("<path"));
        assert!(math_svg(r"\begin{bmatrix} 1 & 2", 16.0, gpui::white()).is_none());
    }

    #[test]
    fn inline_math_leaves_no_latex_syntax() {
        assert_eq!(latex_to_unicode(r"\sigma_{k+1}, \dots"), "σₖ₊₁, …");
        assert_eq!(latex_to_unicode(r"A \leftarrow \left( B \right)"), "A ← ( B )");
        assert_eq!(latex_to_unicode(r"\hat{y} = \log(\bm{x})"), "y\u{302} = log(x)");
        assert_eq!(latex_to_unicode(r"e^{i\pi} + 1 = 0"), "e^(iπ) + 1 = 0");
        assert_eq!(latex_to_unicode(r"V_k^\top x^{n - 1}"), "Vₖᵀ xⁿ ⁻ ¹");
        assert_eq!(latex_to_unicode(r"d_{model}"), "d_model");
        assert_eq!(
            latex_to_unicode(r"\begin{bmatrix} 1 & 0 \\ 0 & 1 \end{bmatrix}"),
            "[ 1 0 ; 0 1 ]"
        );
        assert!(looks_like_currency("99 与 "));
        assert!(!looks_like_currency("4 \\times 2"));
    }

    #[test]
    fn resolve_svg_theme_vars_adapts_dark_and_paper_light() {
        let mut cfg = KarasConfig::default();
        let dark = KarasTheme::resolve(&cfg, WindowAppearance::Dark);
        cfg.appearance = "light".to_string();
        cfg.theme = "paper".to_string();
        let light = KarasTheme::resolve(&cfg, WindowAppearance::Light);

        let raw = r#"<svg><rect fill="var(--surface)" stroke="var(--accent)"/><text fill="currentColor">Hi</text></svg>"#;
        let d = resolve_svg_theme_vars(raw, dark);
        let l = resolve_svg_theme_vars(raw, light);
        assert!(!d.contains("var(--") && !d.contains("currentColor"));
        assert!(!l.contains("var(--") && !l.contains("currentColor"));
        assert_ne!(d, l);
    }
}

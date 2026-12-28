//! Native GPUI Rich Media & Typography Suite:
//! - LaTeX Math engine (inline `$...$` with currency guard + display `$$...$$` with stacked fractions)
//! - Native Mermaid diagram engine (`flowchart`/`graph` LR/TD, `sequenceDiagram`, `stateDiagram`) -> theme-aware SVG
//! - Theme-aware SVG CSS-variable resolver (`var(--fg)`, `var(--accent)`, `currentColor`, ...) -> GPUI `SvgRenderer` Retina BGRA cache
//! - Unified `diff` colored gutter block renderer (`+added` / `-removed` / `@@ hunk`)
//! - Fullscreen Image & Diagram Lightbox viewer with zoom (`50%`–`300%`) and external open

use std::collections::{HashMap, HashSet, VecDeque};
use std::hash::{Hash, Hasher};
use std::sync::{Arc, LazyLock};

use gpui::{
    AnyElement, CursorStyle, FontWeight, Hsla, ImageSource, ObjectFit, RenderImage,
    SharedString, SvgRenderer, div, hsla, img, prelude::*, px, relative,
};
use karas_core::i18n::{Lang, tr};
use parking_lot::Mutex;

use crate::components::svg_icon;
use crate::image_cache::CachedImage;
use crate::macos_chrome::open_external_path;
use crate::motion::{modal_backdrop_fade, modal_card_glide};
use crate::theme::{KarasTheme, with_alpha};
const MONO_FONT: &str = "JetBrainsMono Nerd Font Mono";
const MAX_SVG_CACHE: usize = 256;

static SVG_CACHE: LazyLock<Mutex<HashMap<(u64, &'static str, bool), Option<CachedImage>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

#[derive(Clone)]
pub struct LightboxItem {
    pub title: String,
    pub render: Arc<RenderImage>,
    pub width: u32,
    pub height: u32,
    pub source_path: Option<String>,
}

fn fast_hash(s: &str) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    s.hash(&mut h);
    h.finish()
}

fn hsla_to_hex(c: Hsla) -> String {
    let rgb = c.to_rgb();
    let r = (rgb.r.clamp(0.0, 1.0) * 255.0).round() as u8;
    let g = (rgb.g.clamp(0.0, 1.0) * 255.0).round() as u8;
    let b = (rgb.b.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("#{r:02x}{g:02x}{b:02x}")
}

fn xml_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}

// =========================================================================
// 1. LaTeX Math Engine (Inline $...$ + Display $$...$$)
// =========================================================================

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MathInlinePart {
    Text(String),
    Math(String),
}

/// Splits inline `$...$` math spans while rejecting currency expressions like `$99` or `$199`.
pub fn split_inline_math(input: &str) -> Vec<MathInlinePart> {
    let bytes = input.as_bytes();
    let mut out = Vec::new();
    let mut text_start = 0usize;
    let mut i = 0usize;

    while i < bytes.len() {
        if bytes[i] == b'\\' && i + 1 < bytes.len() && bytes[i + 1] == b'$' {
            i += 2;
            continue;
        }
        if bytes[i] == b'$' {
            // Skip `$$` (display delimiter) and trailing space right after opening `$`.
            if i + 1 < bytes.len() && bytes[i + 1] == b'$' {
                i += 2;
                continue;
            }
            if i + 1 >= bytes.len() || bytes[i + 1].is_ascii_whitespace() {
                i += 1;
                continue;
            }
            // Look ahead for a matching closing `$` on the same line.
            let mut j = i + 1;
            let mut found = None;
            while j < bytes.len() {
                if bytes[j] == b'\n' {
                    break;
                }
                if bytes[j] == b'\\' && j + 1 < bytes.len() {
                    j += 2;
                    continue;
                }
                if bytes[j] == b'$' {
                    if j > i + 1 && !bytes[j - 1].is_ascii_whitespace() {
                        found = Some(j);
                    }
                    break;
                }
                j += 1;
            }

            if let Some(close) = found {
                let inner = &input[i + 1..close];
                // Currency guard: `$99 ... $199` has digits right after `$` and no LaTeX operators,
                // or plain prose words between two prices.
                let looks_like_currency = inner
                    .chars()
                    .next()
                    .is_some_and(|c| c.is_ascii_digit())
                    && !inner.contains('\\')
                    && !inner.contains('^')
                    && !inner.contains('_')
                    && !inner.contains('=')
                    && inner.chars().any(|c| c.is_whitespace() || c > '\x7f');
                if !looks_like_currency && !inner.is_empty() {
                    if i > text_start {
                        out.push(MathInlinePart::Text(input[text_start..i].to_string()));
                    }
                    out.push(MathInlinePart::Math(latex_to_unicode(inner)));
                    i = close + 1;
                    text_start = i;
                    continue;
                }
            }
        }
        i += 1;
    }

    if text_start < input.len() {
        out.push(MathInlinePart::Text(input[text_start..].to_string()));
    }
    if out.is_empty() {
        out.push(MathInlinePart::Text(input.to_string()));
    }
    out
}

/// Converts LaTeX math commands, scripts, and fractions into clean Unicode mathematical typography.
pub fn latex_to_unicode(src: &str) -> String {
    let mut s = src.trim().to_string();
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
        "\\,",
        "\\;",
        "\\!",
        "\\quad",
        "\\qquad",
    ] {
        s = s.replace(cmd, if cmd.contains("quad") { "  " } else { "" });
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

    // Unwrap formatting wrappers: \text{...}, \mathrm{...}, \mathbf{...}, \mathcal{...}, \operatorname{...}.
    for wrap in [
        "\\operatorname",
        "\\mathcal",
        "\\mathbb",
        "\\mathbf",
        "\\mathrm",
        "\\mathit",
        "\\textbf",
        "\\text",
    ] {
        while let Some(pos) = s.find(wrap) {
            let after = pos + wrap.len();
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
    ];
    for (cmd, uni) in symbols {
        s = replace_latex_token(&s, cmd, uni);
    }

    // Apply superscripts (`^{...}` / `^c`) and subscripts (`_{...}` / `_c`).
    s = apply_scripts(&s);

    // Strip any leftover raw braces around single tokens.
    s = s.replace(['{', '}'], "");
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
                    // Preserve legibility for complex exponents like `iπ`: superscript what maps, keep rest clean.
                    for ac in arg.chars() {
                        if let Some(m) = mapper(ac) {
                            out.push(m);
                        } else {
                            out.push(ac);
                        }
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

/// Tokenizes a display `$$...$$` LaTeX formula into runs + real stacked vertical fractions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DisplayMathAtom {
    Text(String),
    Fraction { num: String, den: String },
}

pub fn parse_display_math_atoms(src: &str) -> Vec<DisplayMathAtom> {
    let mut atoms = Vec::new();
    let mut cursor = 0usize;
    while let Some(rel) = src[cursor..].find("\\frac") {
        let pos = cursor + rel;
        if pos > cursor {
            let prefix = latex_to_unicode(&src[cursor..pos]);
            if !prefix.is_empty() {
                atoms.push(DisplayMathAtom::Text(prefix));
            }
        }
        if let Some((num, next1)) = read_braced_arg(src, pos + 5)
            && let Some((den, next2)) = read_braced_arg(src, next1)
        {
            atoms.push(DisplayMathAtom::Fraction {
                num: latex_to_unicode(&num),
                den: latex_to_unicode(&den),
            });
            cursor = next2;
        } else {
            break;
        }
    }
    if cursor < src.len() {
        let tail = latex_to_unicode(&src[cursor..]);
        if !tail.is_empty() {
            atoms.push(DisplayMathAtom::Text(tail));
        }
    }
    if atoms.is_empty() {
        atoms.push(DisplayMathAtom::Text(latex_to_unicode(src)));
    }
    atoms
}

/// Renders a `$$...$$` display math block as a sleek native GPUI card with stacked fraction bars.
pub fn render_display_math_card(
    raw_latex: &str,
    th: KarasTheme,
    font_size: f32,
    id_key: String,
    on_copy: Arc<dyn Fn(String) + 'static>,
) -> AnyElement {
    let atoms = parse_display_math_atoms(raw_latex);
    let math_size = (font_size + 2.5).clamp(15.0, 22.0);
    let frac_size = (font_size + 0.5).clamp(13.0, 18.0);
    let copy_payload = raw_latex.trim().to_string();

    let mut formula_els: Vec<AnyElement> = Vec::with_capacity(atoms.len() + 2);
    for (idx, atom) in atoms.iter().enumerate() {
        let prev_is_frac = idx > 0 && matches!(atoms[idx - 1], DisplayMathAtom::Fraction { .. });
        let next_is_frac =
            idx + 1 < atoms.len() && matches!(atoms[idx + 1], DisplayMathAtom::Fraction { .. });
        match atom {
            DisplayMathAtom::Text(t) => {
                let mut slice = t.as_str();
                let leading_close = if prev_is_frac && slice.starts_with(')') {
                    slice = &slice[1..];
                    true
                } else {
                    false
                };
                let trailing_open = if next_is_frac && slice.ends_with('(') {
                    slice = &slice[..slice.len() - 1];
                    true
                } else {
                    false
                };
                if leading_close {
                    formula_els.push(
                        div()
                            .text_size(px(math_size * 1.75))
                            .font_weight(FontWeight::LIGHT)
                            .line_height(relative(1.0))
                            .text_color(with_alpha(th.fg, 0.85))
                            .child(")")
                            .into_any_element(),
                    );
                }
                if !slice.is_empty() {
                    formula_els.push(
                        div()
                            .text_size(px(math_size))
                            .italic()
                            .text_color(th.fg)
                            .child(slice.to_string())
                            .into_any_element(),
                    );
                }
                if trailing_open {
                    formula_els.push(
                        div()
                            .text_size(px(math_size * 1.75))
                            .font_weight(FontWeight::LIGHT)
                            .line_height(relative(1.0))
                            .text_color(with_alpha(th.fg, 0.85))
                            .child("(")
                            .into_any_element(),
                    );
                }
            }
            DisplayMathAtom::Fraction { num, den } => {
                formula_els.push(
                    div()
                        .mx(px(3.0))
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .child(
                            div()
                                .px(px(6.0))
                                .pb(px(2.0))
                                .text_size(px(frac_size))
                                .italic()
                                .text_color(th.fg)
                                .child(num.clone()),
                        )
                        .child(div().w_full().h(px(1.2)).bg(with_alpha(th.fg, 0.72)))
                        .child(
                            div()
                                .px(px(6.0))
                                .pt(px(2.0))
                                .text_size(px(frac_size))
                                .italic()
                                .text_color(th.fg)
                                .child(den.clone()),
                        )
                        .into_any_element(),
                );
            }
        }
    }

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
                        .id(SharedString::from(format!("math-copy-{id_key}")))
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
                        .child("Copy"),
                ),
        )
        .child(
            div()
                .w_full()
                .px(px(18.0))
                .py(px(16.0))
                .flex()
                .flex_wrap()
                .items_center()
                .justify_center()
                .gap(px(4.0))
                .children(formula_els),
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
    let key = (fast_hash(raw_svg), th.id, th.dark);
    if let Some(hit) = SVG_CACHE.lock().get(&key).cloned() {
        return hit;
    }
    let themed = resolve_svg_theme_vars(raw_svg, th);
    let decoded = renderer
        .render_single_frame(themed.as_bytes(), 2.0)
        .ok()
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
// 3. Native Mermaid -> Theme-Aware SVG Diagram Compiler
// =========================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NodeShape {
    Rect,
    Rounded,
    Diamond,
    Circle,
}

#[derive(Debug, Clone)]
struct FlowNode {
    id: String,
    label: String,
    shape: NodeShape,
}

#[derive(Debug, Clone)]
struct FlowEdge {
    from: String,
    to: String,
    label: String,
    dashed: bool,
}

/// Compiles Mermaid `flowchart`/`graph`, `sequenceDiagram`, or `stateDiagram` into a crisp SVG.
pub fn mermaid_to_svg(src: &str, th: KarasTheme) -> Option<String> {
    let trimmed = src.trim();
    let first_line = trimmed
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty() && !l.starts_with("%%"))?;
    let lower = first_line.to_ascii_lowercase();
    if lower.starts_with("sequencediagram") {
        render_mermaid_sequence_svg(trimmed, th)
    } else if lower.starts_with("statediagram") {
        render_mermaid_flowchart_svg(trimmed, th, true)
    } else if lower.starts_with("flowchart") || lower.starts_with("graph") {
        render_mermaid_flowchart_svg(trimmed, th, false)
    } else {
        None
    }
}

fn parse_node_token(raw: &str) -> (String, Option<(String, NodeShape)>) {
    let t = raw.trim();
    if let Some(pos) = t.find("([")
        && let Some(end) = t.rfind("])")
        && end > pos + 2
    {
        return (
            t[..pos].trim().to_string(),
            Some((t[pos + 2..end].trim_matches('"').to_string(), NodeShape::Rounded)),
        );
    }
    if let Some(pos) = t.find("((")
        && let Some(end) = t.rfind("))")
        && end > pos + 2
    {
        return (
            t[..pos].trim().to_string(),
            Some((t[pos + 2..end].trim_matches('"').to_string(), NodeShape::Circle)),
        );
    }
    if let Some(pos) = t.find('[')
        && let Some(end) = t.rfind(']')
        && end > pos + 1
    {
        return (
            t[..pos].trim().to_string(),
            Some((t[pos + 1..end].trim_matches('"').to_string(), NodeShape::Rect)),
        );
    }
    if let Some(pos) = t.find('(')
        && let Some(end) = t.rfind(')')
        && end > pos + 1
    {
        return (
            t[..pos].trim().to_string(),
            Some((t[pos + 1..end].trim_matches('"').to_string(), NodeShape::Rounded)),
        );
    }
    if let Some(pos) = t.find('{')
        && let Some(end) = t.rfind('}')
        && end > pos + 1
    {
        return (
            t[..pos].trim().to_string(),
            Some((t[pos + 1..end].trim_matches('"').to_string(), NodeShape::Diamond)),
        );
    }
    let clean = t.trim_matches('"').to_string();
    (clean, None)
}

fn split_edge_line(line: &str) -> Option<(String, String, String, bool)> {
    // Support `-->`, `-.->`, `==>`, `---`, with optional `|label|` after arrow.
    for (arrow, dashed) in [
        ("-.->", true),
        ("==>", false),
        ("-->", false),
        ("->", false),
        ("---", false),
    ] {
        if let Some(pos) = line.find(arrow) {
            let lhs = line[..pos].trim().to_string();
            let mut rhs = line[pos + arrow.len()..].trim();
            let mut label = String::new();
            if let Some(rest) = rhs.strip_prefix('|')
                && let Some(end_pipe) = rest.find('|')
            {
                label = rest[..end_pipe].trim().to_string();
                rhs = rest[end_pipe + 1..].trim();
            }
            if !lhs.is_empty() && !rhs.is_empty() {
                return Some((lhs, rhs.to_string(), label, dashed));
            }
        }
    }
    None
}

fn render_mermaid_flowchart_svg(src: &str, th: KarasTheme, is_state: bool) -> Option<String> {
    let mut lines = src
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with("%%"));
    let header = lines.next()?.to_ascii_lowercase();
    let horizontal = header.contains(" lr") || header.contains(" rl");

    let mut nodes: Vec<FlowNode> = Vec::new();
    let mut node_idx: HashMap<String, usize> = HashMap::new();
    let mut edges: Vec<FlowEdge> = Vec::new();

    let mut upsert = |token: &str| -> String {
        let (mut id, spec) = parse_node_token(token);
        if is_state && id == "[*]" {
            id = "START_END".to_string();
        }
        if let Some(&ix) = node_idx.get(&id) {
            if let Some((lbl, shape)) = spec {
                nodes[ix].label = lbl;
                nodes[ix].shape = shape;
            }
            id
        } else {
            let (label, shape) = spec.unwrap_or_else(|| {
                let lbl = if id == "START_END" {
                    "●".to_string()
                } else {
                    id.clone()
                };
                let sh = if id == "START_END" {
                    NodeShape::Circle
                } else if is_state {
                    NodeShape::Rounded
                } else {
                    NodeShape::Rect
                };
                (lbl, sh)
            });
            let ix = nodes.len();
            nodes.push(FlowNode {
                id: id.clone(),
                label,
                shape,
            });
            node_idx.insert(id.clone(), ix);
            id
        }
    };

    for raw in lines {
        let line = raw.trim_end_matches(';').trim();
        let low = line.to_ascii_lowercase();
        if low.starts_with("subgraph")
            || low == "end"
            || low.starts_with("classdef")
            || low.starts_with("class ")
            || low.starts_with("style ")
            || low.starts_with("direction ")
        {
            continue;
        }
        if let Some((lhs, rhs, mut label, dashed)) = split_edge_line(line) {
            // stateDiagram `A --> B : transition`
            let rhs_clean = if is_state && label.is_empty() {
                if let Some((target, tr_lbl)) = rhs.split_once(':') {
                    label = tr_lbl.trim().to_string();
                    target.trim().to_string()
                } else {
                    rhs
                }
            } else {
                rhs
            };
            let from = upsert(&lhs);
            let to = upsert(&rhs_clean);
            edges.push(FlowEdge {
                from,
                to,
                label,
                dashed,
            });
        } else if line.contains('[') || line.contains('(') || line.contains('{') {
            let _ = upsert(line);
        }
    }

    if nodes.is_empty() {
        return None;
    }

    // Topological BFS layering.
    let mut indeg: HashMap<String, usize> = nodes.iter().map(|n| (n.id.clone(), 0)).collect();
    let mut adj: HashMap<String, Vec<String>> = HashMap::new();
    for e in &edges {
        *indeg.entry(e.to.clone()).or_default() += 1;
        adj.entry(e.from.clone()).or_default().push(e.to.clone());
    }
    let mut layer_of: HashMap<String, usize> = HashMap::new();
    let mut q: VecDeque<String> = nodes
        .iter()
        .filter(|n| indeg.get(&n.id).copied().unwrap_or(0) == 0)
        .map(|n| n.id.clone())
        .collect();
    if q.is_empty() {
        q.push_back(nodes[0].id.clone());
    }
    for id in &q {
        layer_of.insert(id.clone(), 0);
    }
    let mut visited_guard = 0usize;
    while let Some(u) = q.pop_front() {
        visited_guard += 1;
        if visited_guard > nodes.len() * 8 {
            break;
        }
        let lu = layer_of.get(&u).copied().unwrap_or(0);
        if let Some(nbrs) = adj.get(&u) {
            for v in nbrs {
                let next_l = lu + 1;
                if layer_of.get(v).copied().unwrap_or(0) < next_l && next_l < nodes.len() {
                    layer_of.insert(v.clone(), next_l);
                    q.push_back(v.clone());
                }
            }
        }
    }
    for n in &nodes {
        layer_of.entry(n.id.clone()).or_insert(0);
    }

    let max_layer = layer_of.values().copied().max().unwrap_or(0);
    let mut layers: Vec<Vec<usize>> = vec![Vec::new(); max_layer + 1];
    for (ix, n) in nodes.iter().enumerate() {
        let l = layer_of.get(&n.id).copied().unwrap_or(0);
        layers[l].push(ix);
    }

    // Compute node boxes (x, y, w, h).
    let mut rects: Vec<(f32, f32, f32, f32)> = vec![(0.0, 0.0, 0.0, 0.0); nodes.len()];
    let pad = 28.0f32;
    let node_h = 46.0f32;
    let max_edge_lbl_w = edges
        .iter()
        .map(|e| {
            if e.label.is_empty() {
                0.0f32
            } else {
                e.label.chars().count() as f32 * 6.8 + 20.0
            }
        })
        .fold(0.0f32, f32::max);
    let gap_x = if horizontal {
        (max_edge_lbl_w + 42.0).max(116.0)
    } else {
        40.0
    };
    let gap_y = if horizontal { 36.0 } else { 68.0 };

    let node_width = |n: &FlowNode| -> f32 {
        let chars: f32 = n
            .label
            .chars()
            .map(|c| if c as u32 > 0x7F { 13.5 } else { 8.0 })
            .sum();
        let base = (chars + 34.0).clamp(100.0, 236.0);
        if n.shape == NodeShape::Diamond {
            base + 34.0
        } else {
            base
        }
    };

    let (svg_w, svg_h) = if horizontal {
        let mut x = pad;
        let max_rows = layers.iter().map(Vec::len).max().unwrap_or(1);
        let total_h = pad * 2.0 + max_rows as f32 * node_h + (max_rows.saturating_sub(1)) as f32 * gap_y;
        for layer in &layers {
            let col_w = layer
                .iter()
                .map(|&ix| node_width(&nodes[ix]))
                .fold(100.0f32, f32::max);
            let col_h = layer.len() as f32 * node_h + layer.len().saturating_sub(1) as f32 * gap_y;
            let mut y = (total_h - col_h) * 0.5;
            for &ix in layer {
                let w = node_width(&nodes[ix]);
                rects[ix] = (x + (col_w - w) * 0.5, y, w, node_h);
                y += node_h + gap_y;
            }
            x += col_w + gap_x;
        }
        (x - gap_x + pad, total_h.max(120.0))
    } else {
        let mut y = pad;
        let max_row_w = layers
            .iter()
            .map(|layer| {
                let sum: f32 = layer.iter().map(|&ix| node_width(&nodes[ix])).sum();
                sum + layer.len().saturating_sub(1) as f32 * gap_x
            })
            .fold(260.0f32, f32::max);
        let total_w = max_row_w + pad * 2.0;
        for layer in &layers {
            let row_w: f32 = layer.iter().map(|&ix| node_width(&nodes[ix])).sum::<f32>()
                + layer.len().saturating_sub(1) as f32 * gap_x;
            let mut x = (total_w - row_w) * 0.5;
            for &ix in layer {
                let w = node_width(&nodes[ix]);
                rects[ix] = (x, y, w, node_h);
                x += w + gap_x;
            }
            y += node_h + gap_y;
        }
        (total_w, (y - gap_y + pad).max(120.0))
    };

    let fg = hsla_to_hex(th.fg);
    let muted = hsla_to_hex(th.muted_fg);
    let accent = hsla_to_hex(th.primary);
    let card = hsla_to_hex(th.card);
    let pill_bg = hsla_to_hex(th.muted);
    let border = hsla_to_hex(th.border);

    let mut svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w:.0} {h:.0}" width="{w:.0}" height="{h:.0}">
<defs>
  <marker id="arrow" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="7" markerHeight="7" orient="auto-start-reverse">
    <path d="M 0 1.5 L 10 5 L 0 8.5 z" fill="{accent}" />
  </marker>
</defs>
"##,
        w = svg_w,
        h = svg_h,
    );

    // Draw edges first so nodes sit cleanly on top.
    for edge in &edges {
        let (Some(&fi), Some(&ti)) = (node_idx.get(&edge.from), node_idx.get(&edge.to)) else {
            continue;
        };
        let (fx, fy, fw, fh) = rects[fi];
        let (tx, ty, tw, th_h) = rects[ti];
        let (x1, y1, x2, y2, cx1, cy1, cx2, cy2) = if horizontal {
            let x1 = fx + fw;
            let y1 = fy + fh * 0.5;
            let x2 = tx;
            let y2 = ty + th_h * 0.5;
            let mx = (x1 + x2) * 0.5;
            (x1, y1, x2, y2, mx, y1, mx, y2)
        } else {
            let x1 = fx + fw * 0.5;
            let y1 = fy + fh;
            let x2 = tx + tw * 0.5;
            let y2 = ty;
            let my = (y1 + y2) * 0.5;
            (x1, y1, x2, y2, x1, my, x2, my)
        };
        let dash = if edge.dashed {
            r#" stroke-dasharray="5,4""#
        } else {
            ""
        };
        svg.push_str(&format!(
            r#"<path d="M {x1:.1} {y1:.1} C {cx1:.1} {cy1:.1}, {cx2:.1} {cy2:.1}, {x2:.1} {y2:.1}" fill="none" stroke="{accent}" stroke-width="1.6"{dash} marker-end="url(#arrow)" />"#
        ));
        if !edge.label.is_empty() {
            let lx = (x1 + x2) * 0.5;
            let ly = (y1 + y2) * 0.5;
            let lw = (edge.label.chars().count() as f32 * 6.8 + 14.0).max(38.0);
            svg.push_str(&format!(
                r#"<rect x="{:.1}" y="{:.1}" width="{lw:.1}" height="19" rx="6" fill="{pill_bg}" stroke="{border}" stroke-width="1" />"#,
                lx - lw * 0.5,
                ly - 9.5
            ));
            svg.push_str(&format!(
                r#"<text x="{lx:.1}" y="{:.1}" text-anchor="middle" font-family="sans-serif" font-size="10.5" fill="{muted}">{}</text>"#,
                ly + 3.5,
                xml_escape(&edge.label)
            ));
        }
    }

    // Draw nodes.
    let mut seen_ids = HashSet::new();
    for (ix, node) in nodes.iter().enumerate() {
        if !seen_ids.insert(&node.id) {
            continue;
        }
        let (x, y, w, h) = rects[ix];
        let cx = x + w * 0.5;
        let cy = y + h * 0.5;
        let stroke_col = if ix == 0 { &accent } else { &border };
        match node.shape {
            NodeShape::Diamond => {
                svg.push_str(&format!(
                    r#"<polygon points="{cx:.1},{y:.1} {:.1},{cy:.1} {cx:.1},{:.1} {x:.1},{cy:.1}" fill="{card}" stroke="{accent}" stroke-width="1.5" />"#,
                    x + w,
                    y + h
                ));
            }
            NodeShape::Circle => {
                let r = (h * 0.5).min(24.0);
                svg.push_str(&format!(
                    r#"<circle cx="{cx:.1}" cy="{cy:.1}" r="{r:.1}" fill="{card}" stroke="{accent}" stroke-width="1.6" />"#
                ));
            }
            NodeShape::Rounded => {
                svg.push_str(&format!(
                    r#"<rect x="{x:.1}" y="{y:.1}" width="{w:.1}" height="{h:.1}" rx="18" fill="{card}" stroke="{stroke_col}" stroke-width="1.5" />"#
                ));
            }
            NodeShape::Rect => {
                svg.push_str(&format!(
                    r#"<rect x="{x:.1}" y="{y:.1}" width="{w:.1}" height="{h:.1}" rx="8" fill="{card}" stroke="{stroke_col}" stroke-width="1.5" />"#
                ));
            }
        }
        svg.push_str(&format!(
            r#"<text x="{cx:.1}" y="{:.1}" text-anchor="middle" font-family="sans-serif" font-size="12.5" font-weight="600" fill="{fg}">{}</text>"#,
            cy + 4.2,
            xml_escape(&node.label)
        ));
    }

    svg.push_str("</svg>");
    Some(svg)
}

fn render_mermaid_sequence_svg(src: &str, th: KarasTheme) -> Option<String> {
    let mut actors: Vec<String> = Vec::new();
    let mut actor_idx: HashMap<String, usize> = HashMap::new();
    let mut msgs: Vec<(usize, usize, String, bool)> = Vec::new();

    let mut get_actor = |name: &str| -> usize {
        let clean = name.trim().to_string();
        if let Some(&i) = actor_idx.get(&clean) {
            i
        } else {
            let i = actors.len();
            actors.push(clean.clone());
            actor_idx.insert(clean, i);
            i
        }
    };

    for raw in src.lines().skip(1) {
        let line = raw.trim();
        if line.is_empty() || line.starts_with("%%") {
            continue;
        }
        if let Some(rest) = line.strip_prefix("participant ").or_else(|| line.strip_prefix("actor ")) {
            let name = rest.split(" as ").next().unwrap_or(rest).trim();
            if !name.is_empty() {
                get_actor(name);
            }
            continue;
        }
        for (arrow, dashed) in [("-->>", true), ("->>", false), ("-->", true), ("->", false)] {
            if let Some(pos) = line.find(arrow) {
                let from = line[..pos].trim();
                let rhs = line[pos + arrow.len()..].trim();
                let (to, msg) = rhs.split_once(':').unwrap_or((rhs, ""));
                let fi = get_actor(from);
                let ti = get_actor(to);
                msgs.push((fi, ti, msg.trim().to_string(), dashed));
                break;
            }
        }
    }

    if actors.is_empty() {
        return None;
    }

    let col_step = 180.0f32;
    let pad_x = 90.0f32;
    let header_y = 20.0f32;
    let row_step = 44.0f32;
    let svg_w = pad_x * 2.0 + (actors.len().saturating_sub(1)) as f32 * col_step;
    let svg_h = 90.0 + msgs.len() as f32 * row_step + 36.0;

    let fg = hsla_to_hex(th.fg);
    let accent = hsla_to_hex(th.primary);
    let card = hsla_to_hex(th.card);
    let border = hsla_to_hex(th.border);

    let mut svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {svg_w:.0} {svg_h:.0}" width="{svg_w:.0}" height="{svg_h:.0}">
<defs>
  <marker id="seq-arrow" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="7" markerHeight="7" orient="auto">
    <path d="M 0 1.5 L 10 5 L 0 8.5 z" fill="{accent}" />
  </marker>
</defs>
"##
    );

    for (i, actor) in actors.iter().enumerate() {
        let cx = pad_x + i as f32 * col_step;
        svg.push_str(&format!(
            r#"<line x1="{cx:.1}" y1="{:.1}" x2="{cx:.1}" y2="{:.1}" stroke="{border}" stroke-width="1.3" stroke-dasharray="4,4" />"#,
            header_y + 34.0,
            svg_h - 18.0
        ));
        svg.push_str(&format!(
            r#"<rect x="{:.1}" y="{header_y:.1}" width="128" height="34" rx="8" fill="{card}" stroke="{accent}" stroke-width="1.4" />"#,
            cx - 64.0
        ));
        svg.push_str(&format!(
            r#"<text x="{cx:.1}" y="{:.1}" text-anchor="middle" font-family="sans-serif" font-size="12" font-weight="600" fill="{fg}">{}</text>"#,
            header_y + 21.0,
            xml_escape(actor)
        ));
    }

    for (idx, (fi, ti, msg, dashed)) in msgs.iter().enumerate() {
        let y = 84.0 + idx as f32 * row_step;
        let x1 = pad_x + *fi as f32 * col_step;
        let x2 = pad_x + *ti as f32 * col_step;
        let dash = if *dashed {
            r#" stroke-dasharray="5,4""#
        } else {
            ""
        };
        svg.push_str(&format!(
            r#"<line x1="{x1:.1}" y1="{y:.1}" x2="{x2:.1}" y2="{y:.1}" stroke="{accent}" stroke-width="1.5"{dash} marker-end="url(#seq-arrow)" />"#
        ));
        if !msg.is_empty() {
            let mx = (x1 + x2) * 0.5;
            svg.push_str(&format!(
                r#"<text x="{mx:.1}" y="{:.1}" text-anchor="middle" font-family="sans-serif" font-size="11.5" fill="{fg}">{}</text>"#,
                y - 7.0,
                xml_escape(msg)
            ));
        }
    }

    svg.push_str("</svg>");
    Some(svg)
}

/// Renders a Mermaid or inline SVG diagram card with Retina Metal preview, click-to-lightbox, and Copy.
pub fn render_vector_diagram_card(
    kind_label: &str,
    raw_source: &str,
    svg_source: &str,
    th: KarasTheme,
    svg_renderer: &SvgRenderer,
    id_key: String,
    on_copy: Arc<dyn Fn(String) + 'static>,
    on_open_lightbox: Arc<dyn Fn(LightboxItem) + 'static>,
) -> Option<AnyElement> {
    let cached = rasterize_svg_cached(svg_source, th, svg_renderer)?;
    let max_w = 720.0f32;
    let max_h = 380.0f32;
    let scale = (max_w / cached.width as f32)
        .min(max_h / cached.height as f32)
        .min(1.0);
    let dw = (cached.width as f32 * scale).max(160.0);
    let dh = (cached.height as f32 * scale).max(64.0);

    let lb_item = LightboxItem {
        title: format!("{kind_label} diagram"),
        render: cached.render.clone(),
        width: cached.width,
        height: cached.height,
        source_path: None,
    };
    let copy_payload = raw_source.to_string();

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
                                    .id(SharedString::from(format!("diag-zoom-{id_key}")))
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
                                    .child("Expand"),
                            )
                            .child(
                                div()
                                    .id(SharedString::from(format!("diag-copy-{id_key}")))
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
                                    .child("Copy"),
                            ),
                    ),
            )
            .child(
                div()
                    .id(SharedString::from(format!("diag-body-{id_key}")))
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
                        .id(SharedString::from(format!("diff-copy-{id_key}")))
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
                        .child("Copy"),
                ),
        )
        .child(div().w_full().py(px(6.0)).flex().flex_col().children(rows))
        .into_any_element()
}

// =========================================================================
// 5. Fullscreen Image & Diagram Lightbox Viewer Modal
// =========================================================================

pub fn render_lightbox_modal(
    item: &LightboxItem,
    zoom: f32,
    th: KarasTheme,
    lang: Lang,
    on_close: Arc<dyn Fn() + 'static>,
    on_zoom: Arc<dyn Fn(f32) + 'static>,
) -> AnyElement {
    let z = zoom.clamp(0.5, 3.0);
    let base_w = (item.width as f32).min(960.0).max(240.0);
    let base_h = (item.height as f32).min(620.0).max(160.0);
    let scale = (base_w / item.width.max(1) as f32)
        .min(base_h / item.height.max(1) as f32)
        .min(1.5)
        * z;
    let disp_w = (item.width.max(1) as f32 * scale).clamp(160.0, 2400.0);
    let disp_h = (item.height.max(1) as f32 * scale).clamp(100.0, 1800.0);

    let on_bg_close = on_close.clone();
    let on_x_close = on_close;
    let on_z_out = on_zoom.clone();
    let on_z_reset = on_zoom.clone();
    let on_z_in = on_zoom;

    let backdrop = div()
        .id("lightbox-backdrop")
        .absolute()
        .inset_0()
        .bg(hsla(0.0, 0.0, 0.0, 0.80))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .p(px(28.0))
        .on_click(move |_, _, _| on_bg_close())
        .child(modal_card_glide(
            "lightbox-card-glide",
            div()
                .id("lightbox-card")
                .max_w(relative(0.92))
                .max_h(relative(0.90))
                .rounded(px(14.0))
                .bg(th.card)
                .border_1()
                .border_color(th.border)
                .shadow_lg()
                .flex()
                .flex_col()
                .overflow_hidden()
                .on_click(|_, _, cx| cx.stop_propagation())
                .child(
                    div()
                        .h(px(46.0))
                        .px(px(14.0))
                        .border_b_1()
                        .border_color(th.divider)
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(12.0))
                        .child(
                            div()
                                .text_size(px(13.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(th.fg)
                                .overflow_hidden()
                                .text_ellipsis()
                                .whitespace_nowrap()
                                .child(item.title.clone()),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.0))
                                .child(
                                    div()
                                        .id("lb-zoom-out")
                                        .px(px(8.0))
                                        .py(px(3.5))
                                        .rounded(px(6.0))
                                        .bg(th.muted)
                                        .cursor(CursorStyle::PointingHand)
                                        .text_size(px(12.0))
                                        .text_color(th.fg)
                                        .hover(move |s| s.bg(th.hover))
                                        .on_click(move |_, _, _| on_z_out((z - 0.25).max(0.5)))
                                        .child("−"),
                                )
                                .child(
                                    div()
                                        .id("lb-zoom-reset")
                                        .px(px(8.0))
                                        .py(px(3.5))
                                        .rounded(px(6.0))
                                        .bg(th.muted)
                                        .cursor(CursorStyle::PointingHand)
                                        .text_size(px(11.5))
                                        .font_family(MONO_FONT)
                                        .text_color(th.muted_fg)
                                        .hover(move |s| s.bg(th.hover).text_color(th.fg))
                                        .on_click(move |_, _, _| on_z_reset(1.0))
                                        .child(format!("{:.0}%", z * 100.0)),
                                )
                                .child(
                                    div()
                                        .id("lb-zoom-in")
                                        .px(px(8.0))
                                        .py(px(3.5))
                                        .rounded(px(6.0))
                                        .bg(th.muted)
                                        .cursor(CursorStyle::PointingHand)
                                        .text_size(px(12.0))
                                        .text_color(th.fg)
                                        .hover(move |s| s.bg(th.hover))
                                        .on_click(move |_, _, _| on_z_in((z + 0.25).min(3.0)))
                                        .child("+"),
                                )
                                .when_some(item.source_path.clone(), |d, path| {
                                    d.child(
                                        div()
                                            .id("lb-open-ext")
                                            .px(px(9.0))
                                            .py(px(3.5))
                                            .rounded(px(6.0))
                                            .bg(th.muted)
                                            .cursor(CursorStyle::PointingHand)
                                            .text_size(px(11.5))
                                            .text_color(th.fg)
                                            .hover(move |s| s.bg(th.hover))
                                            .on_click(move |_, _, _| open_external_path(&path))
                                            .child(tr(lang, "Open", "打开")),
                                    )
                                })
                                .child(
                                    div()
                                        .id("lb-close")
                                        .size(px(28.0))
                                        .rounded(px(6.0))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .cursor(CursorStyle::PointingHand)
                                        .hover(move |s| s.bg(th.hover))
                                        .on_click(move |_, _, _| on_x_close())
                                        .child(svg_icon("icons/x.svg", 15.0, th.muted_fg)),
                                ),
                        ),
                )
                .child(
                    div()
                        .id("lb-img-scroll")
                        .flex_1()
                        .min_h(px(240.0))
                        .p(px(20.0))
                        .bg(th.code_bg)
                        .overflow_y_scroll()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            img(ImageSource::Render(item.render.clone()))
                                .w(px(disp_w))
                                .h(px(disp_h))
                                .object_fit(ObjectFit::Contain),
                        ),
                ),
        ));
    modal_backdrop_fade("lightbox-backdrop-fade", backdrop)
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::WindowAppearance;
    use karas_core::config::KarasConfig;

    #[test]
    fn inline_math_parses_latex_and_ignores_currency() {
        let parts = split_inline_math("欧拉 $e^{i\\pi} + 1 = 0$，价格 $99 与 $199 不误判。");
        assert!(
            parts
                .iter()
                .any(|p| matches!(p, MathInlinePart::Math(m) if m.contains('π') && m.contains('⁰') == false)),
            "expected parsed euler identity in {:?}",
            parts
        );
        let full_text: String = parts
            .iter()
            .filter_map(|p| match p {
                MathInlinePart::Text(t) => Some(t.as_str()),
                _ => None,
            })
            .collect();
        assert!(full_text.contains("$99 与 $199"), "currency must stay literal: {full_text}");
    }

    #[test]
    fn display_math_extracts_stacked_fraction() {
        let atoms = parse_display_math_atoms(
            r"\text{Attention}(Q, K, V) = \text{softmax}\left(\frac{QK^T}{\sqrt{d_k}}\right)V",
        );
        assert!(
            atoms
                .iter()
                .any(|a| matches!(a, DisplayMathAtom::Fraction { num, den } if num.contains("QKᵀ") && den.contains("√"))),
            "expected stacked fraction in {:?}",
            atoms
        );
    }

    #[test]
    fn mermaid_compiles_flowchart_and_sequence_to_valid_svg() {
        let cfg = KarasConfig::default();
        let dark = KarasTheme::resolve(&cfg, WindowAppearance::Dark);

        let flow = "flowchart LR\n  A[herdr-core] -->|RPC| B(libghostty-vt)\n  B --> C{GPUI Metal}";
        let svg = mermaid_to_svg(flow, dark).expect("flowchart svg");
        assert!(svg.starts_with("<svg ") && svg.ends_with("</svg>"));
        assert!(svg.contains("herdr-core") && svg.contains("libghostty-vt") && svg.contains("RPC"));

        let seq = "sequenceDiagram\n  User->>Karas: Enter\n  Karas-->>herdr: terminal.send";
        let ssvg = mermaid_to_svg(seq, dark).expect("sequence svg");
        assert!(ssvg.contains("User") && ssvg.contains("terminal.send"));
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

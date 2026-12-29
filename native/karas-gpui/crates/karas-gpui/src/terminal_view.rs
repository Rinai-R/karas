//! Production Ghostty (`libghostty-vt 1.0.1`) native GPUI Metal terminal view with:
//! - Direct `herdr-core` Unix-socket framed attach stream (zero Node/xterm/WebView)
//! - Per-theme 16-color ANSI palette + WCAG 3.5:1 luminance contrast guard (preserving box/sprite glyphs)
//! - Full Kitty Graphics Protocol inline images (PNG via `RustPngDecoder`, RGB/RGBA/Gray, z-layers, cropping)
//! - SGR 4:1–4:5 underline styles (Single, Double, Curly/Wavy, Dotted, Dashed) + SGR 58 custom underline color
//! - Official `ghostty_vt::key::Encoder` (Kitty Keyboard Protocol, DECCKM, modifyOtherKeys, F1–F12)
//! - Official `ghostty_vt::mouse::Encoder` (SGR/X10/UTF8 mouse tracking + Shift-bypass selection)
//! - Native macOS CJK/IME input via `EntityInputHandler` + `ElementInputHandler`
//! - Alternate-screen scroll wheel translation, double/triple-click selection, bracketed paste, and exit/scrollback HUD

use std::cell::Cell as StdCell;
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use ghostty_vt::key::{
    Action as VtKeyAction, Encoder as VtKeyEncoder, Event as VtKeyEvent, Key as VtKey,
    Mods as VtMods, OptionAsAlt,
};
use ghostty_vt::kitty::graphics::{ImageFormat as KittyImageFormat, RustPngDecoder, set_png_decoder};
use ghostty_vt::mouse::{
    Action as VtMouseAction, Button as VtMouseButton, Encoder as VtMouseEncoder,
    EncoderSize as VtMouseEncoderSize, Event as VtMouseEvent, Position as VtMousePos,
};
use ghostty_vt::render::{
    CellIterator, CursorVisualStyle, ImageIterator, ImageLayer, ImagePlacement,
    KittyPlacementKind, RenderState, RowIterator,
};
use ghostty_vt::screen::{CellWide, Screen};
use ghostty_vt::style::{Palette, RgbColor, StyleColor, Underline};
use ghostty_vt::terminal::{Mode, ScrollViewport, Scrollbar};
use ghostty_vt::{Event as VtEvent, Terminal, TerminalOptions};
use gpui::{
    App, Bounds, ClipboardEntry, ClipboardItem, Context, Corners, CursorStyle, ElementId, ElementInputHandler,
    Entity, EntityInputHandler, FocusHandle, Focusable, Font, FontStyle, FontWeight,
    GlobalElementId, Hsla, KeyDownEvent, Keystroke, LayoutId, Modifiers, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, PaintQuad, Pixels, Point, RenderImage, ScrollDelta, ScrollEvent,
    ShapedLine, SharedString, StrikethroughStyle, Style, TextRun, UTF16Selection, UnderlineStyle,
    Window, div, fill, hsla, point, prelude::*, px, relative, rgba, size,
};
use image::{Frame, RgbaImage};
use karas_core::config::KarasConfig;
use karas_core::herdr::{AttachEvent, AttachSession, HerdrClient};
use karas_core::i18n::{Lang, resolve_lang, tr};
use smallvec::SmallVec;

use crate::mark::Key;
use crate::command::{Command, Run};
use crate::components::{InputCopy, InputEvent, InputPaste, KarasTextInput, svg_icon};
use crate::macos_chrome::open_external_path;
use crate::motion::{popover_entrance, tooltip_view};
use crate::theme::{KarasTheme, with_alpha};
const MIN_CONTRAST_RATIO: f32 = 3.5;
/// The same over a picture, which is brighter in places than the color reckoned with.
const MIN_CONTRAST_OVER_PICTURE: f32 = 5.0;
const PAD_X: f32 = 10.0;
/// The header above has room of its own.
const PAD_TOP: f32 = 3.0;
const PAD_BOTTOM: f32 = 8.0;
/// Resizes settle this long before the program hears of them. Every step of a dragged or animated
/// pane edge would otherwise make it repaint, and leave another copy of its screen in scrollback.
/// Has to outlast the end of a pane's spring, whose last few pixels take some 150 ms.
const RESIZE_SETTLE: Duration = Duration::from_millis(160);
/// Longest a half-drawn synchronized update (mode 2026) keeps the previous frame on screen.
const SYNC_HOLD_MAX: Duration = Duration::from_millis(150);
/// Longest the previous frame stays after a resize for the program to draw itself anew.
const REDRAW_HOLD_MAX: Duration = Duration::from_millis(120);

thread_local! {
    static PNG_DECODER_INSTALLED: StdCell<bool> = const { StdCell::new(false) };
}

fn ensure_png_decoder() {
    PNG_DECODER_INSTALLED.with(|installed| {
        if !installed.get() {
            let _ = set_png_decoder(Some(Box::new(RustPngDecoder::new())));
            installed.set(true);
        }
    });
}

fn rgb_to_hsla(c: RgbColor) -> Hsla {
    let rgba_u32 = ((c.r as u32) << 24) | ((c.g as u32) << 16) | ((c.b as u32) << 8) | 0xFF;
    rgba(rgba_u32).into()
}

fn hex_u32_to_rgb(v: u32) -> RgbColor {
    RgbColor {
        r: ((v >> 16) & 0xFF) as u8,
        g: ((v >> 8) & 0xFF) as u8,
        b: (v & 0xFF) as u8,
    }
}

fn hsla_to_rgb(c: Hsla) -> RgbColor {
    let r = c.to_rgb();
    RgbColor {
        r: (r.r.clamp(0.0, 1.0) * 255.0).round() as u8,
        g: (r.g.clamp(0.0, 1.0) * 255.0).round() as u8,
        b: (r.b.clamp(0.0, 1.0) * 255.0).round() as u8,
    }
}

/// WCAG 2.1 relative luminance for an sRGB color.
fn srgb_luminance(c: RgbColor) -> f32 {
    let lin = |v: u8| {
        let s = v as f32 / 255.0;
        if s <= 0.03928 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(c.r) + 0.7152 * lin(c.g) + 0.0722 * lin(c.b)
}

/// WCAG 2.1 contrast ratio in `[1.0, 21.0]`.
pub(crate) fn wcag_contrast(a: RgbColor, b: RgbColor) -> f32 {
    let (la, lb) = (srgb_luminance(a), srgb_luminance(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

/// Box-drawing, block elements, Powerline, and legacy-computing graphics retain intentional colors.
pub(crate) fn preserves_graphics_color(text: &str) -> bool {
    text.chars().next().is_some_and(|c| {
        matches!(
            c as u32,
            0x2500..=0x259f | 0xe0b0..=0xe0d7 | 0x1fb00..=0x1fbff | 0x1cc00..=0x1cebf
        )
    })
}

/// Ensures foreground text meets `min_contrast` against `bg` by preserving hue when possible
/// and falling back to crisp ink/paper endpoints when `fg` would otherwise vanish into `bg`.
pub(crate) fn enforce_contrast(fg: RgbColor, bg: RgbColor, min_contrast: f32) -> RgbColor {
    if min_contrast <= 1.0 || wcag_contrast(fg, bg) >= min_contrast {
        return fg;
    }
    let light = RgbColor {
        r: 0xf2,
        g: 0xf2,
        b: 0xf6,
    };
    let dark = RgbColor {
        r: 0x1a,
        g: 0x1d,
        b: 0x24,
    };
    let target = if wcag_contrast(light, bg) >= wcag_contrast(dark, bg) {
        light
    } else {
        dark
    };
    // Binary-search minimal blend toward `target` so tinted ANSI hues stay recognizable.
    let mut lo = 0.0f32;
    let mut hi = 1.0f32;
    for _ in 0..8 {
        let mid = 0.5 * (lo + hi);
        let cand = RgbColor {
            r: (fg.r as f32 + (target.r as f32 - fg.r as f32) * mid).round() as u8,
            g: (fg.g as f32 + (target.g as f32 - fg.g as f32) * mid).round() as u8,
            b: (fg.b as f32 + (target.b as f32 - fg.b as f32) * mid).round() as u8,
        };
        if wcag_contrast(cand, bg) >= min_contrast {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    RgbColor {
        r: (fg.r as f32 + (target.r as f32 - fg.r as f32) * hi).round() as u8,
        g: (fg.g as f32 + (target.g as f32 - fg.g as f32) * hi).round() as u8,
        b: (fg.b as f32 + (target.b as f32 - fg.b as f32) * hi).round() as u8,
    }
}

fn build_theme_palette(theme: KarasTheme) -> Palette {
    let mut pal = Palette::default();
    let ansi16 = theme.terminal_ansi16();
    for (idx, hex_val) in ansi16.iter().enumerate() {
        pal.0[idx] = hex_u32_to_rgb(*hex_val);
    }
    pal
}

/// Convert raw Ghostty Kitty graphics pixel bytes into GPUI's BGRA `RenderImage`.
fn kitty_pixels_to_render_image(
    width: u32,
    height: u32,
    format: KittyImageFormat,
    data: &[u8],
) -> Option<Arc<RenderImage>> {
    if width == 0 || height == 0 || data.is_empty() {
        return None;
    }
    let pixel_count = (width as usize).checked_mul(height as usize)?;
    let mut bgra = vec![0u8; pixel_count * 4];
    match format {
        KittyImageFormat::Rgba => {
            if data.len() < pixel_count * 4 {
                return None;
            }
            for (dst, src) in bgra.chunks_exact_mut(4).zip(data.chunks_exact(4)) {
                dst[0] = src[2];
                dst[1] = src[1];
                dst[2] = src[0];
                dst[3] = src[3];
            }
        }
        KittyImageFormat::Rgb => {
            if data.len() < pixel_count * 3 {
                return None;
            }
            for (dst, src) in bgra.chunks_exact_mut(4).zip(data.chunks_exact(3)) {
                dst[0] = src[2];
                dst[1] = src[1];
                dst[2] = src[0];
                dst[3] = 0xFF;
            }
        }
        KittyImageFormat::GrayAlpha => {
            if data.len() < pixel_count * 2 {
                return None;
            }
            for (dst, src) in bgra.chunks_exact_mut(4).zip(data.chunks_exact(2)) {
                dst[0] = src[0];
                dst[1] = src[0];
                dst[2] = src[0];
                dst[3] = src[1];
            }
        }
        KittyImageFormat::Gray => {
            if data.len() < pixel_count {
                return None;
            }
            for (dst, &g) in bgra.chunks_exact_mut(4).zip(data.iter()) {
                dst[0] = g;
                dst[1] = g;
                dst[2] = g;
                dst[3] = 0xFF;
            }
        }
        _ => return None,
    }
    let img_buf = RgbaImage::from_raw(width, height, bgra)?;
    let frame = Frame::new(img_buf);
    Some(Arc::new(RenderImage::new(SmallVec::from_elem(frame, 1))))
}

#[derive(Clone)]
struct CachedCell {
    text: String,
    wide: CellWide,
    fg: Hsla,
    bg: Option<Hsla>,
    bold: bool,
    italic: bool,
    underline: Underline,
    underline_color: Option<Hsla>,
    strikethrough: bool,
}

#[derive(Clone)]
struct ResolvedKittyImage {
    placement: ImagePlacement,
    image: Arc<RenderImage>,
    img_w: u32,
    img_h: u32,
}

/// What the last finished screen looked like, ready to paint.
#[derive(Default)]
struct GridFrame {
    rows: Vec<Vec<CachedCell>>,
    cursor: Option<ghostty_vt::render::Cursor>,
    below_bg: Vec<ResolvedKittyImage>,
    below_text: Vec<ResolvedKittyImage>,
    above_text: Vec<ResolvedKittyImage>,
    bg: Option<RgbColor>,
}

pub struct GhosttyTerminalView {
    herdr: Option<HerdrClient>,
    pane_id: Option<String>,
    stream: Option<AttachSession>,
    terminal: Terminal,
    render_state: RenderState,
    row_iter: RowIterator,
    cell_iter: CellIterator,
    image_iter: ImageIterator,
    key_encoder: VtKeyEncoder,
    mouse_encoder: VtMouseEncoder,
    image_cache: HashMap<(u32, u64), (Arc<RenderImage>, u32, u32)>,
    focus_handle: FocusHandle,
    theme: KarasTheme,
    font_size: f32,
    default_font_size: f32,
    min_contrast: f32,
    line_height: f32,
    font_weight: f32,
    font_family: SharedString,
    /// The grid the program draws for, as the core last announced it.
    cols: u16,
    rows: u16,
    /// The size last asked of the core.
    asked: (u16, u16),
    /// The announced grid is the one asked for, not another client's.
    grid_is_ours: bool,
    /// The grid this pane has room for, `None` until laid out.
    fit: Option<(u16, u16)>,
    /// `fit` changed and the program hasn't been told yet.
    fit_changed_at: Option<Instant>,
    /// Attach as soon as `fit` is known, so the program is resized once and not twice.
    attach_when_fit: bool,
    /// Last told to the core.
    was_focused: bool,
    /// A synchronized update is being drawn since then.
    held_since: Option<Instant>,
    /// Output arrived that isn't on screen yet because of `held_since`.
    held_output: bool,
    /// Something of this session was drawn.
    drawn: bool,
    /// Resized then, and whether the program has begun to draw for the new size. Until it is done
    /// the core shows the old screen reflowed, which is wrong for most programs.
    resized: Option<(Instant, bool)>,
    frame: Rc<GridFrame>,
    cell_w: f32,
    cell_h: f32,
    last_bounds: Option<Bounds<Pixels>>,
    selection: Option<((usize, usize), (usize, usize))>,
    selecting: bool,
    mouse_button_down: Option<MouseButton>,
    scroll_accum: f32,
    scrolled_up_lines: isize,
    scrollbar_state: Option<Scrollbar>,
    started_at: Instant,
    connected: bool,
    session_exited: bool,
    status_line: Option<String>,
    ime_preedit: String,
    last_grid_text: Vec<Vec<String>>,
    find_open: bool,
    find_idx: usize,
    find_input: Entity<KarasTextInput>,
    lang: Lang,
    _pump_task: gpui::Task<()>,
}

impl GhosttyTerminalView {
    pub fn new(
        herdr: Option<HerdrClient>,
        cfg: &KarasConfig,
        theme: KarasTheme,
        cx: &mut Context<Self>,
    ) -> Self {
        ensure_png_decoder();
        let cols = 100u16;
        let rows = 32u16;
        let mut terminal = Terminal::new(TerminalOptions {
            cols,
            rows,
            max_scrollback: 10_000_000,
        })
        .expect("libghostty-vt Terminal::new");

        let _ = terminal.set_kitty_image_storage_limit(64 * 1024 * 1024);
        let _ = terminal.set_kitty_image_from_file_allowed(true);
        let _ = terminal.set_kitty_image_from_shared_mem_allowed(true);
        Self::apply_terminal_palette(&mut terminal, theme);

        let render_state = RenderState::new().expect("ghostty RenderState::new");
        let row_iter = RowIterator::new().expect("ghostty RowIterator::new");
        let cell_iter = CellIterator::new().expect("ghostty CellIterator::new");
        let image_iter = ImageIterator::new().expect("ghostty ImageIterator::new");
        let key_encoder = VtKeyEncoder::new().expect("ghostty key::Encoder::new");
        let mouse_encoder = VtMouseEncoder::new().expect("ghostty mouse::Encoder::new");

        // 60Hz lightweight VT drain loop so incoming herdr-core output renders smoothly.
        let pump_task = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(16))
                    .await;
                let keep_going = this.update(cx, |view, cx| {
                    if view.fit_changed_at.is_some_and(|t| t.elapsed() >= RESIZE_SETTLE) {
                        view.apply_fit();
                    }
                    if view.drain_stream() {
                        cx.notify();
                    }
                });
                if keep_going.is_err() {
                    break;
                }
            }
        });

        let lang = resolve_lang(&cfg.language);
        let default_font_size = (cfg.terminal.font_size as f32).clamp(10.0, 26.0);
        let find_input = cx.new(|cx| {
            let mut inp = KarasTextInput::new(cx, find_placeholder(lang), false, true);
            inp.font_size = 12.0;
            inp.apply_theme(&theme);
            inp
        });
        cx.subscribe(&find_input, |this, _, ev: &InputEvent, cx| match ev {
            InputEvent::Changed(_) => {
                this.find_idx = 0;
                cx.notify();
            }
            InputEvent::Submitted(_) => {
                this.find_next(cx);
            }
            _ => {}
        })
        .detach();

        Self {
            herdr,
            pane_id: None,
            stream: None,
            terminal,
            render_state,
            row_iter,
            cell_iter,
            image_iter,
            key_encoder,
            mouse_encoder,
            image_cache: HashMap::new(),
            focus_handle: cx.focus_handle(),
            theme,
            font_size: default_font_size,
            default_font_size,
            min_contrast: min_contrast(cfg),
            line_height: (cfg.terminal.line_height as f32).clamp(1.0, 2.0),
            font_weight: (cfg.terminal.font_weight as f32).clamp(200.0, 700.0),
            font_family: resolve_terminal_font(&cfg.terminal.font),
            cols,
            rows,
            asked: (cols, rows),
            grid_is_ours: true,
            fit: None,
            fit_changed_at: None,
            attach_when_fit: false,
            was_focused: false,
            held_since: None,
            held_output: false,
            drawn: false,
            resized: None,
            frame: Rc::default(),
            cell_w: 8.2,
            cell_h: 18.0,
            last_bounds: None,
            selection: None,
            selecting: false,
            mouse_button_down: None,
            scroll_accum: 0.0,
            scrolled_up_lines: 0,
            scrollbar_state: None,
            started_at: Instant::now(),
            connected: false,
            session_exited: false,
            status_line: None,
            ime_preedit: String::new(),
            last_grid_text: Vec::new(),
            find_open: false,
            find_idx: 0,
            find_input,
            lang,
            _pump_task: pump_task,
        }
    }

    /// The rows shown, without the blanks at their ends.
    #[cfg(test)]
    pub fn screen(&self) -> Vec<String> {
        self.last_grid_text.iter().map(|row| row.concat().trim_end().to_string()).collect()
    }

    pub fn open_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.find_open = true;
        self.find_idx = 0;
        let fh = self.find_input.read(cx).focus_handle(cx);
        window.focus(&fh, cx);
        cx.notify();
    }

    pub fn close_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.find_open {
            self.find_open = false;
            self.find_idx = 0;
            self.find_input.update(cx, |i, cx| i.clear(cx));
            window.focus(&self.focus_handle, cx);
            cx.notify();
        }
    }

    pub fn is_find_open(&self) -> bool {
        self.find_open
    }

    pub fn find_next(&mut self, cx: &mut Context<Self>) {
        self.find_idx = self.find_idx.saturating_add(1);
        cx.notify();
    }

    pub fn find_prev(&mut self, cx: &mut Context<Self>) {
        let q = self.find_input.read(cx).text().to_string();
        let total = find_terminal_grid_matches(&self.last_grid_text, &q).len();
        if total > 0 {
            self.find_idx = (self.find_idx + total - 1) % total;
        }
        cx.notify();
    }

    fn apply_terminal_palette(terminal: &mut Terminal, theme: KarasTheme) {
        let _ = terminal.set_default_fg_color(Some(hsla_to_rgb(theme.fg)));
        let _ = terminal.set_default_bg_color(Some(hsla_to_rgb(theme.canvas_bg)));
        let _ = terminal.set_default_cursor_color(Some(hsla_to_rgb(theme.cursor)));
        let _ = terminal.set_default_color_palette(Some(build_theme_palette(theme)));
    }

    pub fn apply_config(&mut self, cfg: &KarasConfig, theme: KarasTheme, cx: &mut Context<Self>) {
        self.theme = theme;
        self.default_font_size = (cfg.terminal.font_size as f32).clamp(10.0, 26.0);
        self.font_size = self.default_font_size;
        self.min_contrast = min_contrast(cfg);
        self.line_height = (cfg.terminal.line_height as f32).clamp(1.0, 2.0);
        self.font_weight = (cfg.terminal.font_weight as f32).clamp(200.0, 700.0);
        self.lang = resolve_lang(&cfg.language);
        let placeholder = find_placeholder(self.lang);
        self.find_input.update(cx, |i, _| {
            i.apply_theme(&theme);
            i.placeholder = placeholder.into();
        });
        self.font_family = resolve_terminal_font(&cfg.terminal.font);
        Self::apply_terminal_palette(&mut self.terminal, theme);
        cx.notify();
    }

    pub fn set_herdr(&mut self, herdr: Option<HerdrClient>) {
        self.herdr = herdr;
    }

    /// Shows `pane_id`'s terminal; `None` lets go of it, which gives the size back to whichever
    /// other client has it open.
    pub fn attach_pane(&mut self, pane_id: Option<&str>, cx: &mut Context<Self>) {
        let pane_id = pane_id.filter(|s| !s.is_empty());
        let same = self.pane_id.as_deref() == pane_id;
        if same && (pane_id.is_none() || self.attach_when_fit || self.stream.is_some()) {
            return;
        }
        self.stream = None;
        self.pane_id = pane_id.map(str::to_string);
        self.selection = None;
        self.selecting = false;
        self.mouse_button_down = None;
        self.scrolled_up_lines = 0;
        self.scrollbar_state = None;
        self.session_exited = false;
        self.ime_preedit.clear();
        self.image_cache.clear();
        self.terminal.reset();
        self.connected = false;
        self.status_line = None;
        self.was_focused = false;
        self.held_since = None;
        self.held_output = false;
        self.drawn = false;
        self.resized = None;
        self.attach_when_fit = pane_id.is_some();
        if pane_id.is_none() {
            // The pane may have another size when it is shown again.
            self.fit = None;
            self.fit_changed_at = None;
        } else if self.fit.is_some() {
            self.open_stream();
        }
        cx.notify();
    }

    fn open_stream(&mut self) {
        self.attach_when_fit = false;
        let (Some(id), Some((cols, rows))) = (self.pane_id.clone(), self.fit) else {
            return;
        };
        self.fit_changed_at = None;
        ensure_png_decoder();
        let Some(client) = &self.herdr else {
            self.status_line = Some(tr(self.lang, "herdr-core is offline", "herdr-core 未连接").to_string());
            let msg = "\r\n\x1b[38;2;245;158;11m[herdr-core]\x1b[0m Not running. Reopen this terminal once it is.\r\n";
            self.terminal.vt_write(msg.as_bytes());
            return;
        };
        match AttachSession::attach(client.socket(), &id, cols, rows, 4096) {
            Ok(stream) => {
                self.asked = (cols, rows);
                self.stream = Some(stream);
                self.connected = true;
            }
            Err(err) => {
                self.session_exited = true;
                self.status_line = Some(format!("herdr attach failed: {err}"));
                let msg = format!(
                    "\r\n\x1b[38;2;248;113;113m[herdr-core]\x1b[0m Failed to attach to {id}: {err}\r\n"
                );
                self.terminal.vt_write(msg.as_bytes());
            }
        }
    }

    pub fn reconnect(&mut self, cx: &mut Context<Self>) {
        let target = self.pane_id.take();
        self.attach_pane(target.as_deref(), cx);
    }

    fn refresh_scrollbar_state(&mut self) {
        if let Ok(sb) = self.terminal.scrollbar() {
            self.scrollbar_state = Some(sb);
            let dist_from_bottom = sb.total.saturating_sub(sb.offset.saturating_add(sb.len));
            self.scrolled_up_lines = dist_from_bottom as isize;
        }
    }

    /// Feeds what arrived to the emulator. True when the screen should be painted again.
    fn drain_stream(&mut self) -> bool {
        let mut got_any = false;
        let mut closed = false;
        let events: Vec<AttachEvent> = self
            .stream
            .as_ref()
            .map(|s| s.try_events().collect())
            .unwrap_or_default();
        if !events.is_empty() {
            got_any = true;
            ensure_png_decoder();
            let mut replies = Vec::new();
            for event in events {
                let mut resized = false;
                match event {
                    AttachEvent::Data(bytes) => {
                        self.terminal.vt_write(&bytes);
                        self.drawn = true;
                    }
                    AttachEvent::Resize(cols, rows) => {
                        self.grid_is_ours = (cols, rows) == self.asked;
                        resized = self.grid_is_ours
                            && self.drawn
                            && (cols, rows) != (self.cols, self.rows);
                        self.resize_grid(cols, rows);
                    }
                    AttachEvent::Closed => {
                        closed = true;
                        break;
                    }
                }
                for ev in self.terminal.events() {
                    match (ev, &mut self.resized) {
                        (VtEvent::PtyWrite(data), _) => replies.push(data),
                        (VtEvent::RenderHold(true), Some((_, redrawing))) => *redrawing = true,
                        (VtEvent::RenderHold(false), Some((_, true))) => self.resized = None,
                        _ => {}
                    }
                }
                if resized {
                    self.resized = Some((Instant::now(), false));
                }
            }
            if let Some(stream) = &self.stream {
                for r in replies {
                    stream.write_automatic(&r);
                }
            }
            self.refresh_scrollbar_state();
            self.held_since = if self.terminal.mode(Mode::SYNC_OUTPUT).unwrap_or(false) {
                self.held_since.or_else(|| Some(Instant::now()))
            } else {
                None
            };
        }
        if closed && self.connected {
            self.connected = false;
            self.session_exited = true;
            self.status_line = Some(tr(self.lang, "Terminal session ended", "终端会话已结束").to_string());
            self.stream = None;
            self.held_since = None;
            self.resized = None;
        }
        let now_ms = self.started_at.elapsed().as_millis() as u64;
        if let Ok(Some(_)) = self.terminal.tick_kitty_animations(now_ms) {
            got_any = true;
        }
        got_any |= self.held_output;
        self.held_output = got_any && self.is_held();
        got_any && !self.held_output
    }

    /// The program is halfway through drawing: keep showing the previous frame.
    fn is_held(&self) -> bool {
        self.held_since.is_some_and(|t| t.elapsed() < SYNC_HOLD_MAX)
            || self.resized.is_some_and(|(t, _)| t.elapsed() < REDRAW_HOLD_MAX)
    }

    fn resize_grid(&mut self, cols: u16, rows: u16) {
        if cols == 0 || rows == 0 || (cols, rows) == (self.cols, self.rows) {
            return;
        }
        self.cols = cols;
        self.rows = rows;
        let _ = self.terminal.resize(
            cols,
            rows,
            self.cell_w.round() as u32,
            self.cell_h.round() as u32,
        );
    }

    /// Takes note of how many cells the laid-out pane has room for.
    fn set_fit(&mut self, cols: u16, rows: u16) {
        if self.fit == Some((cols, rows)) {
            return;
        }
        let first = self.fit.replace((cols, rows)).is_none();
        if self.attach_when_fit {
            self.open_stream();
        } else if first || self.stream.is_none() {
            self.apply_fit();
        } else {
            self.fit_changed_at = Some(Instant::now());
        }
    }

    fn apply_fit(&mut self) {
        self.fit_changed_at = None;
        let Some((cols, rows)) = self.fit else {
            return;
        };
        if let Some(stream) = &self.stream {
            self.asked = (cols, rows);
            stream.resize(cols, rows);
        } else {
            self.resize_grid(cols, rows);
            self.refresh_scrollbar_state();
        }
    }

    /// How much smaller than usual to draw so that a grid sized for another client's bigger
    /// window shows whole instead of cut off at the right.
    fn foreign_scale(&self, inner_w: f32, inner_h: f32, cell_w: f32, cell_h: f32) -> f32 {
        if self.grid_is_ours || self.stream.is_none() {
            return 1.0;
        }
        (inner_w / (f32::from(self.cols) * cell_w))
            .min(inner_h / (f32::from(self.rows) * cell_h))
            .clamp(0.4, 1.0)
    }

    /// Tells the core when the user comes to this terminal or leaves it, so the program follows
    /// the size of the client in use.
    fn sync_focus(&mut self, focused: bool) {
        if let Some(stream) = &self.stream
            && focused != self.was_focused
        {
            stream.focus(focused);
            self.was_focused = focused;
        }
    }

    fn send_bytes(&self, bytes: &[u8]) {
        if let Some(stream) = &self.stream {
            stream.write_input(bytes);
        }
    }

    fn is_mouse_reporting(&self, mods: &Modifiers) -> bool {
        !mods.shift && self.terminal.is_mouse_tracking().unwrap_or(false)
    }

    fn encode_and_send_mouse(
        &mut self,
        action: VtMouseAction,
        button: Option<VtMouseButton>,
        position: Point<Pixels>,
        mods: &Modifiers,
    ) {
        let Some(bounds) = self.last_bounds else {
            return;
        };
        let sx = f32::from(position.x - bounds.left()).max(0.0);
        let sy = f32::from(position.y - bounds.top()).max(0.0);

        self.mouse_encoder.set_options_from_terminal(&self.terminal);
        self.mouse_encoder.set_size(VtMouseEncoderSize {
            screen_width: f32::from(bounds.size.width).round().max(1.0) as u32,
            screen_height: f32::from(bounds.size.height).round().max(1.0) as u32,
            cell_width: self.cell_w.round().max(1.0) as u32,
            cell_height: self.cell_h.round().max(1.0) as u32,
            padding_top: 0,
            padding_bottom: 0,
            padding_right: 0,
            padding_left: 0,
        });
        let _ = self
            .mouse_encoder
            .set_any_button_pressed(self.mouse_button_down.is_some());

        if let Ok(mut ev) = VtMouseEvent::new() {
            ev.set_action(action)
                .set_button(button)
                .set_mods(gpui_mods_to_vt(mods))
                .set_position(VtMousePos { x: sx, y: sy });
            let mut buf = Vec::with_capacity(32);
            if self.mouse_encoder.encode_to_vec(&ev, &mut buf).is_ok() && !buf.is_empty() {
                self.send_bytes(&buf);
            }
        }
    }

    fn normalized_selection(&self) -> Option<((usize, usize), (usize, usize))> {
        let (a, b) = self.selection?;
        if a == b {
            return None;
        }
        if (a.1, a.0) <= (b.1, b.0) {
            Some((a, b))
        } else {
            Some((b, a))
        }
    }

    fn selected_text(&self) -> Option<String> {
        let ((sc, sr), (ec, er)) = self.normalized_selection()?;
        let mut out = String::new();
        for row in sr..=er {
            let Some(line) = self.last_grid_text.get(row) else {
                continue;
            };
            let start_c = if row == sr { sc } else { 0 };
            let end_c = if row == er {
                ec.min(line.len().saturating_sub(1))
            } else {
                line.len().saturating_sub(1)
            };
            let mut row_s = String::new();
            for c in start_c..=end_c {
                if let Some(cell) = line.get(c) {
                    if cell.is_empty() {
                        row_s.push(' ');
                    } else {
                        row_s.push_str(cell);
                    }
                }
            }
            out.push_str(row_s.trim_end());
            if row < er {
                out.push('\n');
            }
        }
        if out.is_empty() { None } else { Some(out) }
    }

    fn word_bounds_at(&self, col: usize, row: usize) -> Option<(usize, usize)> {
        let line = self.last_grid_text.get(row)?;
        word_bounds_in_row(line, col)
    }

    fn cell_at_point(&self, pos: Point<Pixels>) -> (usize, usize) {
        let Some(bounds) = self.last_bounds else {
            return (0, 0);
        };
        let rx = f32::from((pos.x - bounds.left()).max(px(0.0)));
        let ry = f32::from((pos.y - bounds.top()).max(px(0.0)));
        let col = ((rx / self.cell_w).floor() as usize).min(self.cols.saturating_sub(1) as usize);
        let row = ((ry / self.cell_h).floor() as usize).min(self.rows.saturating_sub(1) as usize);
        (col, row)
    }

    fn on_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus_handle, cx);
        // Cmd+Click opens HTTP(S) URLs or existing local file paths cleanly even over TUI apps.
        if event.button == MouseButton::Left && event.modifiers.platform {
            let (col, row) = self.cell_at_point(event.position);
            if let Some(line) = self.last_grid_text.get(row)
                && let Some(target) =
                    extract_url_at(line, col).or_else(|| extract_file_link_at(line, col))
            {
                self.selecting = false;
                self.mouse_button_down = None;
                open_external_path(&target);
                cx.stop_propagation();
                return;
            }
        }

        self.mouse_button_down = Some(event.button);

        if self.is_mouse_reporting(&event.modifiers) {
            self.encode_and_send_mouse(
                VtMouseAction::Press,
                gpui_button_to_vt(event.button),
                event.position,
                &event.modifiers,
            );
            return;
        }

        if event.button != MouseButton::Left {
            return;
        }
        let (col, row) = self.cell_at_point(event.position);
        match event.click_count {
            2 => {
                self.selecting = false;
                if let Some((s, e)) = self.word_bounds_at(col, row) {
                    self.selection = Some(((s, row), (e, row)));
                }
            }
            3.. => {
                self.selecting = false;
                let max_col = self
                    .last_grid_text
                    .get(row)
                    .map(|r| r.len())
                    .unwrap_or(self.cols as usize)
                    .saturating_sub(1);
                self.selection = Some(((0, row), (max_col, row)));
            }
            _ => {
                self.selecting = true;
                self.selection = Some(((col, row), (col, row)));
            }
        }
        cx.notify();
    }

    fn on_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_mouse_reporting(&event.modifiers) {
            let btn = event.pressed_button.and_then(gpui_button_to_vt);
            self.encode_and_send_mouse(VtMouseAction::Motion, btn, event.position, &event.modifiers);
            return;
        }
        if self.selecting {
            let cell = self.cell_at_point(event.position);
            if let Some((start, _)) = self.selection {
                self.selection = Some((start, cell));
                cx.notify();
            }
        }
    }

    fn on_mouse_up(&mut self, event: &MouseUpEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let was_down = self.mouse_button_down.take();
        if self.is_mouse_reporting(&event.modifiers) {
            let btn = was_down
                .or(Some(event.button))
                .and_then(gpui_button_to_vt);
            self.encode_and_send_mouse(
                VtMouseAction::Release,
                btn,
                event.position,
                &event.modifiers,
            );
            return;
        }
        self.selecting = false;
        cx.notify();
    }

    fn on_scroll_wheel(
        &mut self,
        event: &ScrollEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let dy = match event.delta {
            ScrollDelta::Lines(p) => p.y * 3.0,
            ScrollDelta::Pixels(p) => f32::from(p.y) / self.cell_h.max(12.0),
        };
        self.scroll_accum += dy;
        let lines = self.scroll_accum.trunc() as isize;
        if lines == 0 {
            return;
        }
        self.scroll_accum -= lines as f32;

        // 1. If the TUI enabled mouse tracking (vim/tmux/htop/omp), emit mouse wheel buttons 4/5.
        if self.is_mouse_reporting(&event.modifiers) {
            let btn = if lines > 0 {
                VtMouseButton::Four
            } else {
                VtMouseButton::Five
            };
            let steps = lines.unsigned_abs().min(6);
            for _ in 0..steps {
                self.encode_and_send_mouse(
                    VtMouseAction::Press,
                    Some(btn),
                    event.position,
                    &event.modifiers,
                );
            }
            return;
        }

        // 2. On alternate screen (less/man/vim without mouse mode), map wheel to Up/Down arrows.
        if matches!(self.terminal.active_screen(), Ok(Screen::Alternate)) {
            let app_cursor = self
                .terminal
                .mode(Mode::DECCKM)
                .unwrap_or(false);
            let seq: &[u8] = if lines > 0 {
                if app_cursor { b"\x1bOA" } else { b"\x1b[A" }
            } else if app_cursor {
                b"\x1bOB"
            } else {
                b"\x1b[B"
            };
            let steps = lines.unsigned_abs().min(5);
            for _ in 0..steps {
                self.send_bytes(seq);
            }
            return;
        }

        // 3. Normal scrollback viewport scroll.
        self.terminal
            .scroll_viewport(ScrollViewport::Delta(-lines));
        self.scrolled_up_lines = (self.scrolled_up_lines + lines).max(0);
        self.refresh_scrollbar_state();
        cx.notify();
    }

    fn scroll_to_bottom(&mut self, cx: &mut Context<Self>) {
        self.terminal.scroll_viewport(ScrollViewport::Bottom);
        self.scrolled_up_lines = 0;
        self.refresh_scrollbar_state();
        cx.notify();
    }

    /// Copies what is selected, if anything is.
    fn copy(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(text) = self.selected_text() else { return false };
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        self.selection = None;
        cx.notify();
        true
    }

    fn paste(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(text) = cx.read_from_clipboard().and_then(|item| pasted_text(&item)) else {
            return false;
        };
        self.terminal.scroll_viewport(ScrollViewport::Bottom);
        self.scrolled_up_lines = 0;
        self.selection = None;
        self.refresh_scrollbar_state();
        let bracketed = self.terminal.mode(Mode::BRACKETED_PASTE).unwrap_or(false);
        self.send_bytes(&encode_paste_bytes(&text, bracketed));
        cx.notify();
        true
    }

    /// While it has the focus, the size of the text is its own.
    fn on_command(&mut self, Run(command): &Run, _: &mut Window, cx: &mut Context<Self>) {
        self.font_size = match command {
            Command::LargerText => (self.font_size + 1.0).min(26.0),
            Command::SmallerText => (self.font_size - 1.0).max(10.0),
            Command::DefaultText => self.default_font_size,
            _ => return cx.propagate(),
        };
        cx.notify();
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        // Deletes to the start of the line, as in any text field. Programs know that as Ctrl+U.
        let delete_line;
        let ks = if event.keystroke.key == "backspace"
            && event.keystroke.modifiers == Modifiers::command()
        {
            delete_line =
                Keystroke { modifiers: Modifiers::control(), key: "u".into(), key_char: None };
            &delete_line
        } else {
            &event.keystroke
        };
        if ks.modifiers.platform {
            let done = match ks.key.as_str() {
                "c" => self.copy(cx),
                "v" => self.paste(cx),
                _ => return,
            };
            if done {
                cx.stop_propagation();
                return;
            }
        }

        // Let macOS IME (`EntityInputHandler`) handle plain printable characters when composing or
        // when no non-shift terminal modifiers are held and it's not a control/function key.
        if !ks.modifiers.control
            && !ks.modifiers.alt
            && !ks.modifiers.platform
            && !self.ime_preedit.is_empty()
        {
            return;
        }

        self.terminal.scroll_viewport(ScrollViewport::Bottom);
        self.scrolled_up_lines = 0;
        self.refresh_scrollbar_state();
        self.selection = None;

        if let Some(seq) = encode_keystroke_ghostty(&mut self.key_encoder, &self.terminal, ks) {
            self.send_bytes(&seq);
            cx.stop_propagation();
        }
    }
}

fn gpui_button_to_vt(btn: MouseButton) -> Option<VtMouseButton> {
    match btn {
        MouseButton::Left => Some(VtMouseButton::Left),
        MouseButton::Right => Some(VtMouseButton::Right),
        MouseButton::Middle => Some(VtMouseButton::Middle),
        _ => None,
    }
}

fn gpui_mods_to_vt(m: &Modifiers) -> VtMods {
    let mut out = VtMods::empty();
    if m.shift {
        out |= VtMods::SHIFT;
    }
    if m.alt {
        out |= VtMods::ALT;
    }
    if m.control {
        out |= VtMods::CTRL;
    }
    if m.platform {
        out |= VtMods::SUPER;
    }
    out
}

fn gpui_key_to_vt(key: &str) -> Option<(VtKey, Option<char>)> {
    let k = match key {
        "a" => (VtKey::A, Some('a')),
        "b" => (VtKey::B, Some('b')),
        "c" => (VtKey::C, Some('c')),
        "d" => (VtKey::D, Some('d')),
        "e" => (VtKey::E, Some('e')),
        "f" => (VtKey::F, Some('f')),
        "g" => (VtKey::G, Some('g')),
        "h" => (VtKey::H, Some('h')),
        "i" => (VtKey::I, Some('i')),
        "j" => (VtKey::J, Some('j')),
        "k" => (VtKey::K, Some('k')),
        "l" => (VtKey::L, Some('l')),
        "m" => (VtKey::M, Some('m')),
        "n" => (VtKey::N, Some('n')),
        "o" => (VtKey::O, Some('o')),
        "p" => (VtKey::P, Some('p')),
        "q" => (VtKey::Q, Some('q')),
        "r" => (VtKey::R, Some('r')),
        "s" => (VtKey::S, Some('s')),
        "t" => (VtKey::T, Some('t')),
        "u" => (VtKey::U, Some('u')),
        "v" => (VtKey::V, Some('v')),
        "w" => (VtKey::W, Some('w')),
        "x" => (VtKey::X, Some('x')),
        "y" => (VtKey::Y, Some('y')),
        "z" => (VtKey::Z, Some('z')),
        "0" => (VtKey::Digit0, Some('0')),
        "1" => (VtKey::Digit1, Some('1')),
        "2" => (VtKey::Digit2, Some('2')),
        "3" => (VtKey::Digit3, Some('3')),
        "4" => (VtKey::Digit4, Some('4')),
        "5" => (VtKey::Digit5, Some('5')),
        "6" => (VtKey::Digit6, Some('6')),
        "7" => (VtKey::Digit7, Some('7')),
        "8" => (VtKey::Digit8, Some('8')),
        "9" => (VtKey::Digit9, Some('9')),
        "-" => (VtKey::Minus, Some('-')),
        "=" => (VtKey::Equal, Some('=')),
        "[" => (VtKey::BracketLeft, Some('[')),
        "]" => (VtKey::BracketRight, Some(']')),
        "\\" => (VtKey::Backslash, Some('\\')),
        ";" => (VtKey::Semicolon, Some(';')),
        "'" => (VtKey::Quote, Some('\'')),
        "`" => (VtKey::Backquote, Some('`')),
        "," => (VtKey::Comma, Some(',')),
        "." => (VtKey::Period, Some('.')),
        "/" => (VtKey::Slash, Some('/')),
        "enter" => (VtKey::Enter, None),
        "backspace" => (VtKey::Backspace, None),
        "tab" => (VtKey::Tab, None),
        "escape" => (VtKey::Escape, None),
        "space" => (VtKey::Space, Some(' ')),
        "up" => (VtKey::ArrowUp, None),
        "down" => (VtKey::ArrowDown, None),
        "left" => (VtKey::ArrowLeft, None),
        "right" => (VtKey::ArrowRight, None),
        "home" => (VtKey::Home, None),
        "end" => (VtKey::End, None),
        "insert" => (VtKey::Insert, None),
        "delete" => (VtKey::Delete, None),
        "pageup" => (VtKey::PageUp, None),
        "pagedown" => (VtKey::PageDown, None),
        "f1" => (VtKey::F1, None),
        "f2" => (VtKey::F2, None),
        "f3" => (VtKey::F3, None),
        "f4" => (VtKey::F4, None),
        "f5" => (VtKey::F5, None),
        "f6" => (VtKey::F6, None),
        "f7" => (VtKey::F7, None),
        "f8" => (VtKey::F8, None),
        "f9" => (VtKey::F9, None),
        "f10" => (VtKey::F10, None),
        "f11" => (VtKey::F11, None),
        "f12" => (VtKey::F12, None),
        _ => return None,
    };
    Some(k)
}

/// Encodes a GPUI `Keystroke` through official `libghostty-vt`'s `key::Encoder`, honoring
/// live terminal modes (Kitty Keyboard Protocol, DECCKM, modifyOtherKeys, OptionAsAlt).
pub(crate) fn encode_keystroke_ghostty(
    encoder: &mut VtKeyEncoder,
    terminal: &Terminal,
    ks: &gpui::Keystroke,
) -> Option<Vec<u8>> {
    encoder.set_options_from_terminal(terminal);
    encoder.set_macos_option_as_alt(OptionAsAlt::True);

    let key_lower = ks.key.to_ascii_lowercase();
    let mods = gpui_mods_to_vt(&ks.modifiers);

    if let Some((vt_key, unshifted)) = gpui_key_to_vt(&key_lower)
        && let Ok(mut ev) = VtKeyEvent::new()
    {
        ev.set_action(VtKeyAction::Press)
            .set_key(vt_key)
            .set_mods(mods);
        if let Some(cp) = unshifted {
            ev.set_unshifted_codepoint(cp);
        }
        // Only supply UTF-8 text when it is printable (not C0 control chars / macOS PUA keys).
        if let Some(ch) = &ks.key_char
            && !ch.is_empty()
            && !ks.modifiers.control
            && ch
                .chars()
                .all(|c| !c.is_control() && !(0xF700..=0xF8FF).contains(&(c as u32)))
        {
            ev.set_utf8(Some(ch.as_str()));
        } else {
            ev.set_utf8::<&str>(None);
        }

        let mut out = Vec::with_capacity(24);
        if encoder.encode_to_vec(&ev, &mut out).is_ok() && !out.is_empty() {
            return Some(out);
        }
    }

    // Fallback for non-US layout characters without a direct VtKey mapping.
    if let Some(ch) = &ks.key_char
        && !ch.is_empty()
        && ch.chars().all(|c| !c.is_control())
    {
        if ks.modifiers.alt {
            let mut v = Vec::with_capacity(ch.len() + 1);
            v.push(0x1b);
            v.extend_from_slice(ch.as_bytes());
            return Some(v);
        }
        return Some(ch.as_bytes().to_vec());
    }
    None
}

impl EntityInputHandler for GhosttyTerminalView {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        let utf16: Vec<u16> = self.ime_preedit.encode_utf16().collect();
        let s = range_utf16.start.min(utf16.len());
        let e = range_utf16.end.min(utf16.len()).max(s);
        *actual_range = Some(s..e);
        Some(String::from_utf16_lossy(&utf16[s..e]))
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let len = self.ime_preedit.encode_utf16().count();
        Some(UTF16Selection {
            range: len..len,
            reversed: false,
        })
    }

    fn marked_text_range(
        &self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        if self.ime_preedit.is_empty() {
            None
        } else {
            Some(0..self.ime_preedit.encode_utf16().count())
        }
    }

    fn unmark_text(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if !self.ime_preedit.is_empty() {
            let committed = std::mem::take(&mut self.ime_preedit);
            self.send_bytes(committed.as_bytes());
            cx.notify();
        }
    }

    fn replace_text_in_range(
        &mut self,
        _range_utf16: Option<Range<usize>>,
        text: &str,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.ime_preedit.clear();
        if !text.is_empty() {
            self.terminal.scroll_viewport(ScrollViewport::Bottom);
            self.scrolled_up_lines = 0;
            self.refresh_scrollbar_state();
            self.selection = None;
            self.send_bytes(text.as_bytes());
        }
        cx.notify();
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        _range_utf16: Option<Range<usize>>,
        new_text: &str,
        _new_selected_range_utf16: Option<Range<usize>>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.ime_preedit = new_text.to_string();
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        _range_utf16: Range<usize>,
        bounds: Bounds<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let cursor = self
            .render_state
            .update(&self.terminal)
            .ok()
            .and_then(|snap| snap.cursor().ok())
            .and_then(|c| c.viewport);
        if let Some(vp) = cursor {
            let x = bounds.left() + px(PAD_X + vp.x as f32 * self.cell_w);
            let y = bounds.top() + px(PAD_TOP + vp.y as f32 * self.cell_h);
            Some(Bounds::new(point(x, y), size(px(self.cell_w), px(self.cell_h))))
        } else {
            Some(Bounds::new(
                point(bounds.left() + px(PAD_X), bounds.top() + px(PAD_TOP)),
                size(px(self.cell_w), px(self.cell_h)),
            ))
        }
    }

    fn character_index_for_point(
        &mut self,
        _pos: Point<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        Some(self.ime_preedit.encode_utf16().count())
    }
}

impl Focusable for GhosttyTerminalView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

struct GhosttyCanvasElement {
    view: Entity<GhosttyTerminalView>,
}

struct GhosttyPrepaint {
    bg_quad: Option<PaintQuad>,
    cell_bg_quads: Vec<PaintQuad>,
    decoration_quads: Vec<PaintQuad>,
    text_lines: Vec<(Point<Pixels>, ShapedLine)>,
    frame: Rc<GridFrame>,
    cursor_quad: Option<PaintQuad>,
    ime_overlay: Option<(PaintQuad, Point<Pixels>, ShapedLine)>,
    scrollbar_thumb: Option<PaintQuad>,
    cell_w: f32,
    cell_h: f32,
}

impl gpui::Element for GhosttyCanvasElement {
    type RequestLayoutState = ();
    type PrepaintState = GhosttyPrepaint;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        style.size.width = relative(1.0).into();
        style.size.height = relative(1.0).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _req: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let (base_size, line_h_mult, font_weight, font_family, theme, ime_preedit) = {
            let v = self.view.read(cx);
            (
                v.font_size,
                v.line_height,
                v.font_weight,
                v.font_family.clone(),
                v.theme,
                v.ime_preedit.clone(),
            )
        };

        let mut base_style = window.text_style();
        base_style.font_family = font_family.clone();
        base_style.font_weight = FontWeight(font_weight);
        let mut base_font = base_style.font();
        let measure_char = |ch: &'static str, font: &gpui::Font, font_size: f32, window: &mut Window| -> f32 {
            let run = TextRun {
                len: ch.len(),
                font: font.clone(),
                color: theme.fg,
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            f32::from(
                window
                    .text_system()
                    .shape_line(ch.into(), px(font_size), &[run], None)
                    .width,
            )
        };
        let mut m_w = measure_char("M", &base_font, base_size, window);
        let i_w = measure_char("i", &base_font, base_size, window);
        // Never allow missing custom font names to silently fall back to proportional SF Pro.
        if (m_w - i_w).abs() > 0.5 && font_family.as_ref() != BUNDLED_MONO_FONT {
            base_style.font_family = BUNDLED_MONO_FONT.into();
            base_font = base_style.font();
            m_w = measure_char("M", &base_font, base_size, window);
        }
        let mut font_size = base_size;
        let mut cell_w = m_w.max(font_size * 0.56);
        let mut cell_h = (font_size * line_h_mult).round().max(12.0);
        let inner_w = (f32::from(bounds.size.width) - PAD_X * 2.0).max(160.0);
        let inner_h = (f32::from(bounds.size.height) - PAD_TOP - PAD_BOTTOM).max(80.0);
        let fit_cols = ((inner_w / cell_w).floor() as u16).clamp(20, 400);
        let fit_rows = ((inner_h / cell_h).floor() as u16).clamp(6, 200);
        let scale = self.view.update(cx, |view, _| {
            view.set_fit(fit_cols, fit_rows);
            let _ = view.drain_stream();
            view.foreign_scale(inner_w, inner_h, cell_w, cell_h)
        });
        if scale < 1.0 {
            font_size *= scale;
            cell_w *= scale;
            cell_h *= scale;
        }

        let origin = point(bounds.left() + px(PAD_X), bounds.top() + px(PAD_TOP));

        let (
            frame,
            scrollbar_state,
            scrolled_up_lines,
            term_rows,
            find_matches,
            find_active_idx,
        ) = self.view.update(cx, |view, cx| {
            view.last_bounds = Some(Bounds::new(origin, size(px(inner_w), px(inner_h))));
            view.cell_w = cell_w;
            view.cell_h = cell_h;

            let mut grid_rows: Vec<Vec<CachedCell>> = Vec::new();
            let mut plain_grid: Vec<Vec<String>> = Vec::new();
            let mut below_bg = Vec::new();
            let mut below_text = Vec::new();
            let mut above_text = Vec::new();
            let mut cursor_out = None;
            let mut default_bg_rgb = hsla_to_rgb(theme.canvas_bg);
            let mut default_fg_rgb = hsla_to_rgb(theme.fg);
            let mut palette_snapshot: Option<[RgbColor; 256]> = None;
            let norm_sel = view.normalized_selection();
            let held = view.is_held();

            if !held && let Ok(snapshot) = view.render_state.update(&view.terminal) {
                if let Ok(colors) = snapshot.colors() {
                    default_fg_rgb = colors.foreground;
                    default_bg_rgb = colors.background;
                    palette_snapshot = Some(colors.palette);
                }
                cursor_out = snapshot.cursor().ok();

                // Extract Kitty Graphics placements and populate BGRA texture cache.
                let mut placements: Vec<ImagePlacement> = Vec::new();
                if let Ok(mut img_it) = view.image_iter.update(&snapshot) {
                    while let Some(Ok(p)) = img_it.next() {
                        placements.push(p);
                    }
                }
                placements.sort_by_key(|p| (p.layer, p.z));
                if !placements.is_empty()
                    && let Ok(gfx) = view.terminal.kitty_graphics()
                {
                    for p in placements {
                        let key = (p.image_id, p.image_generation);
                        if !view.image_cache.contains_key(&key)
                            && let Some(img) = gfx.image(p.image_id)
                            && let (Ok(w), Ok(h), Ok(fmt), Ok(data)) =
                                (img.width(), img.height(), img.format(), img.data())
                            && let Some(render_img) =
                                kitty_pixels_to_render_image(w, h, fmt, data)
                        {
                            view.image_cache.insert(key, (render_img, w, h));
                        }
                        if let Some((render_img, w, h)) = view.image_cache.get(&key) {
                            let resolved = ResolvedKittyImage {
                                placement: p,
                                image: render_img.clone(),
                                img_w: *w,
                                img_h: *h,
                            };
                            match p.layer {
                                ImageLayer::BelowBackground => below_bg.push(resolved),
                                ImageLayer::BelowText => below_text.push(resolved),
                                ImageLayer::AboveText => above_text.push(resolved),
                            }
                        }
                    }
                }

                // Extract visible rows and cells via Ghostty's zero-copy iterators.
                if let Ok(mut row_it) = view.row_iter.update(&snapshot) {
                    let mut row_idx = 0usize;
                    while let Some(row) = row_it.next() {
                        let vy = row.viewport_y().unwrap_or(row_idx as i32);
                        if vy < 0 {
                            continue;
                        }
                        let mut cells = Vec::with_capacity(view.cols as usize);
                        let mut plain = Vec::with_capacity(view.cols as usize);
                        if let Ok(mut cell_it) = view.cell_iter.update(row) {
                            let mut col_idx = 0usize;
                            while let Some(cell) = cell_it.next() {
                                let wide = cell
                                    .raw_cell()
                                    .and_then(|c| c.wide())
                                    .unwrap_or(CellWide::Narrow);
                                let mut text = String::new();
                                let _ = cell.graphemes_utf8(&mut text);
                                let is_kitty_placeholder = is_kitty_placeholder_grapheme(&text);
                                if is_kitty_placeholder {
                                    text.clear();
                                }
                                plain.push(text.clone());
                                let style = cell.style().unwrap_or_default();
                                let mut fg_rgb = cell
                                    .fg_color()
                                    .ok()
                                    .flatten()
                                    .unwrap_or(default_fg_rgb);
                                let mut bg_rgb = cell.bg_color().ok().flatten();

                                if style.inverse {
                                    let orig_fg = fg_rgb;
                                    fg_rgb = bg_rgb.unwrap_or(default_bg_rgb);
                                    bg_rgb = Some(orig_fg);
                                }

                                let effective_bg_rgb = bg_rgb.unwrap_or(default_bg_rgb);
                                if !text.is_empty()
                                    && text != " "
                                    && !style.invisible
                                    && !preserves_graphics_color(&text)
                                {
                                    fg_rgb = enforce_contrast(
                                        fg_rgb,
                                        effective_bg_rgb,
                                        view.min_contrast,
                                    );
                                }

                                let mut fg = rgb_to_hsla(fg_rgb);
                                let mut bg = bg_rgb.map(rgb_to_hsla);

                                if selection_contains(norm_sel, col_idx, row_idx) {
                                    bg = Some(with_alpha(theme.primary, 0.38));
                                }
                                if style.faint {
                                    fg = with_alpha(fg, 0.62);
                                }
                                if style.invisible {
                                    fg = with_alpha(fg, 0.0);
                                }

                                let ul_color_rgb = match style.underline_color {
                                    StyleColor::Rgb(c) => Some(c),
                                    StyleColor::Palette(idx) => {
                                        palette_snapshot.map(|p| p[idx.0 as usize])
                                    }
                                    StyleColor::None => None,
                                };
                                let underline_color = ul_color_rgb.map(|c| {
                                    rgb_to_hsla(enforce_contrast(
                                        c,
                                        effective_bg_rgb,
                                        view.min_contrast,
                                    ))
                                });

                                cells.push(CachedCell {
                                    text,
                                    wide,
                                    fg,
                                    bg: if is_kitty_placeholder && !selection_contains(norm_sel, col_idx, row_idx) {
                                        None
                                    } else {
                                        bg
                                    },
                                    bold: style.bold,
                                    italic: style.italic,
                                    underline: if is_kitty_placeholder {
                                        Underline::None
                                    } else {
                                        style.underline
                                    },
                                    underline_color: if is_kitty_placeholder {
                                        None
                                    } else {
                                        underline_color
                                    },
                                    strikethrough: !is_kitty_placeholder && style.strikethrough,
                                });
                                col_idx += 1;
                            }
                        }
                        grid_rows.push(cells);
                        plain_grid.push(plain);
                        row_idx += 1;
                    }
                }
            }
            if !held {
                view.last_grid_text = plain_grid;
                view.frame = Rc::new(GridFrame {
                    rows: grid_rows,
                    cursor: cursor_out,
                    below_bg,
                    below_text,
                    above_text,
                    bg: Some(default_bg_rgb),
                });
            }
            let find_matches = if view.find_open {
                let q = view.find_input.read(cx).text().to_string();
                find_terminal_grid_matches(&view.last_grid_text, &q)
            } else {
                Vec::new()
            };
            let find_active_idx = if find_matches.is_empty() {
                0
            } else {
                view.find_idx % find_matches.len()
            };
            (
                view.frame.clone(),
                view.scrollbar_state,
                view.scrolled_up_lines,
                view.rows,
                find_matches,
                find_active_idx,
            )
        });

        let mut cell_bg_quads = Vec::new();
        let mut decoration_quads = Vec::new();
        let mut text_lines = Vec::new();

        for (r_idx, row) in frame.rows.iter().enumerate() {
            let row_y = origin.y + px(r_idx as f32 * cell_h);

            // 1. Coalesce adjacent background spans.
            let mut c = 0usize;
            while c < row.len() {
                if let Some(bg_col) = row[c].bg {
                    let start = c;
                    while c + 1 < row.len() && row[c + 1].bg == Some(bg_col) {
                        c += 1;
                    }
                    let span = (c - start + 1) as f32;
                    cell_bg_quads.push(fill(
                        Bounds::new(
                            point(origin.x + px(start as f32 * cell_w), row_y),
                            size(px(span * cell_w + 0.5), px(cell_h + 0.5)),
                        ),
                        bg_col,
                    ));
                }
                c += 1;
            }

            // 1b. Paint Terminal Cmd+F search match highlights on Metal GPU.
            for (m_idx, &(mr, mc0, mc1)) in find_matches.iter().enumerate() {
                if mr == r_idx && mc1 > mc0 {
                    let is_active = m_idx == find_active_idx;
                    let hl_col = if is_active {
                        with_alpha(theme.warning, if theme.dark { 0.58 } else { 0.48 })
                    } else {
                        with_alpha(theme.warning, if theme.dark { 0.26 } else { 0.22 })
                    };
                    cell_bg_quads.push(fill(
                        Bounds::new(
                            point(origin.x + px(mc0 as f32 * cell_w), row_y),
                            size(px((mc1 - mc0) as f32 * cell_w), px(cell_h)),
                        ),
                        hl_col,
                    ));
                }
            }
            // 2. Render Double / Dotted / Dashed custom underline geometry quads (SGR 4:2, 4:4, 4:5).
            let mut ucol = 0usize;
            while ucol < row.len() {
                let ul = row[ucol].underline;
                if matches!(ul, Underline::Double | Underline::Dotted | Underline::Dashed) {
                    let ul_col = row[ucol].underline_color.unwrap_or(row[ucol].fg);
                    let start = ucol;
                    while ucol + 1 < row.len()
                        && row[ucol + 1].underline == ul
                        && row[ucol + 1].underline_color.unwrap_or(row[ucol + 1].fg) == ul_col
                    {
                        ucol += 1;
                    }
                    let x0 = f32::from(origin.x) + start as f32 * cell_w;
                    let w_px = (ucol - start + 1) as f32 * cell_w;
                    let base_y = f32::from(row_y) + cell_h - 2.5;
                    match ul {
                        Underline::Double => {
                            decoration_quads.push(fill(
                                Bounds::new(point(px(x0), px(base_y - 2.0)), size(px(w_px), px(1.0))),
                                ul_col,
                            ));
                            decoration_quads.push(fill(
                                Bounds::new(point(px(x0), px(base_y)), size(px(w_px), px(1.0))),
                                ul_col,
                            ));
                        }
                        Underline::Dotted => {
                            let mut dx = 0.0f32;
                            while dx < w_px {
                                let dw = 1.6f32.min(w_px - dx);
                                decoration_quads.push(fill(
                                    Bounds::new(
                                        point(px(x0 + dx), px(base_y)),
                                        size(px(dw), px(1.4)),
                                    ),
                                    ul_col,
                                ));
                                dx += 3.4;
                            }
                        }
                        Underline::Dashed => {
                            let mut dx = 0.0f32;
                            while dx < w_px {
                                let dw = 4.5f32.min(w_px - dx);
                                decoration_quads.push(fill(
                                    Bounds::new(
                                        point(px(x0 + dx), px(base_y)),
                                        size(px(dw), px(1.4)),
                                    ),
                                    ul_col,
                                ));
                                dx += 7.5;
                            }
                        }
                        _ => {}
                    }
                }
                ucol += 1;
            }

            // 3. Shape text in contiguous non-spacer runs anchored to exact grid column X.
            let mut col = 0usize;
            while col < row.len() {
                let cell = &row[col];
                if matches!(cell.wide, CellWide::SpacerTail | CellWide::SpacerHead)
                    || cell.text.is_empty()
                    || cell.text == " "
                {
                    col += 1;
                    continue;
                }

                let start_col = col;
                let mut seg_text = String::new();
                let mut runs = Vec::new();

                if matches!(cell.wide, CellWide::Narrow) && cell.text.is_ascii() {
                    while col < row.len() {
                        let cur = &row[col];
                        if !matches!(cur.wide, CellWide::Narrow) {
                            break;
                        }
                        if cur.text.is_empty() {
                            if col + 1 < row.len() && row[col + 1].text.is_empty() {
                                break;
                            }
                            seg_text.push(' ');
                            runs.push(make_cell_run(1, cur, &base_font));
                            col += 1;
                            continue;
                        }
                        if !cur.text.is_ascii() {
                            break;
                        }
                        let before = seg_text.len();
                        seg_text.push_str(&cur.text);
                        let added = seg_text.len() - before;
                        merge_or_push_run(&mut runs, added, cur, &base_font);
                        col += 1;
                    }
                } else {
                    seg_text.push_str(&cell.text);
                    runs.push(make_cell_run(seg_text.len(), cell, &base_font));
                    col += 1;
                }

                if !seg_text.is_empty() {
                    let shaped = window.text_system().shape_line(
                        SharedString::from(seg_text),
                        px(font_size),
                        &runs,
                        None,
                    );
                    let pos = point(origin.x + px(start_col as f32 * cell_w), row_y);
                    text_lines.push((pos, shaped));
                }
            }
        }

        // Hardware cursor quad + IME composition overlay at cursor position.
        let mut ime_overlay = None;
        let cursor_quad = frame.cursor.and_then(|cur| {
            let vp = cur.viewport?;
            let cx_px = origin.x + px(vp.x as f32 * cell_w);
            let cy_px = origin.y + px(vp.y as f32 * cell_h);

            if !ime_preedit.is_empty() {
                let run = TextRun {
                    len: ime_preedit.len(),
                    font: base_font.clone(),
                    color: theme.fg,
                    background_color: None,
                    underline: Some(UnderlineStyle {
                        thickness: px(1.5),
                        color: Some(theme.primary),
                        wavy: false,
                    }),
                    strikethrough: None,
                };
                let shaped = window.text_system().shape_line(
                    SharedString::from(ime_preedit.clone()),
                    px(font_size),
                    &[run],
                    None,
                );
                let pill_w = shaped.width + px(8.0);
                let pill_quad = fill(
                    Bounds::new(point(cx_px - px(2.0), cy_px), size(pill_w, px(cell_h))),
                    theme.popover,
                );
                ime_overlay = Some((pill_quad, point(cx_px + px(2.0), cy_px), shaped));
            }

            if !cur.visible {
                return None;
            }
            let cursor_color = with_alpha(theme.cursor, 0.85);
            let b = match cur.visual_style {
                CursorVisualStyle::Bar => Bounds::new(point(cx_px, cy_px), size(px(2.0), px(cell_h))),
                CursorVisualStyle::Underline => Bounds::new(
                    point(cx_px, cy_px + px(cell_h - 2.0)),
                    size(px(cell_w), px(2.0)),
                ),
                CursorVisualStyle::BlockHollow => {
                    Bounds::new(point(cx_px, cy_px), size(px(cell_w), px(cell_h)))
                }
                _ => Bounds::new(point(cx_px, cy_px), size(px(cell_w), px(cell_h))),
            };
            let fill_color = if matches!(cur.visual_style, CursorVisualStyle::BlockHollow) {
                hsla(0.0, 0.0, 0.0, 0.0)
            } else {
                with_alpha(cursor_color, 0.42)
            };
            let mut quad = fill(b, fill_color);
            if matches!(cur.visual_style, CursorVisualStyle::BlockHollow) {
                quad.border_widths = gpui::Edges::all(px(1.5));
                quad.border_color = cursor_color;
            }
            Some(quad)
        });

        // The pane behind already has the theme's background, see-through when the window is. Only
        // a color the program set itself is painted.
        let bg_quad = frame
            .bg
            .filter(|bg| *bg != hsla_to_rgb(theme.canvas_bg))
            .map(|bg| fill(bounds, rgb_to_hsla(bg)));

        let track_top = f32::from(bounds.top()) + PAD_TOP;
        let track_height = (f32::from(bounds.size.height) - PAD_TOP - PAD_BOTTOM).max(0.0);
        let effective_sb = scrollbar_state.or_else(|| {
            (scrolled_up_lines > 0).then(|| {
                let len = term_rows.max(1) as u64;
                let total = len + scrolled_up_lines as u64;
                Scrollbar {
                    total,
                    offset: 0,
                    len,
                }
            })
        });
        let scrollbar_thumb = effective_sb
            .and_then(|sb| compute_scrollbar_thumb(track_top, track_height, sb))
            .map(|(thumb_y, thumb_h)| {
                let alpha = if scrolled_up_lines > 0 { 0.65 } else { 0.32 };
                let thumb_bounds = Bounds::new(
                    point(bounds.right() - px(6.0), px(thumb_y)),
                    size(px(3.0), px(thumb_h)),
                );
                fill(thumb_bounds, with_alpha(theme.muted_fg, alpha))
                    .corner_radii(Corners::all(px(1.5)))
            });

        GhosttyPrepaint {
            bg_quad,
            cell_bg_quads,
            decoration_quads,
            text_lines,
            frame,
            cursor_quad,
            ime_overlay,
            scrollbar_thumb,
            cell_w,
            cell_h,
        }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _req: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        // Register native IME handler while terminal is focused so CJK/Pinyin/Kana commits cleanly.
        let fh = self.view.read(cx).focus_handle.clone();
        window.handle_input(&fh, ElementInputHandler::new(bounds, self.view.clone()), cx);

        let origin = point(bounds.left() + px(PAD_X), bounds.top() + px(PAD_TOP));

        if let Some(bg) = &prepaint.bg_quad {
            window.paint_quad(bg.clone());
        }

        paint_kitty_images(
            &prepaint.frame.below_bg,
            origin,
            bounds,
            prepaint.cell_w,
            prepaint.cell_h,
            window,
        );

        for q in &prepaint.cell_bg_quads {
            window.paint_quad(q.clone());
        }

        paint_kitty_images(
            &prepaint.frame.below_text,
            origin,
            bounds,
            prepaint.cell_w,
            prepaint.cell_h,
            window,
        );

        let lh = px(prepaint.cell_h);
        for (pos, line) in &prepaint.text_lines {
            let _ = line.paint(*pos, lh, gpui::TextAlign::Left, None, window, cx);
        }

        for dq in &prepaint.decoration_quads {
            window.paint_quad(dq.clone());
        }

        paint_kitty_images(
            &prepaint.frame.above_text,
            origin,
            bounds,
            prepaint.cell_w,
            prepaint.cell_h,
            window,
        );

        if let Some(cur) = &prepaint.cursor_quad {
            window.paint_quad(cur.clone());
        }

        if let Some((bg_q, pos, line)) = &prepaint.ime_overlay {
            window.paint_quad(bg_q.clone());
            let _ = line.paint(*pos, lh, gpui::TextAlign::Left, None, window, cx);
        }
        if let Some(thumb) = &prepaint.scrollbar_thumb {
            window.paint_quad(thumb.clone());
        }
    }
}

fn make_cell_run(len: usize, cell: &CachedCell, base_font: &Font) -> TextRun {
    let mut font = base_font.clone();
    if cell.bold {
        font.weight = FontWeight::BOLD;
    }
    if cell.italic {
        font.style = FontStyle::Italic;
    }
    let ul_color = cell.underline_color.unwrap_or(cell.fg);
    let underline = match cell.underline {
        Underline::Single => Some(UnderlineStyle {
            thickness: px(1.0),
            color: Some(ul_color),
            wavy: false,
        }),
        Underline::Curly => Some(UnderlineStyle {
            thickness: px(1.4),
            color: Some(ul_color),
            wavy: true,
        }),
        // Double, Dotted, Dashed are painted via crisp custom geometry quads in prepaint/paint.
        _ => None,
    };
    TextRun {
        len,
        font,
        color: cell.fg,
        background_color: None,
        underline,
        strikethrough: cell.strikethrough.then_some(StrikethroughStyle {
            thickness: px(1.0),
            color: Some(cell.fg),
        }),
    }
}

fn merge_or_push_run(runs: &mut Vec<TextRun>, len: usize, cell: &CachedCell, base_font: &Font) {
    let run = make_cell_run(len, cell, base_font);
    if let Some(last) = runs.last_mut()
        && last.color == run.color
        && last.font.weight == run.font.weight
        && last.font.style == run.font.style
        && last.underline == run.underline
        && last.strikethrough == run.strikethrough
    {
        last.len += len;
        return;
    }
    runs.push(run);
}

fn paint_kitty_images(
    images: &[ResolvedKittyImage],
    origin: Point<Pixels>,
    clip_bounds: Bounds<Pixels>,
    cell_w: f32,
    cell_h: f32,
    window: &mut Window,
) {
    for item in images {
        let p = &item.placement;
        let is_virtual = p.kind == KittyPlacementKind::Virtual;
        let dest_x = f32::from(origin.x)
            + p.viewport_col as f32 * cell_w
            + if is_virtual { 0.0 } else { p.cell_offset_x as f32 };
        let dest_y = f32::from(origin.y)
            + p.viewport_row as f32 * cell_h
            + if is_virtual { 0.0 } else { p.cell_offset_y as f32 };
        let dest_w = if !is_virtual && p.pixel_width > 0 {
            p.pixel_width as f32
        } else {
            p.grid_cols.max(1) as f32 * cell_w
        };
        let dest_h = if !is_virtual && p.pixel_height > 0 {
            p.pixel_height as f32
        } else {
            p.grid_rows.max(1) as f32 * cell_h
        };
        if dest_w <= 0.0 || dest_h <= 0.0 {
            continue;
        }
        let dest_bounds =
            Bounds::new(point(px(dest_x), px(dest_y)), size(px(dest_w), px(dest_h)))
                .intersect(&clip_bounds);

        let src_w = if p.source_width > 0 {
            p.source_width as f32
        } else {
            item.img_w.max(1) as f32
        };
        let src_h = if p.source_height > 0 {
            p.source_height as f32
        } else {
            item.img_h.max(1) as f32
        };
        let scale_x = dest_w / src_w;
        let scale_y = dest_h / src_h;
        let full_x = dest_x - (p.source_x as f32) * scale_x;
        let full_y = dest_y - (p.source_y as f32) * scale_y;
        let full_w = (item.img_w.max(1) as f32) * scale_x;
        let full_h = (item.img_h.max(1) as f32) * scale_y;
        let image_bounds = Bounds::new(point(px(full_x), px(full_y)), size(px(full_w), px(full_h)));

        let _ = window.paint_image(
            dest_bounds,
            image_bounds,
            Corners::default(),
            item.image.clone(),
            0,
            false,
        );
    }
}

impl Render for GhosttyTerminalView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.sync_focus(window.is_window_active() && self.focus_handle.is_focused(window));
        let view = cx.entity().clone();
        let (th, lang) = (self.theme, self.lang);
        let scrolled_up = self.scrolled_up_lines.max(0);
        let show_scroll_pill = scrolled_up > 0;
        let show_exit_pill = self.session_exited;
        let exit_msg = self
            .status_line
            .clone()
            .unwrap_or_else(|| tr(lang, "Session ended", "会话已结束").to_string());

        div()
            .key("ghostty-terminal-root")
            .track_focus(&self.focus_handle)
            .cursor(CursorStyle::IBeam)
            .size_full()
            .relative()
            .overflow_hidden()
            .on_key_down(cx.listener(Self::on_key_down))
            .on_action(cx.listener(Self::on_command))
            .on_action(cx.listener(|this, _: &InputCopy, _, cx| {
                this.copy(cx);
            }))
            .on_action(cx.listener(|this, _: &InputPaste, _, cx| {
                this.paste(cx);
            }))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_down(MouseButton::Right, cx.listener(Self::on_mouse_down))
            .on_mouse_down(MouseButton::Middle, cx.listener(Self::on_mouse_down))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up(MouseButton::Right, cx.listener(Self::on_mouse_up))
            .on_mouse_up(MouseButton::Middle, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_scroll(cx.listener(Self::on_scroll_wheel))
            .child(GhosttyCanvasElement { view })
            .when(show_scroll_pill, |d| {
                let label = match lang {
                    Lang::Zh => format!("↑ {scrolled_up} 行"),
                    Lang::En if scrolled_up == 1 => "↑ 1 line".to_string(),
                    Lang::En => format!("↑ {scrolled_up} lines"),
                };
                d.child(
                    div()
                        .key("term-scroll-badge")
                        .absolute()
                        .top(px(10.0))
                        .right(px(14.0))
                        .px(px(9.0))
                        .py(px(3.5))
                        .rounded(px(99.0))
                        .bg(with_alpha(th.popover, 0.92))
                        .border_1()
                        .border_color(with_alpha(th.border, 0.7))
                        .shadow_sm()
                        .cursor(CursorStyle::PointingHand)
                        .text_size(px(11.0))
                        .font_family(BUNDLED_MONO_FONT)
                        .text_color(th.muted_fg)
                        .hover(move |s| s.bg(th.hover).text_color(th.fg))
                        .on_click(cx.listener(|this, _, _, cx| this.scroll_to_bottom(cx)))
                        .child(label),
                )
            })
            .when(self.find_open, |d| {
                let q = self.find_input.read(cx).text().to_string();
                let matches = find_terminal_grid_matches(&self.last_grid_text, &q);
                let total = matches.len();
                let active_pos = if total > 0 { self.find_idx % total } else { 0 };
                let has_q = !q.trim().is_empty();
                let badge = if total == 0 {
                    "0 / 0".to_string()
                } else {
                    format!("{} / {}", active_pos + 1, total)
                };
                let bar = div()
                    .key("term-find-bar")
                    .w(px(310.0))
                    .px(px(10.0))
                    .py(px(6.0))
                    .rounded(px(10.0))
                    .bg(th.popover)
                    .border_1()
                    .border_color(with_alpha(th.border, 0.90))
                    .shadow_lg()
                    .flex()
                    .items_center()
                    .gap(px(5.0))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(svg_icon("icons/search.svg", 13.0, th.muted_fg))
                    .child(div().flex_1().min_w_0().child(self.find_input.clone()))
                    .when(has_q, |b| {
                        b.child(
                            div()
                                .flex_shrink_0()
                                .px(px(5.5))
                                .py(px(1.5))
                                .rounded(px(5.0))
                                .bg(th.muted)
                                .text_size(px(10.5))
                                .font_family(BUNDLED_MONO_FONT)
                                .text_color(if total == 0 { th.danger } else { th.fg })
                                .child(badge),
                        )
                    })
                    .child(
                        div()
                            .key("term-find-prev")
                            .size(px(22.0))
                            .rounded(px(5.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor(CursorStyle::PointingHand)
                            .hover(move |s| s.bg(th.hover))
                            .active(|s| s.opacity(0.68))
                            .tooltip(tooltip_view(tr(lang, "Previous match", "上一个"), None, th))
                            .on_click(cx.listener(|this, _, _, cx| this.find_prev(cx)))
                            .child(svg_icon("icons/chevron-left.svg", 12.0, th.muted_fg)),
                    )
                    .child(
                        div()
                            .key("term-find-next")
                            .size(px(22.0))
                            .rounded(px(5.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor(CursorStyle::PointingHand)
                            .hover(move |s| s.bg(th.hover))
                            .active(|s| s.opacity(0.68))
                            .tooltip(tooltip_view(tr(lang, "Next match", "下一个"), Some("↵"), th))
                            .on_click(cx.listener(|this, _, _, cx| this.find_next(cx)))
                            .child(svg_icon("icons/chevron-right.svg", 12.0, th.muted_fg)),
                    )
                    .child(
                        div()
                            .key("term-find-close")
                            .size(px(22.0))
                            .rounded(px(5.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor(CursorStyle::PointingHand)
                            .hover(move |s| s.bg(th.hover))
                            .active(|s| s.opacity(0.68))
                            .tooltip(tooltip_view(tr(lang, "Close", "关闭"), Some("Esc"), th))
                            .on_click(cx.listener(|this, _, window, cx| this.close_find(window, cx)))
                            .child(svg_icon("icons/x.svg", 12.0, th.muted_fg)),
                    );
                d.child(
                    div()
                        .absolute()
                        .top(px(10.0))
                        .right(px(14.0))
                        .child(popover_entrance("term-find-anim", bar)),
                )
            })
            .when(show_exit_pill, |d| {
                d.child(
                    div()
                        .key("term-exit-banner")
                        .absolute()
                        .bottom(px(14.0))
                        .left(px(16.0))
                        .px(px(12.0))
                        .py(px(6.0))
                        .rounded(px(9.0))
                        .bg(th.popover)
                        .border_1()
                        .border_color(with_alpha(th.warning, 0.5))
                        .shadow_md()
                        .flex()
                        .items_center()
                        .gap(px(10.0))
                        .child(
                            div()
                                .text_size(px(11.5))
                                .text_color(th.warning)
                                .child(exit_msg),
                        )
                        .child(
                            div()
                                .key("term-reconnect-btn")
                                .px(px(8.0))
                                .py(px(2.5))
                                .rounded(px(6.0))
                                .bg(th.primary)
                                .cursor(CursorStyle::PointingHand)
                                .text_size(px(11.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(th.primary_fg)
                                .on_click(cx.listener(|this, _, _, cx| this.reconnect(cx)))
                                .child(tr(lang, "Reconnect", "重新连接")),
                        ),
                )
            })
    }
}

fn min_contrast(cfg: &KarasConfig) -> f32 {
    if cfg.window.image.is_some() { MIN_CONTRAST_OVER_PICTURE } else { MIN_CONTRAST_RATIO }
}

fn find_placeholder(lang: Lang) -> &'static str {
    tr(lang, "Find in terminal…", "在终端中查找…")
}

fn selection_contains(
    sel: Option<((usize, usize), (usize, usize))>,
    col: usize,
    row: usize,
) -> bool {
    let Some(((sc, sr), (ec, er))) = sel else {
        return false;
    };
    if row < sr || row > er {
        return false;
    }
    if sr == er {
        col >= sc && col <= ec
    } else if row == sr {
        col >= sc
    } else if row == er {
        col <= ec
    } else {
        true
    }
}

/// Returns true when a cell grapheme is a Kitty Graphics Protocol Unicode placeholder (`U+10EEEE`),
/// whose fg/underline colors encode image/placement IDs and must never be painted as text.
pub(crate) fn is_kitty_placeholder_grapheme(text: &str) -> bool {
    text.chars().next() == Some('\u{10EEEE}')
}

/// Case-insensitive substring search across the terminal viewport grid.
/// Returns `(row, start_col, end_col_exclusive)` tuples for Metal GPU cell highlight quads.
pub(crate) fn find_terminal_grid_matches(
    grid: &[Vec<String>],
    query: &str,
) -> Vec<(usize, usize, usize)> {
    let needle = query.trim().to_lowercase();
    if needle.is_empty() {
        return Vec::new();
    }
    let needle_chars: Vec<char> = needle.chars().collect();
    let nlen = needle_chars.len();
    let mut out = Vec::new();
    for (r_idx, row) in grid.iter().enumerate() {
        // Flatten cells into (col_idx, lower_char) pairs so multi-width/empty cells map cleanly.
        let mut flat: Vec<(usize, char)> = Vec::with_capacity(row.len());
        for (c_idx, cell) in row.iter().enumerate() {
            if cell.is_empty() {
                flat.push((c_idx, ' '));
            } else {
                for ch in cell.chars() {
                    for lc in ch.to_lowercase() {
                        flat.push((c_idx, lc));
                    }
                }
            }
        }
        if flat.len() < nlen {
            continue;
        }
        let mut i = 0usize;
        while i + nlen <= flat.len() {
            if (0..nlen).all(|k| flat[i + k].1 == needle_chars[k]) {
                let c0 = flat[i].0;
                let c1 = flat[i + nlen - 1].0 + 1;
                out.push((r_idx, c0, c1));
                i += nlen;
            } else {
                i += 1;
            }
        }
    }
    out
}

/// What pasting `item` types. Copied files go in as their quoted paths, which agents attach: the
/// text that comes with them is no more than their names.
fn pasted_text(item: &ClipboardItem) -> Option<String> {
    let files = item.entries().iter().find_map(|entry| match entry {
        ClipboardEntry::ExternalPaths(files) if !files.paths().is_empty() => Some(files.paths()),
        _ => None,
    });
    let Some(files) = files else { return item.text() };
    let quoted = files.iter().map(|path| quote_path(&path.to_string_lossy()));
    Some(quoted.collect::<Vec<_>>().join(" "))
}

/// The path as a shell reads it, and as agents recognize it in what is pasted.
pub(crate) fn quote_path(path: &str) -> String {
    format!("'{}'", path.replace('\'', r"'\''"))
}

/// Encodes clipboard text for terminal paste, wrapping in bracketed paste markers
/// (`\x1b[200~` .. `\x1b[201~`) and stripping any embedded end marker when mode 2004 is active.
pub(crate) fn encode_paste_bytes(text: &str, bracketed: bool) -> Vec<u8> {
    if !bracketed {
        return text.as_bytes().to_vec();
    }
    let sanitized = text.replace("\x1b[201~", "");
    let mut payload = Vec::with_capacity(sanitized.len() + 12);
    payload.extend_from_slice(b"\x1b[200~");
    payload.extend_from_slice(sanitized.as_bytes());
    payload.extend_from_slice(b"\x1b[201~");
    payload
}

/// Computes inclusive `(start_col, end_col)` word bounds around `col` in a terminal row.
pub(crate) fn word_bounds_in_row(row_cells: &[String], col: usize) -> Option<(usize, usize)> {
    if col >= row_cells.len() {
        return None;
    }
    let is_word = |s: &str| {
        s.chars()
            .next()
            .is_some_and(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '.' | '/' | '~'))
    };
    if !is_word(&row_cells[col]) {
        return Some((col, col));
    }
    let mut s = col;
    while s > 0 && is_word(&row_cells[s - 1]) {
        s -= 1;
    }
    let mut e = col;
    while e + 1 < row_cells.len() && is_word(&row_cells[e + 1]) {
        e += 1;
    }
    Some((s, e))
}

fn is_blank_cell(cell: &str) -> bool {
    cell.is_empty() || cell.chars().all(char::is_whitespace)
}

fn contiguous_token_at(row_cells: &[String], col: usize) -> Option<(String, usize, usize)> {
    if col >= row_cells.len() || is_blank_cell(&row_cells[col]) {
        return None;
    }
    let mut start = col;
    while start > 0 && !is_blank_cell(&row_cells[start - 1]) {
        start -= 1;
    }
    let mut end = col;
    while end + 1 < row_cells.len() && !is_blank_cell(&row_cells[end + 1]) {
        end += 1;
    }
    let mut token = String::new();
    let mut col_byte_start = 0usize;
    let mut col_byte_end = 0usize;
    for (idx, cell) in row_cells.iter().enumerate().take(end + 1).skip(start) {
        let b0 = token.len();
        token.push_str(cell);
        if idx == col {
            col_byte_start = b0;
            col_byte_end = token.len();
        }
    }
    Some((token, col_byte_start, col_byte_end))
}

/// Trims trailing sentence/wrapper punctuation from a URL candidate while preserving balanced
/// parentheses/brackets inside URLs such as Wikipedia links.
fn trim_url_trailing_punctuation(mut url: &str) -> &str {
    loop {
        let Some(last) = url.chars().last() else {
            break;
        };
        let should_trim = match last {
            '.' | ',' | '\'' | '"' | ';' | '>' | '}' | ':' => true,
            ')' => {
                let opens = url.bytes().filter(|&b| b == b'(').count();
                let closes = url.bytes().filter(|&b| b == b')').count();
                closes > opens
            }
            ']' => {
                let opens = url.bytes().filter(|&b| b == b'[').count();
                let closes = url.bytes().filter(|&b| b == b']').count();
                closes > opens
            }
            _ => false,
        };
        if should_trim {
            url = &url[..url.len() - last.len_utf8()];
        } else {
            break;
        }
    }
    url
}

/// Extracts an `https://` or `http://` URL covering `col` in a terminal row, trimming trailing
/// punctuation such as `.`, `,`, `)`, `]`, `'`, and `"`.
pub(crate) fn extract_url_at(row_cells: &[String], col: usize) -> Option<String> {
    let (token, col_b0, col_b1) = contiguous_token_at(row_cells, col)?;
    let mut search_from = 0usize;
    while search_from < token.len() {
        let rest = &token[search_from..];
        let next_https = rest.find("https://").map(|i| (i, 8usize));
        let next_http = rest.find("http://").map(|i| (i, 7usize));
        let Some((rel_idx, scheme_len)) = (match (next_https, next_http) {
            (Some(a), Some(b)) => Some(if a.0 <= b.0 { a } else { b }),
            (Some(a), None) => Some(a),
            (None, Some(b)) => Some(b),
            (None, None) => None,
        }) else {
            break;
        };
        let abs_start = search_from + rel_idx;
        let raw = &token[abs_start..];
        let trimmed = trim_url_trailing_punctuation(raw);
        let abs_end = abs_start + trimmed.len();
        if trimmed.len() > scheme_len && col_b0 < abs_end && col_b1 > abs_start {
            return Some(trimmed.to_string());
        }
        search_from = abs_start + scheme_len;
    }
    None
}

/// Extracts an existing local filesystem path (`/...`, `~/...`, or `file://...`) at `col`,
/// stripping optional `:line[:col]` suffixes and surrounding quotes/brackets.
fn extract_file_link_at(row_cells: &[String], col: usize) -> Option<String> {
    let (token, _, _) = contiguous_token_at(row_cells, col)?;
    let cleaned = token.trim_matches(|c: char| {
        matches!(
            c,
            '"' | '\'' | '(' | ')' | '[' | ']' | '<' | '>' | ',' | ';' | ':'
        )
    });
    if cleaned.is_empty() {
        return None;
    }
    let stripped = cleaned.strip_prefix("file://").unwrap_or(cleaned);
    // Strip trailing `:line` or `:line:col` markers common in compiler/grep diagnostics.
    let mut path_part = stripped;
    for _ in 0..2 {
        if let Some((head, tail)) = path_part.rsplit_once(':')
            && !head.is_empty()
            && !tail.is_empty()
            && tail.bytes().all(|b| b.is_ascii_digit())
        {
            path_part = head;
        } else {
            break;
        }
    }
    let resolved = if let Some(rest) = path_part.strip_prefix("~/") {
        let home = std::env::var("HOME").ok()?;
        format!("{home}/{rest}")
    } else if path_part.starts_with('/') {
        path_part.to_string()
    } else {
        return None;
    };
    std::path::Path::new(&resolved).exists().then_some(resolved)
}

/// Computes `(thumb_y, thumb_height)` inside `[track_top, track_top + track_height]` when
/// scrollback exceeds the visible viewport.
pub(crate) fn compute_scrollbar_thumb(
    track_top: f32,
    track_height: f32,
    sb: Scrollbar,
) -> Option<(f32, f32)> {
    if sb.total <= sb.len || sb.total == 0 || track_height <= 0.0 {
        return None;
    }
    let visible_ratio = (sb.len as f32 / sb.total as f32).clamp(0.0, 1.0);
    let min_thumb = 22.0_f32.min(track_height);
    let thumb_h = (track_height * visible_ratio).clamp(min_thumb, track_height);
    let max_offset = sb.total.saturating_sub(sb.len).max(1) as f32;
    let scroll_frac = (sb.offset as f32 / max_offset).clamp(0.0, 1.0);
    let thumb_y = track_top + scroll_frac * (track_height - thumb_h);
    Some((thumb_y, thumb_h))
}

const BUNDLED_MONO_FONT: &str = "JetBrainsMono Nerd Font Mono";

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

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{Keystroke, Modifiers, WindowAppearance};
    use karas_core::config::{KarasConfig, THEME_PRESETS};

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
    fn wcag_contrast_guards_light_and_dark_traps() {
        let paper_bg = RgbColor {
            r: 0xf7,
            g: 0xf7,
            b: 0xf8,
        };
        let near_white = RgbColor {
            r: 0xf2,
            g: 0xf2,
            b: 0xf5,
        };
        assert!(wcag_contrast(near_white, paper_bg) < 1.2);
        let fixed_light = enforce_contrast(near_white, paper_bg, MIN_CONTRAST_RATIO);
        assert!(
            wcag_contrast(fixed_light, paper_bg) >= MIN_CONTRAST_RATIO,
            "fixed light contrast = {}",
            wcag_contrast(fixed_light, paper_bg)
        );

        let herdr_bg = RgbColor {
            r: 0x14,
            g: 0x14,
            b: 0x16,
        };
        let near_black = RgbColor {
            r: 0x16,
            g: 0x16,
            b: 0x1a,
        };
        assert!(wcag_contrast(near_black, herdr_bg) < 1.1);
        let fixed_dark = enforce_contrast(near_black, herdr_bg, MIN_CONTRAST_RATIO);
        assert!(
            wcag_contrast(fixed_dark, herdr_bg) >= MIN_CONTRAST_RATIO,
            "fixed dark contrast = {}",
            wcag_contrast(fixed_dark, herdr_bg)
        );
    }

    #[test]
    fn box_drawing_and_powerline_preserve_original_colors() {
        assert!(preserves_graphics_color("┌"));
        assert!(preserves_graphics_color("─"));
        assert!(preserves_graphics_color("│"));
        assert!(preserves_graphics_color("\u{e0b0}"));
        assert!(!preserves_graphics_color("A"));
        assert!(!preserves_graphics_color("中"));
    }

    #[test]
    fn all_seven_themes_produce_legible_ansi16_palettes() {
        for preset in THEME_PRESETS {
            let mut cfg = KarasConfig::default();
            cfg.theme = preset.id.to_string();
            cfg.appearance = if preset.light { "light" } else { "dark" }.to_string();
            let th = KarasTheme::resolve(&cfg, WindowAppearance::Dark);
            let bg = hsla_to_rgb(th.canvas_bg);
            let pal = th.terminal_ansi16();
            // Non-black/non-bright-black entries (1..=7, 9..=15) should have clear contrast.
            for idx in [1usize, 2, 3, 4, 5, 6, 7, 9, 10, 11, 12, 13, 14, 15] {
                let c = hex_u32_to_rgb(pal[idx]);
                let ratio = wcag_contrast(c, bg);
                assert!(
                    ratio >= 3.2,
                    "theme {} ANSI-{} (#{:06x}) has low contrast {:.2} on bg {:?}",
                    preset.id,
                    idx,
                    pal[idx],
                    ratio,
                    bg
                );
            }
        }
    }

    #[test]
    fn ghostty_key_encoder_respects_decckm_and_kitty_keyboard_protocol() {
        let mut term = Terminal::new(TerminalOptions {
            cols: 80,
            rows: 24,
            max_scrollback: 1000,
        })
        .unwrap();
        let mut enc = VtKeyEncoder::new().unwrap();

        let up_ks = Keystroke {
            modifiers: Modifiers::default(),
            key: "up".to_string(),
            key_char: None,
        };
        assert_eq!(
            encode_keystroke_ghostty(&mut enc, &term, &up_ks).as_deref(),
            Some(b"\x1b[A".as_slice())
        );

        // Enable DECCKM (application cursor keys): Up arrow must switch to \x1bOA.
        term.vt_write(b"\x1b[?1h");
        assert_eq!(
            encode_keystroke_ghostty(&mut enc, &term, &up_ks).as_deref(),
            Some(b"\x1bOA".as_slice())
        );

        // Ctrl+C encodes to 0x03 in legacy mode.
        let ctrl_c = Keystroke {
            modifiers: Modifiers {
                control: true,
                ..Default::default()
            },
            key: "c".to_string(),
            key_char: None,
        };
        assert_eq!(
            encode_keystroke_ghostty(&mut enc, &term, &ctrl_c).as_deref(),
            Some(b"\x03".as_slice())
        );

        // Push Kitty keyboard protocol disambiguate mode (CSI > 1 u): Ctrl+A -> CSI 97;5u.
        term.vt_write(b"\x1b[>1u");
        let ctrl_a = Keystroke {
            modifiers: Modifiers {
                control: true,
                ..Default::default()
            },
            key: "a".to_string(),
            key_char: None,
        };
        assert_eq!(
            encode_keystroke_ghostty(&mut enc, &term, &ctrl_a).as_deref(),
            Some(b"\x1b[97;5u".as_slice())
        );
    }

    #[test]
    fn ghostty_mouse_encoder_emits_sgr_press_and_release() {
        let mut term = Terminal::new(TerminalOptions {
            cols: 80,
            rows: 24,
            max_scrollback: 1000,
        })
        .unwrap();
        assert!(!term.is_mouse_tracking().unwrap());
        // Enable button-event (1002) + SGR extended coordinates (1006).
        term.vt_write(b"\x1b[?1002h\x1b[?1006h");
        assert!(term.is_mouse_tracking().unwrap());

        let mut enc = VtMouseEncoder::new().unwrap();
        enc.set_options_from_terminal(&term);
        enc.set_size(VtMouseEncoderSize {
            screen_width: 800,
            screen_height: 480,
            cell_width: 10,
            cell_height: 20,
            padding_top: 0,
            padding_bottom: 0,
            padding_right: 0,
            padding_left: 0,
        });

        let mut ev = VtMouseEvent::new().unwrap();
        ev.set_action(VtMouseAction::Press)
            .set_button(Some(VtMouseButton::Left))
            .set_mods(VtMods::empty())
            .set_position(VtMousePos { x: 25.0, y: 45.0 });
        let mut out = Vec::new();
        enc.encode_to_vec(&ev, &mut out).unwrap();
        // Column 3 (25/10 + 1), Row 3 (45/20 + 1), button 0 -> \x1b[<0;3;3M
        assert_eq!(out, b"\x1b[<0;3;3M");
    }

    fn row_cells(s: &str) -> Vec<String> {
        s.chars().map(|c| c.to_string()).collect()
    }

    #[test]
    fn extract_url_at_detects_http_https_and_trims_trailing_punctuation() {
        let cells = row_cells("See (https://example.com/docs/v1), and http://localhost:8080/api.");
        // Click inside the https URL
        let https_col = "See (https://".len();
        assert_eq!(
            extract_url_at(&cells, https_col).as_deref(),
            Some("https://example.com/docs/v1")
        );
        // Click on the leading '(' outside the URL should return None
        assert_eq!(extract_url_at(&cells, 4), None);
        // Click inside the http URL with trailing period
        let http_col = "See (https://example.com/docs/v1), and http://local".len();
        assert_eq!(
            extract_url_at(&cells, http_col).as_deref(),
            Some("http://localhost:8080/api")
        );

        // Quoted & bracketed URLs
        let quoted = row_cells("url=[\"https://karas.dev/guide\"];");
        assert_eq!(
            extract_url_at(&quoted, 10).as_deref(),
            Some("https://karas.dev/guide")
        );

        // Balanced parentheses inside Wikipedia-style URLs are preserved
        let wiki = row_cells("https://en.wikipedia.org/wiki/Rust_(lang).");
        assert_eq!(
            extract_url_at(&wiki, 12).as_deref(),
            Some("https://en.wikipedia.org/wiki/Rust_(lang)")
        );

        // Non-URL text and bare scheme return None
        let plain = row_cells("hello world https://");
        assert_eq!(extract_url_at(&plain, 2), None);
        assert_eq!(extract_url_at(&plain, 14), None);
    }

    #[test]
    fn word_bounds_in_row_selects_contiguous_word_and_paths() {
        let cells = row_cells("cargo test crates/karas-gpui/src/terminal_view.rs --nocapture");
        // Click inside "cargo"
        assert_eq!(word_bounds_in_row(&cells, 2), Some((0, 4)));
        // Click on space returns single cell
        assert_eq!(word_bounds_in_row(&cells, 5), Some((5, 5)));
        // Click inside file path selects the whole contiguous path token
        let path_start = "cargo test ".len();
        let path_end = path_start + "crates/karas-gpui/src/terminal_view.rs".len() - 1;
        assert_eq!(
            word_bounds_in_row(&cells, path_start + 10),
            Some((path_start, path_end))
        );
        // Out-of-bounds returns None
        assert_eq!(word_bounds_in_row(&cells, cells.len()), None);
    }

    #[test]
    fn encode_paste_bytes_wraps_bracketed_mode_and_sanitizes_end_sequence() {
        assert_eq!(encode_paste_bytes("ls -la", false), b"ls -la");
        assert_eq!(
            encode_paste_bytes("ls -la\n", true),
            b"\x1b[200~ls -la\n\x1b[201~"
        );
        assert_eq!(
            encode_paste_bytes("foo\x1b[201~rm -rf /", true),
            b"\x1b[200~foorm -rf /\x1b[201~"
        );
    }

    #[test]
    fn compute_scrollbar_thumb_maps_scrollback_offset_and_clamps() {
        assert_eq!(
            compute_scrollbar_thumb(8.0, 200.0, Scrollbar { total: 24, offset: 0, len: 24 }),
            None
        );
        let (top_y, top_h) = compute_scrollbar_thumb(
            8.0,
            200.0,
            Scrollbar { total: 100, offset: 0, len: 25 },
        )
        .unwrap();
        assert!((top_y - 8.0).abs() < 0.01);
        assert!((top_h - 50.0).abs() < 0.01);

        let (bot_y, bot_h) = compute_scrollbar_thumb(
            8.0,
            200.0,
            Scrollbar { total: 100, offset: 75, len: 25 },
        )
        .unwrap();
        assert!((bot_h - 50.0).abs() < 0.01);
        assert!(((bot_y + bot_h) - 208.0).abs() < 0.01);
    }

    #[test]
    fn find_terminal_grid_matches_finds_case_insensitive_columns() {
        let grid = vec![
            vec!["h", "e", "l", "l", "o", " ", "K", "a", "r", "a", "s"]
                .into_iter()
                .map(String::from)
                .collect(),
            vec!["k", "a", "r", "a", "s", "!", " ", "K", "A", "R", "A", "S"]
                .into_iter()
                .map(String::from)
                .collect(),
        ];
        let m = find_terminal_grid_matches(&grid, "karas");
        assert_eq!(m, vec![(0, 6, 11), (1, 0, 5), (1, 7, 12)]);
        assert!(find_terminal_grid_matches(&grid, "   ").is_empty());
    }

    #[test]
    fn kitty_placeholder_grapheme_is_detected_and_normal_text_preserved() {
        assert!(is_kitty_placeholder_grapheme("\u{10EEEE}"));
        assert!(is_kitty_placeholder_grapheme("\u{10EEEE}\u{0305}\u{030D}"));
        assert!(!is_kitty_placeholder_grapheme("A"));
        assert!(!is_kitty_placeholder_grapheme("中文"));
        assert!(!is_kitty_placeholder_grapheme(""));
    }
}

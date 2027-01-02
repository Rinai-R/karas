//! Production Ghostty (`libghostty-vt 1.0.1`) native GPUI Metal terminal view with:
//! - Direct `herdr-core` Unix-socket framed attach stream (zero Node/xterm/WebView)
//! - Per-theme 16-color ANSI palette + WCAG 3.5:1 luminance contrast guard (preserving box/sprite glyphs)
//! - Full Kitty Graphics Protocol inline images (PNG via `RustPngDecoder`, RGB/RGBA/Gray, z-layers, cropping)
//! - SGR 4:1–4:5 underline styles (Single, Double, Curly/Wavy, Dotted, Dashed) + SGR 58 custom underline color
//! - Official `ghostty_vt::key::Encoder` (Kitty Keyboard Protocol, DECCKM, modifyOtherKeys, F1–F12)
//! - Official `ghostty_vt::mouse::Encoder` (SGR/X10/UTF8 mouse tracking + Shift-bypass selection)
//! - Native macOS CJK/IME input via `EntityInputHandler` + `ElementInputHandler`
//! - Ghostty's own selection and search, so both follow the text and reach into scrollback
//! - Alternate-screen scroll wheel translation, bracketed paste, and exit/scrollback HUD

use std::cell::{Cell as StdCell, RefCell};
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use ghostty_vt::key::{
    Action as VtKeyAction, Encoder as VtKeyEncoder, Event as VtKeyEvent, Key as VtKey,
    Mods as VtMods, OptionAsAlt,
};
use ghostty_vt::kitty::graphics::{
    ImageFormat as KittyImageFormat, PlacementIterator, RustPngDecoder, set_png_decoder,
};
use ghostty_vt::mouse::{
    Action as VtMouseAction, Button as VtMouseButton, Encoder as VtMouseEncoder,
    EncoderSize as VtMouseEncoderSize, Event as VtMouseEvent, Position as VtMousePos,
};
use ghostty_vt::render::{
    CellIterator, CursorVisualStyle, ImageIterator, ImageLayer, ImagePlacement,
    KittyPlacementKind, RenderState, RowIterator,
};
use ghostty_vt::screen::{CellWide, Screen, TrackedGridRef};
use ghostty_vt::search::{Search, Status as SearchStatus};
use ghostty_vt::selection::{FormatOptions, Selection};
use ghostty_vt::selection::gesture::{
    Autoscroll, AutoscrollTickEvent, DragEvent, Geometry, Gesture, PressEvent, ReleaseEvent,
};
use ghostty_vt::style::{Palette, RgbColor, StyleColor, Underline};
use ghostty_vt::terminal::{
    ClipboardLocation, ClipboardWrite, Mode, Point as VtPoint, PointCoordinate, PointSpace,
    ScrollViewport, Scrollbar,
};
use ghostty_vt::{Event as VtEvent, Terminal, TerminalOptions, paste as vt_paste};
use gpui::{
    App, Bounds, ClipboardEntry, ClipboardItem, ContentMask, Context, Corners, CursorStyle, ElementId,
    ElementInputHandler, Entity, EntityInputHandler, FocusHandle, Focusable, Font, FontStyle, FontWeight,
    GlobalElementId, Hitbox, HitboxBehavior, Hsla, KeyDownEvent, Keystroke, LayoutId, Modifiers,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PaintQuad, Pixels, Point,
    RenderImage, ScrollDelta, ScrollEvent, ShapedLine, SharedString, StrikethroughStyle, Style,
    TextRun, UTF16Selection, UnderlineStyle, Window, div, fill, hsla, point, prelude::*, px,
    relative, rgba, size,
};
use image::{Frame, RgbaImage};
use karas_core::herdr::{AttachEvent, AttachSession, HerdrClient};
use karas_core::sessions::message::quote_path;
use karas_core::system::config::KarasConfig;
use karas_core::system::i18n::{Lang, resolve_lang, tr};
use smallvec::SmallVec;

use crate::app::text_menu::{Edit, TextMenu};
use crate::command::{Command, Run};
use crate::content::chat_selection::clear_selection;
use crate::platform::keys;
use crate::terminal::bar_place::BarPlace;
use crate::terminal::terminal_links::{TerminalLink, link_at};
use crate::ui::components::{
    InputCopy, InputEvent, InputPaste, InputSelectAll, KarasTextInput, svg_icon,
};
use crate::ui::copy_button::{Copied, write_text};
use crate::ui::mark::Key;
use crate::ui::motion::{Exit, LEAVE, come_and_go, tooltip_view};
use crate::ui::theme::{KarasTheme, with_alpha};

const MIN_CONTRAST_RATIO: f32 = 3.5;
/// The same over a picture, which is brighter in places than the color reckoned with.
const MIN_CONTRAST_OVER_PICTURE: f32 = 5.0;
const PAD_X: f32 = 10.0;
/// The header above has room of its own.
const PAD_TOP: f32 = 3.0;
const PAD_BOTTOM: f32 = 8.0;
/// Double-clicking selects up to one of these: Ghostty's own, and the marks of Chinese text.
const WORD_ENDS: &[char] = &[
    '\0', ' ', '\t', '\'', '"', '│', '`', '|', ':', ';', ',', '(', ')', '[', ']', '{', '}', '<',
    '>', '$', '，', '。', '：', '；', '、', '！', '？', '（', '）', '「', '」', '《', '》', '“', '”',
];
/// How long searching the scrollback may hold up a frame.
const SEARCH_SLICE: Duration = Duration::from_millis(4);
/// Resizes settle this long before the program hears of them. Every step of a dragged or animated
/// pane edge would otherwise make it repaint, and leave another copy of its screen in scrollback.
/// Has to outlast the end of a pane's spring, whose last few pixels take some 150 ms.
const RESIZE_SETTLE: Duration = Duration::from_millis(160);
/// Longest a half-drawn synchronized update (mode 2026) keeps the previous frame on screen.
const SYNC_HOLD_MAX: Duration = Duration::from_millis(150);
/// Longest the previous frame stays after a resize for the program to draw itself anew.
const REDRAW_HOLD_MAX: Duration = Duration::from_millis(120);
/// How long the grid has to be another viewer's before that is said.
const FOREIGN_SETTLE: Duration = Duration::from_secs(1);
/// How long the core may take to announce a size asked of it. After that the same size is another
/// viewer's: the core leaves out sizes that change nothing or were overtaken.
const ANSWER_MAX: Duration = Duration::from_secs(30);
/// What the line that says so takes at the bottom.
const SIZE_NOTE_HEIGHT: f32 = 42.0;
/// Pictures a terminal holds, as raw pixels. omp keeps the last 8, of up to 1568x1568 each.
const PICTURE_LIMIT: usize = 128 * 1024 * 1024;
/// How many sessions that aren't on screen keep their terminal, and the pictures in all of them.
const KEPT_SESSIONS: usize = 16;
const KEPT_PICTURES: usize = 256 * 1024 * 1024;
/// How long what those sessions print may hold up a frame.
const LISTEN_SLICE: Duration = Duration::from_millis(4);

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

/// A session that was on screen before. The core sends a picture once, when the program draws it,
/// so its terminal goes on listening. That way it also hears when an id gets another picture.
struct Kept {
    pane_id: String,
    terminal: Terminal,
    /// Only watches: the size is another's.
    stream: AttachSession,
    cols: u16,
    rows: u16,
    /// The size of its pictures, and the state of the storage it was reckoned for.
    pictures: (u64, usize),
}

impl Kept {
    /// Feeds what arrived to the emulator until `end`. False once the session is over.
    fn listen(&mut self, end: Instant, cell: (u32, u32)) -> bool {
        for event in self.stream.try_events() {
            match event {
                AttachEvent::Data(bytes) => self.terminal.vt_write(&bytes),
                AttachEvent::Resize(cols, rows) => {
                    if cols > 0 && rows > 0 {
                        (self.cols, self.rows) = (cols, rows);
                        let _ = self.terminal.resize(cols, rows, cell.0, cell.1);
                    }
                }
                AttachEvent::Closed => return false,
            }
            // Whoever has it on screen answers the program.
            self.terminal.events().for_each(drop);
            if Instant::now() >= end {
                break;
            }
        }
        true
    }

    fn picture_bytes(&mut self) -> usize {
        let Ok(storage) = self.terminal.kitty_graphics() else { return 0 };
        let generation = storage.generation().unwrap_or(0);
        if generation != self.pictures.0 {
            let mut sizes = HashMap::new();
            if let Ok(mut places) = PlacementIterator::new()
                && let Ok(mut places) = places.update(&storage)
            {
                while let Some(place) = places.next() {
                    if let Ok(id) = place.image_id()
                        && let Some(image) = storage.image(id)
                    {
                        sizes.insert(id, image.data().map_or(0, <[u8]>::len));
                    }
                }
            }
            self.pictures = (generation, sizes.values().sum());
        }
        self.pictures.1
    }
}

/// A mouse button that went down on the terminal and is still held.
struct Press {
    button: MouseButton,
    /// The program was told, so it hears of the rest too. Otherwise the press selects text.
    reported: bool,
    /// The row it went down on, from the start of the scrollback.
    row: Option<u32>,
}

/// What the user selected with the mouse, once the button is up.
struct Picked {
    /// As it was then. A program that redraws its screen puts something else there.
    text: String,
    /// The cell the mouse was let go on.
    at: TrackedGridRef,
    went_down: bool,
}

pub struct GhosttyTerminalView {
    herdr: Option<HerdrClient>,
    pane_id: Option<String>,
    /// Where the session's relative paths start, `None` if its files are on another machine.
    folder: Option<String>,
    stream: Option<AttachSession>,
    terminal: Terminal,
    /// The last one shown comes last.
    kept: Vec<Kept>,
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
    /// The grid the program draws for, as the core last announced it.
    cols: u16,
    rows: u16,
    /// The size last asked of the core.
    asked: (u16, u16),
    /// The announced grid is the one asked for, not another client's.
    grid_is_ours: bool,
    /// The sizes asked of the core and not announced yet, the oldest first.
    unanswered: Vec<(Instant, (u16, u16))>,
    /// Since when the announced grid is another client's, and not an older one of ours either.
    foreign_since: Option<Instant>,
    /// The other client's grid, while the line about it is shown.
    size_note: Option<(u16, u16)>,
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
    gesture: Gesture,
    press: Option<Press>,
    picked: Option<Picked>,
    /// Where the bar for what is picked goes, as of the last frame. `None` while that is scrolled away.
    bar_place: Rc<RefCell<Option<BarPlace>>>,
    /// Where the mouse last was while a button was held.
    pointer: Point<Pixels>,
    /// The mouse is over the terminal, with nothing in between.
    hovered: bool,
    /// A link is underlined because ⌘ is held over it.
    link_shown: bool,
    /// The last thing the program was told of the mouse.
    mouse_told: Vec<u8>,
    scroll_accum: f32,
    scrolled_up_lines: isize,
    scrollbar_state: Option<Scrollbar>,
    started_at: Instant,
    connected: bool,
    session_exited: bool,
    status_line: Option<String>,
    ime_preedit: String,
    /// Set while the find bar is open.
    search: Option<Search>,
    find_input: Entity<KarasTextInput>,
    /// Which match is shown and how many there are, once something is searched for.
    find_bar: Exit<Option<(usize, usize)>>,
    /// By how many lines the screen is scrolled up.
    scroll_badge: Exit<isize>,
    lang: Lang,
    _pump_task: gpui::Task<()>,
}

/// Whether the announced size is one we asked for, which also settles all we asked before it.
fn answer(unanswered: &mut Vec<(Instant, (u16, u16))>, announced: (u16, u16)) -> bool {
    unanswered.retain(|(asked_at, _)| asked_at.elapsed() < ANSWER_MAX);
    let at = unanswered.iter().position(|(_, size)| *size == announced);
    at.is_some_and(|at| unanswered.drain(..=at).next().is_some())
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
        let terminal = Self::new_terminal(cols, rows, (1, 1), theme);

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
                    let news = view.drain_stream(cx);
                    view.listen_to_kept();
                    let note = view.foreign_size();
                    let noted = std::mem::replace(&mut view.size_note, note) != note;
                    if view.autoscroll() | view.search_on() | news | noted {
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
            InputEvent::Changed(_) => this.start_search(cx),
            InputEvent::Submitted(_) => {
                this.find_next(cx);
            }
            _ => {}
        })
        .detach();

        Self {
            herdr,
            pane_id: None,
            folder: None,
            stream: None,
            terminal,
            kept: Vec::new(),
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
            cols,
            rows,
            asked: (cols, rows),
            grid_is_ours: true,
            unanswered: Vec::new(),
            foreign_since: None,
            size_note: None,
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
            gesture: Gesture::new().expect("ghostty selection Gesture::new"),
            press: None,
            picked: None,
            bar_place: Rc::default(),
            pointer: Point::default(),
            hovered: false,
            link_shown: false,
            mouse_told: Vec::new(),
            scroll_accum: 0.0,
            scrolled_up_lines: 0,
            scrollbar_state: None,
            started_at: Instant::now(),
            connected: false,
            session_exited: false,
            status_line: None,
            ime_preedit: String::new(),
            search: None,
            find_input,
            find_bar: Exit::default(),
            scroll_badge: Exit::default(),
            lang,
            _pump_task: pump_task,
        }
    }

    /// The rows shown, without the blanks at their ends.
    #[cfg(test)]
    pub fn screen(&self) -> Vec<String> {
        let text = |row: &Vec<CachedCell>| row.iter().map(|cell| cell.text.as_str()).collect::<String>();
        self.frame.rows.iter().map(|row| text(row).trim_end().to_string()).collect()
    }

    /// The pictures shown: the id, the column and the row of each part.
    #[cfg(test)]
    pub fn pictures(&self) -> Vec<(u32, i32, i32)> {
        let frame = &self.frame;
        let shown = [&frame.below_bg, &frame.below_text, &frame.above_text].into_iter().flatten();
        let place = |image: &ResolvedKittyImage| {
            let at = &image.placement;
            (at.image_id, at.viewport_col as i32, at.viewport_row as i32)
        };
        shown.map(place).collect()
    }

    /// The size that is said to be another's.
    #[cfg(test)]
    pub fn size_noted(&self) -> Option<(u16, u16)> {
        self.size_note
    }

    /// The middle of a cell, in the window.
    #[cfg(test)]
    pub fn cell_center(&self, col: usize, row: usize) -> Point<Pixels> {
        let at = |n: usize, size: f32| px((n as f32 + 0.5) * size);
        self.last_bounds.unwrap().origin + point(at(col, self.cell_w), at(row, self.cell_h))
    }

    pub fn open_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.search.is_none() {
            self.find_input.update(cx, |i, cx| i.clear(cx));
            self.search = Search::new(&self.terminal).ok();
        }
        let fh = self.find_input.read(cx).focus_handle(cx);
        window.focus(&fh, cx);
        cx.notify();
    }

    pub fn close_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.search.take().is_some() {
            window.focus(&self.focus_handle, cx);
            cx.notify();
        }
    }

    pub fn is_find_open(&self) -> bool {
        self.search.is_some()
    }

    /// Searches for what the find bar says, from the start.
    fn start_search(&mut self, cx: &mut Context<Self>) {
        if self.search.is_none() {
            return;
        }
        let query = self.find_input.read(cx).text().to_string();
        self.search = Search::new(&self.terminal).ok();
        if let Some(search) = &mut self.search {
            let _ = search.set_needle(&self.terminal, (!query.is_empty()).then_some(&query));
        }
        self.search_on();
        cx.notify();
    }

    /// Goes on searching for a moment. True when there is more to show.
    fn search_on(&mut self) -> bool {
        let Some(search) = &mut self.search else { return false };
        if !matches!(search.needle(), Ok(Some(_))) {
            return false;
        }
        let found = |search: &Search| (search.total_matches().ok(), search.selected_index().ok());
        let before = found(search);
        let start = Instant::now();
        let _ = search.feed(&self.terminal);
        while start.elapsed() < SEARCH_SLICE {
            match search.tick() {
                Ok(SearchStatus::Running) => {}
                Ok(SearchStatus::FeedRequired) if search.feed(&self.terminal).is_ok() => {}
                _ => break,
            }
        }
        // The newest is shown first, which is the closest to where one was reading.
        if matches!(search.selected_index(), Ok(None)) && search.total_matches().unwrap_or(0) > 0 {
            let _ = search.select_next(&self.terminal);
        }
        let news = found(search) != before;
        if news {
            self.refresh_scrollbar_state();
        }
        news
    }

    /// Goes to the next older match.
    pub fn find_next(&mut self, cx: &mut Context<Self>) {
        if let Some(search) = &mut self.search {
            let _ = search.select_next(&self.terminal);
            self.refresh_scrollbar_state();
            cx.notify();
        }
    }

    pub fn find_prev(&mut self, cx: &mut Context<Self>) {
        if let Some(search) = &mut self.search {
            let _ = search.select_prev(&self.terminal);
            self.refresh_scrollbar_state();
            cx.notify();
        }
    }

    /// The matches on screen: row, columns, and whether it is the one gone to.
    fn matches_shown(&mut self) -> Vec<(usize, Range<usize>, bool)> {
        let Some(search) = &mut self.search else { return Vec::new() };
        // What was found before the terminal last changed may be gone.
        let _ = search.feed(&self.terminal);
        let terminal = &self.terminal;
        let current = search.selected_match(terminal).ok().flatten();
        let mut shown = Vec::new();
        for found in search.viewport_matches(terminal).unwrap_or_default() {
            let (start, end) = (found.start(), found.end());
            let place = |at| terminal.point_from_grid_ref(at, PointSpace::Viewport).ok().flatten();
            let (Some(from), Some(to)) = (place(&start), place(&end)) else { continue };
            let is_current =
                current.as_ref().is_some_and(|c| c.equals(terminal, &found).unwrap_or(false));
            let wide = end.cell().and_then(|cell| cell.wide()) == Ok(CellWide::Wide);
            for y in from.y..=to.y.min(u32::from(self.rows)) {
                let first = if y == from.y { from.x as usize } else { 0 };
                let last = if y == to.y { to.x as usize + usize::from(wide) } else { self.cols as usize - 1 };
                shown.push((y as usize, first..last + 1, is_current));
            }
        }
        shown
    }

    fn new_terminal(cols: u16, rows: u16, cell: (u32, u32), theme: KarasTheme) -> Terminal {
        let mut terminal = Terminal::new(TerminalOptions {
            cols,
            rows,
            max_scrollback: 10_000_000,
        })
        .expect("libghostty-vt Terminal::new");
        // Pictures have no size without the cell's.
        let _ = terminal.resize(cols, rows, cell.0, cell.1);
        let _ = terminal.set_kitty_image_storage_limit(PICTURE_LIMIT as u64);
        let _ = terminal.set_kitty_image_from_file_allowed(true);
        let _ = terminal.set_kitty_image_from_shared_mem_allowed(true);
        Self::apply_terminal_palette(&mut terminal, theme);
        terminal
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
        Self::apply_terminal_palette(&mut self.terminal, theme);
        cx.notify();
    }

    pub fn set_herdr(&mut self, herdr: Option<HerdrClient>) {
        // Another core has other sessions at the same addresses.
        self.kept.clear();
        self.herdr = herdr;
    }

    /// Shows `pane_id`'s terminal, whose session is in `folder`; `None` lets go of it, which gives
    /// the size back to whichever other client has it open.
    pub fn attach_pane(&mut self, pane_id: Option<&str>, folder: Option<&str>, cx: &mut Context<Self>) {
        self.folder = folder.map(str::to_string);
        let pane_id = pane_id.filter(|s| !s.is_empty());
        let same = self.pane_id.as_deref() == pane_id;
        if same && (pane_id.is_none() || self.attach_when_fit || self.stream.is_some()) {
            return;
        }
        self.gesture.reset(&self.terminal);
        let searched = self.search.take().is_some();
        self.put_away();
        self.pane_id = pane_id.map(str::to_string);
        let before = self.kept.iter().position(|kept| Some(kept.pane_id.as_str()) == pane_id);
        if let Some(kept) = before.map(|at| self.kept.remove(at)) {
            (self.cols, self.rows) = (kept.cols, kept.rows);
            self.terminal = kept.terminal;
            self.stream = Some(kept.stream);
            Self::apply_terminal_palette(&mut self.terminal, self.theme);
        }
        if searched {
            self.search = Search::new(&self.terminal).ok();
        }
        // What it knows is of the other terminal.
        self.render_state = RenderState::new().expect("ghostty RenderState::new");
        self.press = None;
        self.picked = None;
        self.scrolled_up_lines = 0;
        self.scrollbar_state = None;
        self.session_exited = false;
        self.ime_preedit.clear();
        self.start_search(cx);
        self.connected = false;
        self.status_line = None;
        self.was_focused = false;
        self.held_since = None;
        self.held_output = false;
        self.drawn = false;
        self.resized = None;
        self.foreign_since = None;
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

    /// Makes room for another session's terminal, and keeps this one's if it can go on listening.
    fn put_away(&mut self) {
        let empty = Self::new_terminal(self.cols, self.rows, self.vt_cell(), self.theme);
        let mut terminal = std::mem::replace(&mut self.terminal, empty);
        let (Some(pane_id), Some(mut stream)) = (self.pane_id.take(), self.stream.take()) else {
            return;
        };
        if stream.watch() {
            let _ = terminal.set_selection(None);
            terminal.scroll_viewport(ScrollViewport::Bottom);
            let (cols, rows) = (self.cols, self.rows);
            self.kept.push(Kept { pane_id, terminal, stream, cols, rows, pictures: (0, 0) });
        }
    }

    fn listen_to_kept(&mut self) {
        if self.kept.is_empty() {
            return;
        }
        ensure_png_decoder();
        let (end, cell) = (Instant::now() + LISTEN_SLICE, self.vt_cell());
        self.kept.retain_mut(|kept| kept.listen(end, cell));
        let mut pictures: usize = self.kept.iter_mut().map(Kept::picture_bytes).sum();
        while self.kept.len() > KEPT_SESSIONS || pictures > KEPT_PICTURES {
            pictures -= self.kept.remove(0).pictures.1;
        }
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
        let attached = match self.stream.take() {
            Some(mut watching) => watching.take_over(cols, rows).map(|()| watching),
            None => AttachSession::attach(client.socket(), &id, cols, rows, 4096),
        };
        match attached {
            Ok(stream) => {
                self.asked = (cols, rows);
                self.unanswered = vec![(Instant::now(), self.asked)];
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
        self.stream = None;
        let (target, folder) = (self.pane_id.take(), self.folder.take());
        self.attach_pane(target.as_deref(), folder.as_deref(), cx);
    }

    fn refresh_scrollbar_state(&mut self) {
        if let Ok(sb) = self.terminal.scrollbar() {
            self.scrollbar_state = Some(sb);
            let dist_from_bottom = sb.total.saturating_sub(sb.offset.saturating_add(sb.len));
            self.scrolled_up_lines = dist_from_bottom as isize;
        }
    }

    /// Feeds what arrived to the emulator. True when the screen should be painted again.
    fn drain_stream(&mut self, cx: &mut Context<Self>) -> bool {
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
                        let ours = answer(&mut self.unanswered, (cols, rows)) || self.grid_is_ours;
                        self.foreign_since =
                            (!ours).then(|| self.foreign_since.unwrap_or_else(Instant::now));
                        if (cols, rows) == (self.cols, self.rows) {
                            self.tell_size();
                        }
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
                        (VtEvent::ClipboardWrite(write), _) => {
                            if let Some(text) = written_text(write) {
                                cx.write_to_clipboard(ClipboardItem::new_string(text));
                            }
                        }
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
        let (cell_w, cell_h) = self.vt_cell();
        let _ = self.terminal.resize(cols, rows, cell_w, cell_h);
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
            self.unanswered.push((Instant::now(), self.asked));
            if self.asked == (self.cols, self.rows) {
                // Nothing changes, so the core won't announce it.
                self.foreign_since = None;
            }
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

    /// The grid of another client, once it has been that for a moment.
    fn foreign_size(&self) -> Option<(u16, u16)> {
        let lasts = self.foreign_since.is_some_and(|t| t.elapsed() >= FOREIGN_SETTLE);
        (lasts && self.stream.is_some()).then_some((self.cols, self.rows))
    }

    /// Comes to the terminal, also where the user already is: the core gives the size to whoever
    /// said so last.
    fn take_size(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus_handle, cx);
        self.was_focused = false;
        cx.notify();
    }

    /// Has the last word on the size with programs that take it from the terminal rather than the
    /// system (mode 2048). herdr-core up to 0.1.23 passes such reports on from every window that
    /// has the session open, also from one whose size the program doesn't have.
    fn tell_size(&self) {
        if let Some(stream) = &self.stream
            && self.grid_is_ours
            && self.terminal.mode(Mode::IN_BAND_RESIZE).unwrap_or(false)
        {
            let ((w, h), cols, rows) = (self.vt_cell(), u32::from(self.cols), u32::from(self.rows));
            let report = format!("\x1b[48;{rows};{cols};{};{}t", rows * h, cols * w);
            stream.write_automatic(report.as_bytes());
        }
    }

    /// Tells the core when the user comes to this terminal or leaves it, so the program follows
    /// the size of the client in use.
    fn sync_focus(&mut self, focused: bool) {
        if let Some(stream) = &self.stream
            && focused != self.was_focused
        {
            stream.focus(focused);
            self.was_focused = focused;
            if focused {
                self.tell_size();
            }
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
        let ((x, y), (cell_width, cell_height)) = (self.vt_position(position), self.vt_cell());
        self.mouse_encoder.set_options_from_terminal(&self.terminal);
        self.mouse_encoder.set_size(VtMouseEncoderSize {
            screen_width: u32::from(self.cols) * cell_width,
            screen_height: u32::from(self.rows) * cell_height,
            cell_width,
            cell_height,
            padding_top: 0,
            padding_bottom: 0,
            padding_right: 0,
            padding_left: 0,
        });
        self.mouse_encoder.set_any_button_pressed(self.press.is_some());

        if let Ok(mut ev) = VtMouseEvent::new() {
            ev.set_action(action)
                .set_button(button)
                .set_mods(gpui_mods_to_vt(mods))
                .set_position(VtMousePos { x: x.max(0.0), y: y.max(0.0) });
            let mut buf = Vec::with_capacity(32);
            let _ = self.mouse_encoder.encode_to_vec(&ev, &mut buf);
            // The mouse moves many times within a cell, which would all say the same.
            if buf.is_empty() || (action == VtMouseAction::Motion && buf == self.mouse_told) {
                return;
            }
            self.send_bytes(&buf);
            self.mouse_told = buf;
        }
    }

    /// The size of a cell as Ghostty is told, which only takes whole pixels.
    fn vt_cell(&self) -> (u32, u32) {
        (self.cell_w.round().max(1.0) as u32, self.cell_h.round().max(1.0) as u32)
    }

    /// Where a point of the window is on a grid of such cells. With its place in pixels instead,
    /// the difference to the real width would add up to several columns at the right.
    fn vt_position(&self, position: Point<Pixels>) -> (f32, f32) {
        let Some(bounds) = self.last_bounds else { return (0.0, 0.0) };
        let (w, h) = self.vt_cell();
        (
            f32::from(position.x - bounds.left()) / self.cell_w * w as f32,
            f32::from(position.y - bounds.top()) / self.cell_h * h as f32,
        )
    }

    pub fn selected_text(&self) -> Option<String> {
        if self.terminal.selection().ok()?.is_some()
            && let Some(picked) = &self.picked
        {
            return Some(picked.text.clone());
        }
        self.text_of(FormatOptions::new())
    }

    /// Without colors, a line that was wrapped in one piece, and no blanks at the ends of lines.
    fn text_of(&self, options: FormatOptions) -> Option<String> {
        let options = options.with_unwrap(true).with_trim(true);
        let text = self.terminal.format_selection_alloc(options).ok()??;
        Some(String::from_utf8_lossy(&text).into_owned()).filter(|text| !text.is_empty())
    }

    /// What is on screen, scrolled as it is.
    pub fn screen_text(&self) -> Option<String> {
        let corner = |x, y| self.terminal.grid_ref(VtPoint::Viewport(PointCoordinate { x, y })).ok();
        let last = corner(self.cols.saturating_sub(1), self.rows.saturating_sub(1).into())?;
        let all = Selection::new(corner(0, 0)?, last, false);
        self.text_of(FormatOptions::new().with_selection(&all))
    }

    /// Something is selected with the mouse that there is more to do with than copying it.
    pub fn has_picked(&self) -> bool {
        self.picked.is_some() && matches!(self.terminal.selection(), Ok(Some(_)))
    }

    pub fn bar_place(&self) -> Rc<RefCell<Option<BarPlace>>> {
        self.bar_place.clone()
    }

    pub fn clear_selection(&mut self) {
        let _ = self.terminal.set_selection(None);
        self.picked = None;
    }

    /// Notes what was just selected, unless that is nothing but blanks.
    fn pick(&self, at: Point<Pixels>, pressed: Option<u32>) -> Option<Picked> {
        let text = self.selected_text().filter(|text| !text.trim().is_empty())?;
        let went_down = pressed.is_some() && self.row_at(at) > pressed;
        let at = self.terminal.track_grid_ref(VtPoint::Viewport(self.cell_at_point(at))).ok()?;
        Some(Picked { text, at, went_down })
    }

    /// The row under a point, from the start of the scrollback.
    fn row_at(&self, at: Point<Pixels>) -> Option<u32> {
        let cell = self.terminal.grid_ref(VtPoint::Viewport(self.cell_at_point(at))).ok()?;
        Some(self.terminal.point_from_grid_ref(&cell, PointSpace::Screen).ok()??.y)
    }

    /// Where the bar for what is picked goes in `view`, whose first row is at `origin`.
    fn place_bar(
        &self,
        selected: Option<Range<usize>>,
        rows: &[Vec<CachedCell>],
        origin: Point<Pixels>,
        view: Bounds<Pixels>,
    ) -> Option<BarPlace> {
        let (picked, selected) = (self.picked.as_ref()?, selected?);
        let at = picked.at.point(PointSpace::Viewport).ok()??;
        let (col, row) = (at.x as f32, at.y as usize);
        let end = |row: &Vec<CachedCell>| {
            let last = row.iter().rposition(|cell| !cell.text.trim().is_empty());
            let wide = last.is_some_and(|last| row[last].wide == CellWide::Wide);
            origin.x + px((last.map_or(0, |last| last + 1) + usize::from(wide)) as f32 * self.cell_w)
        };
        (row < rows.len()).then(|| BarPlace {
            view,
            top: origin.y,
            row_h: self.cell_h,
            at: (origin.x + px((col + 0.5) * self.cell_w), row),
            went_down: picked.went_down,
            selected,
            ends: rows.iter().map(end).collect(),
        })
    }

    /// The cell under a point, or the closest one.
    fn cell_at_point(&self, pos: Point<Pixels>) -> PointCoordinate {
        let Some(bounds) = self.last_bounds else { return PointCoordinate { x: 0, y: 0 } };
        let at = |distance: Pixels, size: f32, count: u16| {
            ((f32::from(distance).max(0.0) / size) as u16).min(count.saturating_sub(1))
        };
        PointCoordinate {
            x: at(pos.x - bounds.left(), self.cell_w, self.cols),
            y: at(pos.y - bounds.top(), self.cell_h, self.rows).into(),
        }
    }

    fn link_at(&self, position: Point<Pixels>) -> Option<TerminalLink> {
        let (x, y) = self.vt_position(position);
        let (w, h) = self.vt_cell();
        let on_grid = (0.0..(u32::from(self.cols) * w) as f32).contains(&x)
            && (0.0..(u32::from(self.rows) * h) as f32).contains(&y);
        let at = on_grid.then(|| self.cell_at_point(position))?;
        link_at(&self.terminal, at.x.into(), at.y as usize, self.folder.as_deref())
    }

    fn on_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus_handle, cx);
        self.tell_size();
        // With ⌘ either button opens what is under it, also in programs that take the mouse.
        if keys::is_held(&event.modifiers)
            && matches!(event.button, MouseButton::Left | MouseButton::Right)
            && let Some(link) = self.link_at(event.position)
        {
            link.open();
            cx.stop_propagation();
            return;
        }

        let reported = self.is_mouse_reporting(&event.modifiers);
        // A program that takes the mouse clears the selection with every click it gets. So if there
        // is one the user made it past the program, with shift or ⌘A, and this is about that.
        let selected = self.selected_text().is_some();
        if event.button == MouseButton::Right && (selected || !reported) {
            let view = cx.entity();
            let run = move |edit, _: &mut Window, cx: &mut App| {
                view.update(cx, |view, cx| match edit {
                    Edit::Copy => view.copy(cx),
                    _ => {
                        view.paste(cx);
                        None
                    }
                })
            };
            let quote = if selected { Edit::Quote } else { Edit::QuoteScreen };
            let edits =
                vec![(Edit::Copy, selected), (Edit::Paste, true), (quote, true), (Edit::SideChat, selected)];
            TextMenu::open(event.position, edits, run, window, cx);
            cx.stop_propagation();
            return;
        }
        if !reported && event.button != MouseButton::Left {
            return;
        }
        let row = self.row_at(event.position);
        self.press = Some(Press { button: event.button, reported, row });
        self.picked = None;
        self.pointer = event.position;
        if reported {
            self.clear_selection();
            self.encode_and_send_mouse(
                VtMouseAction::Press,
                gpui_button_to_vt(event.button),
                event.position,
                &event.modifiers,
            );
        } else {
            // One thing is selected at a time, here or in the conversation beside it.
            clear_selection();
            if self.start_selection(event).is_none() {
                self.clear_selection();
            }
        }
        cx.notify();
    }

    /// Selects a word or a line on the second and third click. The first only marks where a drag
    /// starts.
    fn start_selection(&mut self, event: &MouseDownEvent) -> Option<()> {
        if event.click_count == 1 {
            self.gesture.reset(&self.terminal);
        }
        let (x, y) = self.vt_position(event.position);
        let at = self.terminal.grid_ref(VtPoint::Viewport(self.cell_at_point(event.position))).ok()?;
        let mut press = PressEvent::new().ok()?;
        press.set_position(x.into(), y.into()).ok()?;
        press.set_time(self.started_at.elapsed()).ok()?;
        // macOS has already told which clicks belong together.
        press.set_repeat_interval(Duration::from_secs(60)).ok()?;
        press.set_repeat_distance(f64::from(self.cell_w * 2.0)).ok()?;
        press.set_word_boundary_codepoints(WORD_ENDS).ok()?;
        let selected = press.apply(&mut self.gesture, &self.terminal, at).ok()??;
        self.terminal.set_selection(Some(&selected)).ok().map(|_| ())
    }

    fn drag_geometry(&self) -> Geometry {
        let (cell_width, cell_height) = self.vt_cell();
        Geometry {
            columns: self.cols.into(),
            cell_width,
            padding_left: 0,
            screen_height: u32::from(self.rows) * cell_height,
        }
    }

    fn drag_selection(&mut self) -> Option<()> {
        let (x, y) = self.vt_position(self.pointer);
        let geometry = self.drag_geometry();
        let at = self.terminal.grid_ref(VtPoint::Viewport(self.cell_at_point(self.pointer))).ok()?;
        let mut drag = DragEvent::new().ok()?;
        drag.set_position(x.into(), y.into()).ok()?;
        drag.set_word_boundary_codepoints(WORD_ENDS).ok()?;
        let selected = drag.apply(&mut self.gesture, &self.terminal, at, geometry).ok()?;
        self.terminal.set_selection(selected.as_ref()).ok().map(|_| ())
    }

    /// Scrolls on while text is selected past the top or the bottom.
    fn autoscroll(&mut self) -> bool {
        if !self.press.as_ref().is_some_and(|press| !press.reported) {
            return false;
        }
        let lines = match self.gesture.autoscroll(&self.terminal) {
            Ok(Autoscroll::Up) => -1,
            Ok(Autoscroll::Down) => 1,
            _ => return false,
        };
        self.terminal.scroll_viewport(ScrollViewport::Delta(lines));
        self.refresh_scrollbar_state();
        let (x, y) = self.vt_position(self.pointer);
        let (geometry, at) = (self.drag_geometry(), self.cell_at_point(self.pointer));
        let selected = AutoscrollTickEvent::new().and_then(|mut tick| {
            tick.set_position(x.into(), y.into())?;
            tick.set_word_boundary_codepoints(WORD_ENDS)?;
            tick.apply(&mut self.gesture, &self.terminal, at, geometry)
        });
        if let Ok(Some(selected)) = selected {
            let _ = self.terminal.set_selection(Some(&selected));
        }
        true
    }

    /// Hears of the mouse all over the window, so a drag may leave the terminal.
    fn on_mouse_move(&mut self, event: &MouseMoveEvent, hovered: bool, cx: &mut Context<Self>) {
        self.hovered = hovered;
        if self.link_shown || (hovered && keys::is_held(&event.modifiers)) {
            cx.notify();
        }
        match &self.press {
            // Let go where the window didn't hear of it.
            Some(press) if event.pressed_button != Some(press.button) => {
                let button = press.button;
                self.let_go(button, event.position, &event.modifiers, cx);
            }
            Some(press) if press.reported => {
                let button = gpui_button_to_vt(press.button);
                self.encode_and_send_mouse(VtMouseAction::Motion, button, event.position, &event.modifiers);
            }
            Some(_) => {
                self.pointer = event.position;
                self.drag_selection();
                cx.notify();
            }
            None if hovered && self.is_mouse_reporting(&event.modifiers) => {
                self.encode_and_send_mouse(VtMouseAction::Motion, None, event.position, &event.modifiers);
            }
            None => {}
        }
    }

    fn let_go(&mut self, button: MouseButton, at: Point<Pixels>, mods: &Modifiers, cx: &mut Context<Self>) {
        let Some(press) = self.press.take_if(|press| press.button == button) else { return };
        if press.reported {
            self.encode_and_send_mouse(VtMouseAction::Release, gpui_button_to_vt(button), at, mods);
        } else if let Ok(mut release) = ReleaseEvent::new() {
            let cell = self.terminal.grid_ref(VtPoint::Viewport(self.cell_at_point(at))).ok();
            let _ = release.apply(&mut self.gesture, &self.terminal, cell);
            self.picked = self.pick(at, press.row);
        }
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

    /// Copies what is selected, if anything is, and tells whether that worked. It stays selected:
    /// tools that offer things to do with a selection copy it to see what it is.
    fn copy(&self, cx: &App) -> Option<Copied> {
        self.selected_text().map(|text| write_text(&text, cx))
    }

    fn select_all(&mut self, cx: &mut Context<Self>) -> bool {
        self.picked = None;
        let all = self.terminal.select_all().ok().flatten();
        let _ = self.terminal.set_selection(all.as_ref());
        cx.notify();
        true
    }

    fn paste(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(text) = cx.read_from_clipboard().and_then(|item| pasted_text(&item)) else {
            return false;
        };
        self.terminal.scroll_viewport(ScrollViewport::Bottom);
        self.scrolled_up_lines = 0;
        self.clear_selection();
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

    fn on_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // Keys pressed in the find bar pass by here too.
        if !self.focus_handle.is_focused(window) {
            return;
        }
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
        // The app jumps to a session with it.
        if keys::is_held_alone(&ks.modifiers) && matches!(ks.key.as_bytes(), [b'1'..=b'9']) {
            return;
        }
        if keys::is_held_in_terminal(&ks.modifiers) {
            let done = match ks.key.to_ascii_lowercase().as_str() {
                "c" => self.copy(cx).is_some(),
                "v" => self.paste(cx),
                "a" => self.select_all(cx),
                _ => return,
            };
            if done {
                cx.stop_propagation();
                return;
            }
        }

        // It puts away the bar, as in a conversation. The program would take it to stop.
        if ks.key == "escape"
            && !ks.modifiers.modified()
            && self.has_picked()
            && self.bar_place.borrow().is_some()
        {
            self.clear_selection();
            cx.stop_propagation();
            cx.notify();
            return;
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
        self.clear_selection();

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
            self.clear_selection();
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
    /// Where the link under the mouse goes, if its text needn't say so.
    link_target: Option<(PaintQuad, Point<Pixels>, ShapedLine)>,
    over_link: bool,
    hitbox: Hitbox,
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
        let (base_size, line_h_mult, font_weight, theme, ime_preedit) = {
            let v = self.view.read(cx);
            (
                v.font_size,
                v.line_height,
                v.font_weight,
                v.theme,
                v.ime_preedit.clone(),
            )
        };

        let mut base_style = window.text_style();
        base_style.font_family = theme.fonts.mono.into();
        base_style.font_weight = FontWeight(font_weight);
        let base_font = base_style.font();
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
        let m_w = measure_char("M", &base_font, base_size, window);
        let mut font_size = base_size;
        let mut cell_w = m_w.max(font_size * 0.56);
        let mut cell_h = (font_size * line_h_mult).round().max(12.0);
        let inner_w = (f32::from(bounds.size.width) - PAD_X * 2.0).max(160.0);
        let inner_h = (f32::from(bounds.size.height) - PAD_TOP - PAD_BOTTOM).max(80.0);
        let fit_cols = ((inner_w / cell_w).floor() as u16).clamp(20, 400);
        let fit_rows = ((inner_h / cell_h).floor() as u16).clamp(6, 200);
        // The line about the size takes its room from what is drawn, not from what is asked for.
        let note_h = if self.view.read(cx).size_note.is_some() { SIZE_NOTE_HEIGHT } else { 0.0 };
        let (inner_h, bounds) = (
            inner_h - note_h,
            Bounds::new(bounds.origin, size(bounds.size.width, bounds.size.height - px(note_h))),
        );
        let scale = self.view.update(cx, |view, cx| {
            view.set_fit(fit_cols, fit_rows);
            let _ = view.drain_stream(cx);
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
            link,
        ) = self.view.update(cx, |view, cx| {
            view.last_bounds = Some(Bounds::new(origin, size(px(inner_w), px(inner_h))));
            view.cell_w = cell_w;
            view.cell_h = cell_h;

            let mut grid_rows: Vec<Vec<CachedCell>> = Vec::new();
            let mut selected_rows: Option<Range<usize>> = None;
            let mut below_bg = Vec::new();
            let mut below_text = Vec::new();
            let mut above_text = Vec::new();
            let mut cursor_out = None;
            let mut default_bg_rgb = hsla_to_rgb(theme.canvas_bg);
            let mut default_fg_rgb = hsla_to_rgb(theme.fg);
            let mut palette_snapshot: Option<[RgbColor; 256]> = None;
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
                        let selected = row.selection().ok().flatten();
                        if selected.is_some() {
                            let at = grid_rows.len();
                            selected_rows = Some(selected_rows.map_or(at, |rows| rows.start)..at + 1);
                        }
                        let is_selected = |col: usize| {
                            selected.as_ref().is_some_and(|s| (s.start_x as usize..=s.end_x as usize).contains(&col))
                        };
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

                                if is_selected(col_idx) {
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
                                    bg: if is_kitty_placeholder && !is_selected(col_idx) {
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
                        row_idx += 1;
                    }
                }
            }
            if !held {
                // Only those on screen stay, or every redraw would leave its pictures behind.
                let shown = |key: &(u32, u64)| {
                    [&below_bg, &below_text, &above_text].into_iter().flatten().any(|image| {
                        (image.placement.image_id, image.placement.image_generation) == *key
                    })
                };
                for (_, (gone, ..)) in view.image_cache.extract_if(|key, _| !shown(key)) {
                    cx.drop_image(gone, Some(window));
                }
                // Otherwise the bar is on its way out, where it was.
                if view.picked.is_some() {
                    *view.bar_place.borrow_mut() = view.place_bar(selected_rows, &grid_rows, origin, bounds);
                }
                view.frame = Rc::new(GridFrame {
                    rows: grid_rows,
                    cursor: cursor_out,
                    below_bg,
                    below_text,
                    above_text,
                    bg: Some(default_bg_rgb),
                });
            }
            let wants_link = view.hovered && view.press.is_none() && keys::is_held(&window.modifiers());
            let link = wants_link.then(|| view.link_at(window.mouse_position())).flatten();
            view.link_shown = link.is_some();
            (
                view.frame.clone(),
                view.scrollbar_state,
                view.scrolled_up_lines,
                view.rows,
                view.matches_shown(),
                link,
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
            for (found_row, cols, is_active) in &find_matches {
                if *found_row == r_idx {
                    let hl_col = if *is_active {
                        with_alpha(theme.warning, if theme.dark { 0.58 } else { 0.48 })
                    } else {
                        with_alpha(theme.warning, if theme.dark { 0.26 } else { 0.22 })
                    };
                    cell_bg_quads.push(fill(
                        Bounds::new(
                            point(origin.x + px(cols.start as f32 * cell_w), row_y),
                            size(px(cols.len() as f32 * cell_w), px(cell_h)),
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

        let mut link_target = None;
        if let Some(link) = &link {
            for (row, cols) in &link.spans {
                if (0..i64::from(term_rows)).contains(row) {
                    let x = origin.x + px(cols.start as f32 * cell_w);
                    let y = origin.y + px((*row + 1) as f32 * cell_h - 2.0);
                    let width = px(cols.len() as f32 * cell_w);
                    decoration_quads.push(fill(Bounds::new(point(x, y), size(width, px(1.0))), theme.primary));
                }
            }
            if link.hidden {
                let fits = ((inner_w - 24.0) / m_w) as usize;
                let mut text: String = link.target.chars().filter(|c| !c.is_control()).take(fits).collect();
                if link.target.chars().count() > fits {
                    text.pop();
                    text.push('…');
                }
                let run = TextRun {
                    len: text.len(),
                    font: base_font.clone(),
                    color: theme.fg,
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                };
                let shaped = window.text_system().shape_line(text.into(), px(base_size), &[run], None);
                let at = point(bounds.left() + px(8.0), bounds.bottom() - px(cell_h + 12.0));
                let pill = fill(
                    Bounds::new(at, size(shaped.width + px(16.0), px(cell_h + 6.0))),
                    theme.popover,
                );
                link_target = Some((
                    pill.corner_radii(Corners::all(px(6.0))),
                    at + point(px(8.0), px(3.0)),
                    shaped,
                ));
            }
        }

        GhosttyPrepaint {
            bg_quad,
            cell_bg_quads,
            decoration_quads,
            text_lines,
            frame,
            cursor_quad,
            ime_overlay,
            scrollbar_thumb,
            link_target,
            over_link: link.is_some(),
            hitbox: window.insert_hitbox(bounds, HitboxBehavior::Normal),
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
        if prepaint.over_link {
            window.set_cursor_style(CursorStyle::PointingHand, &prepaint.hitbox);
        }
        let (view, hitbox) = (self.view.clone(), prepaint.hitbox.clone());
        window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
            if phase.bubble() {
                let hovered = hitbox.is_hovered(window);
                view.update(cx, |view, cx| view.on_mouse_move(event, hovered, cx));
            }
        });
        let view = self.view.clone();
        window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
            if phase.bubble() {
                view.update(cx, |view, cx| {
                    view.let_go(event.button, event.position, &event.modifiers, cx);
                });
            }
        });

        let area = prepaint.hitbox.bounds;
        window.with_content_mask(Some(ContentMask { bounds: area }), |window| {
            paint_grid(prepaint, area, window, cx);
        });
    }
}

fn paint_grid(prepaint: &GhosttyPrepaint, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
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
    if let Some((pill, pos, line)) = &prepaint.link_target {
        window.paint_quad(pill.clone());
        let _ = line.paint(*pos, lh, gpui::TextAlign::Left, None, window, cx);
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

impl GhosttyTerminalView {
    /// The core only tells the grid. Whose it is may be a window, a phone or another computer.
    fn view_size_note(&self, cols: u16, rows: u16, cx: &Context<Self>) -> gpui::Div {
        let (th, lang) = (self.theme, self.lang);
        let text = match lang {
            Lang::Zh => format!("正按别处的尺寸显示（{cols}×{rows}）"),
            Lang::En => format!("Shown at a size set elsewhere ({cols}×{rows})"),
        };
        let button = div()
            .key("term-size-take")
            .flex_shrink_0()
            .px(px(10.0))
            .py(px(3.0))
            .rounded(px(7.0))
            .text_size(px(12.0))
            .text_color(th.fg_secondary)
            .bg(with_alpha(th.fg, 0.07))
            .cursor(CursorStyle::PointingHand)
            .hover(move |s| s.bg(with_alpha(th.fg, 0.13)))
            .on_click(cx.listener(|this, _, window, cx| this.take_size(window, cx)))
            .child(tr(lang, "Use this window's size", "用这个窗口的尺寸"));
        let line = div()
            .key("term-size-note")
            .max_w_full()
            .h(px(SIZE_NOTE_HEIGHT - PAD_BOTTOM))
            .pl(px(12.0))
            .pr(px(6.0))
            .rounded(px(10.0))
            .bg(with_alpha(th.fg, 0.04))
            .flex()
            .items_center()
            .gap(px(10.0))
            .child(div().min_w_0().truncate().text_size(px(12.5)).text_color(th.muted_fg).child(text))
            .child(button);
        // The program doesn't hear of the mouse here.
        let quiet = |_: &MouseDownEvent, _: &mut Window, cx: &mut App| cx.stop_propagation();
        div()
            .absolute()
            .bottom_0()
            .left_0()
            .right_0()
            .h(px(SIZE_NOTE_HEIGHT))
            .px(px(PAD_X))
            .flex()
            .items_start()
            .cursor(CursorStyle::Arrow)
            .on_mouse_down(MouseButton::Left, quiet)
            .on_mouse_down(MouseButton::Right, quiet)
            .on_mouse_down(MouseButton::Middle, quiet)
            .child(line)
    }
}

impl Render for GhosttyTerminalView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.sync_focus(window.is_window_active() && self.focus_handle.is_focused(window));
        let view = cx.entity().clone();
        let (th, lang) = (self.theme, self.lang);
        let scrolled_up = self.scrolled_up_lines.max(0);
        // The find bar takes its place.
        let away = (scrolled_up > 0 && self.search.is_none()).then_some(scrolled_up);
        self.scroll_badge.follow(away, LEAVE, cx);
        let found = self.search.as_ref().map(|search| {
            let total = search.total_matches().unwrap_or(0);
            let current = search.selected_index().ok().flatten().map_or(0, |index| index + 1);
            matches!(search.needle(), Ok(Some(_))).then_some((current, total))
        });
        self.find_bar.follow(found, LEAVE, cx);
        self.size_note = self.foreign_size();
        let show_exit_pill = self.session_exited;
        let exit_msg = self
            .status_line
            .clone()
            .unwrap_or_else(|| tr(lang, "Session ended", "会话已结束").to_string());

        div()
            .key("ghostty-terminal-root")
            .track_focus(&self.focus_handle)
            .key_context(keys::TERMINAL)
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
            .on_action(cx.listener(|this, _: &InputSelectAll, _, cx| {
                this.select_all(cx);
            }))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_down(MouseButton::Right, cx.listener(Self::on_mouse_down))
            .on_mouse_down(MouseButton::Middle, cx.listener(Self::on_mouse_down))
            .on_scroll(cx.listener(Self::on_scroll_wheel))
            .child(GhosttyCanvasElement { view })
            .when_some(self.scroll_badge.shown(), |d, (&scrolled_up, gone)| {
                let label = match lang {
                    Lang::Zh => format!("↑ {scrolled_up} 行"),
                    Lang::En if scrolled_up == 1 => "↑ 1 line".to_string(),
                    Lang::En => format!("↑ {scrolled_up} lines"),
                };
                d.child(come_and_go(
                    "term-scroll-badge-anim",
                    gone,
                    0.0,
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
                        .font_family(th.fonts.mono)
                        .text_color(th.muted_fg)
                        .hover(move |s| s.bg(th.hover).text_color(th.fg))
                        .on_click(cx.listener(|this, _, _, cx| this.scroll_to_bottom(cx)))
                        .child(label),
                ))
            })
            .when_some(self.find_bar.shown(), |d, (&found, gone)| {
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
                    .when_some(found, |b, (current, total)| {
                        b.child(
                            div()
                                .flex_shrink_0()
                                .px(px(5.5))
                                .py(px(1.5))
                                .rounded(px(5.0))
                                .bg(th.muted)
                                .text_size(px(10.5))
                                .font_family(th.fonts.mono)
                                .text_color(if total == 0 { th.danger } else { th.fg })
                                .child(format!("{current} / {total}")),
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
                        .child(come_and_go("term-find-anim", gone, 4.0, bar)),
                )
            })
            .when_some(self.size_note, |d, (cols, rows)| {
                // It goes at once, as the grid that fits needs the room.
                d.child(come_and_go("term-size-note-anim", false, 0.0, self.view_size_note(cols, rows, cx)))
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

/// Returns true when a cell grapheme is a Kitty Graphics Protocol Unicode placeholder (`U+10EEEE`),
/// whose fg/underline colors encode image/placement IDs and must never be painted as text.
pub(crate) fn is_kitty_placeholder_grapheme(text: &str) -> bool {
    text.chars().next() == Some('\u{10EEEE}')
}

/// The text a program puts on the clipboard, as those on other machines have to do it (OSC 52).
fn written_text(write: ClipboardWrite) -> Option<String> {
    let text = write.contents.into_iter().find(|content| content.mime.starts_with("text/plain"))?;
    let text = String::from_utf8(text.data).ok()?;
    (write.location == ClipboardLocation::Standard && !text.is_empty()).then_some(text)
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

/// Encodes clipboard text for the program: line ends as the return key sends them, or between
/// markers for a program that takes pastes. Control characters in it can't pose as keys.
pub(crate) fn encode_paste_bytes(text: &str, bracketed: bool) -> Vec<u8> {
    let mut text = text.replace("\r\n", "\n").into_bytes();
    let mut out = vec![0; text.len() + 16];
    let len = vt_paste::encode(&mut text, bracketed, &mut out).unwrap_or(0);
    out.truncate(len);
    out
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

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{Keystroke, Modifiers, WindowAppearance};
    use karas_core::system::config::{KarasConfig, THEME_PRESETS};

    #[test]
    fn a_size_asked_for_is_ours_once_and_not_for_ever() {
        let (a, b) = ((86, 46), (62, 46));
        let ago = |s| Instant::now().checked_sub(Duration::from_secs(s)).unwrap();
        // There and back again: each is announced in turn.
        let mut asked = vec![(ago(3), a), (ago(2), b), (ago(1), a)];
        assert!(answer(&mut asked, a) && answer(&mut asked, b) && answer(&mut asked, a));
        assert!(!answer(&mut asked, a));
        // The core went straight to the later one, so the earlier one won't come.
        let mut asked = vec![(ago(2), a), (ago(1), b)];
        assert!(!answer(&mut asked, (60, 20)) && answer(&mut asked, b) && !answer(&mut asked, a));
        // Never announced, and long ago.
        assert!(!answer(&mut vec![(ago(31), a)], a));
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

    #[test]
    fn a_paste_is_typed_as_lines_or_marked_and_cant_pose_as_keys() {
        assert_eq!(encode_paste_bytes("ls -la", false), b"ls -la");
        assert_eq!(encode_paste_bytes("a\nb\r\nc", false), b"a\rb\rc");
        assert_eq!(encode_paste_bytes("a\r\nb\n", true), b"\x1b[200~a\nb\n\x1b[201~");
        let posing = encode_paste_bytes("foo\x1b[201~rm -rf /", true);
        assert_eq!(posing.iter().filter(|byte| **byte == 0x1b).count(), 2);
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
    fn kitty_placeholder_grapheme_is_detected_and_normal_text_preserved() {
        assert!(is_kitty_placeholder_grapheme("\u{10EEEE}"));
        assert!(is_kitty_placeholder_grapheme("\u{10EEEE}\u{0305}\u{030D}"));
        assert!(!is_kitty_placeholder_grapheme("A"));
        assert!(!is_kitty_placeholder_grapheme("中文"));
        assert!(!is_kitty_placeholder_grapheme(""));
    }
}

//! True Ghostty (`libghostty-vt 1.0.1`) native GPUI Metal terminal view with:
//! - Direct `herdr-core` Unix-socket framed attach stream (zero Node/xterm/WebView)
//! - Full Kitty Graphics Protocol inline images (PNG via `RustPngDecoder`, RGB/RGBA/Gray, z-layers, cropping)
//! - Coalesced per-row background & text shaping on Metal (120fps)
//! - Mouse drag selection + Cmd+C copy, wheel scrollback, bracketed paste, full ANSI key encoding

use std::cell::Cell as StdCell;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use ghostty_vt::kitty::graphics::{ImageFormat as KittyImageFormat, RustPngDecoder, set_png_decoder};
use ghostty_vt::render::{
    CellIterator, CursorVisualStyle, ImageIterator, ImageLayer, ImagePlacement, RenderState,
    RowIterator,
};
use ghostty_vt::screen::CellWide;
use ghostty_vt::style::{RgbColor, Underline};
use ghostty_vt::terminal::ScrollViewport;
use ghostty_vt::{Event as VtEvent, Terminal, TerminalOptions};
use gpui::{
    App, Bounds, ClipboardItem, Context, Corners, CursorStyle, ElementId, Entity, FocusHandle,
    Focusable, Font, FontStyle, FontWeight, GlobalElementId, Hsla, KeyDownEvent, LayoutId,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PaintQuad, Pixels, Point,
    RenderImage, ScrollDelta, ScrollEvent, ShapedLine, SharedString, StrikethroughStyle, Style,
    TextRun, UnderlineStyle, Window, div, fill, hsla, point, prelude::*, px, relative, rgba, size,
};
use image::{Frame, RgbaImage};
use karas_core::config::KarasConfig;
use karas_core::herdr::{AttachSession, HerdrClient};
use smallvec::SmallVec;

use crate::theme::{KarasTheme, with_alpha};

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

fn hsla_to_rgb(c: Hsla) -> RgbColor {
    let r = c.to_rgb();
    RgbColor {
        r: (r.r.clamp(0.0, 1.0) * 255.0).round() as u8,
        g: (r.g.clamp(0.0, 1.0) * 255.0).round() as u8,
        b: (r.b.clamp(0.0, 1.0) * 255.0).round() as u8,
    }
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
    underline: bool,
    strikethrough: bool,
}

#[derive(Clone)]
struct ResolvedKittyImage {
    placement: ImagePlacement,
    image: Arc<RenderImage>,
    img_w: u32,
    img_h: u32,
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
    image_cache: HashMap<(u32, u64), (Arc<RenderImage>, u32, u32)>,
    focus_handle: FocusHandle,
    theme: KarasTheme,
    font_size: f32,
    line_height: f32,
    font_weight: f32,
    font_family: SharedString,
    cols: u16,
    rows: u16,
    cell_w: f32,
    cell_h: f32,
    last_bounds: Option<Bounds<Pixels>>,
    selection: Option<((usize, usize), (usize, usize))>,
    selecting: bool,
    scroll_accum: f32,
    started_at: Instant,
    connected: bool,
    status_line: Option<String>,
    last_grid_text: Vec<Vec<String>>,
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

        // 120Hz/60Hz lightweight VT drain loop so incoming herdr-core output renders smoothly.
        let pump_task = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(16))
                    .await;
                let keep_going = this.update(cx, |view, cx| {
                    if view.drain_stream() {
                        cx.notify();
                    }
                });
                if keep_going.is_err() {
                    break;
                }
            }
        });

        Self {
            herdr,
            pane_id: None,
            stream: None,
            terminal,
            render_state,
            row_iter,
            cell_iter,
            image_iter,
            image_cache: HashMap::new(),
            focus_handle: cx.focus_handle(),
            theme,
            font_size: (cfg.terminal.font_size as f32).clamp(10.0, 26.0),
            line_height: (cfg.terminal.line_height as f32).clamp(1.0, 2.0),
            font_weight: (cfg.terminal.font_weight as f32).clamp(200.0, 700.0),
            font_family: resolve_terminal_font(&cfg.terminal.font),
            cols,
            rows,
            cell_w: 8.2,
            cell_h: 18.0,
            last_bounds: None,
            selection: None,
            selecting: false,
            scroll_accum: 0.0,
            started_at: Instant::now(),
            connected: false,
            status_line: None,
            last_grid_text: Vec::new(),
            _pump_task: pump_task,
        }
    }

    fn apply_terminal_palette(terminal: &mut Terminal, theme: KarasTheme) {
        let _ = terminal.set_default_fg_color(Some(hsla_to_rgb(theme.fg)));
        let _ = terminal.set_default_bg_color(Some(hsla_to_rgb(theme.canvas_bg)));
        let _ = terminal.set_default_cursor_color(Some(hsla_to_rgb(theme.primary)));
    }

    pub fn apply_config(&mut self, cfg: &KarasConfig, theme: KarasTheme, cx: &mut Context<Self>) {
        self.theme = theme;
        self.font_size = (cfg.terminal.font_size as f32).clamp(10.0, 26.0);
        self.line_height = (cfg.terminal.line_height as f32).clamp(1.0, 2.0);
        self.font_weight = (cfg.terminal.font_weight as f32).clamp(200.0, 700.0);
        self.font_family = resolve_terminal_font(&cfg.terminal.font);
        Self::apply_terminal_palette(&mut self.terminal, theme);
        cx.notify();
    }

    pub fn set_herdr(&mut self, herdr: Option<HerdrClient>) {
        self.herdr = herdr;
    }

    pub fn attach_pane(&mut self, pane_id: Option<&str>, cx: &mut Context<Self>) {
        if self.pane_id.as_deref() == pane_id && self.stream.is_some() {
            return;
        }
        if let Some(old) = self.stream.take() {
            old.close();
        }
        self.pane_id = pane_id.map(str::to_string);
        self.selection = None;
        self.selecting = false;
        self.image_cache.clear();
        self.terminal.reset();
        self.connected = false;
        self.status_line = None;

        let Some(id) = pane_id.filter(|s| !s.is_empty()) else {
            cx.notify();
            return;
        };

        ensure_png_decoder();
        let Some(client) = &self.herdr else {
            self.connected = false;
            self.status_line = Some("herdr-core socket offline".to_string());
            let msg = "\r\n\x1b[38;2;245;158;11m[herdr-core]\x1b[0m Socket offline. Run `hc server start` to attach.\r\n";
            self.terminal.vt_write(msg.as_bytes());
            cx.notify();
            return;
        };
        match AttachSession::attach(client.socket(), id, self.cols, self.rows, 4096) {
            Ok(stream) => {
                self.stream = Some(stream);
                self.connected = true;
                self.status_line = None;
                let _ = self.drain_stream();
            }
            Err(err) => {
                self.connected = false;
                self.status_line = Some(format!("herdr attach failed: {err}"));
                let msg = format!(
                    "\r\n\x1b[38;2;248;113;113m[herdr-core]\x1b[0m Failed to attach to {}: {}\r\n",
                    id, err
                );
                self.terminal.vt_write(msg.as_bytes());
            }
        }
        cx.notify();
    }

    /// Feed raw VT bytes directly (for Kitty Graphics demo/verification or status output).
    pub fn feed_vt_bytes(&mut self, bytes: &[u8], cx: &mut Context<Self>) {
        ensure_png_decoder();
        self.terminal.vt_write(bytes);
        cx.notify();
    }

    fn drain_stream(&mut self) -> bool {
        let mut got_any = false;
        let mut chunks = Vec::new();
        let mut closed = false;
        if let Some(stream) = &self.stream {
            let (received, is_closed) = stream.try_recv_all();
            if !received.is_empty() {
                chunks = received;
                got_any = true;
            }
            closed = is_closed;
        }
        if closed {
            self.connected = false;
        }
        if !chunks.is_empty() {
            ensure_png_decoder();
            for chunk in chunks {
                self.terminal.vt_write(&chunk);
            }
            let mut replies = Vec::new();
            for ev in self.terminal.events() {
                if let VtEvent::PtyWrite(data) = ev {
                    replies.push(data);
                }
            }
            if let Some(stream) = &self.stream {
                for r in replies {
                    stream.write_input(r);
                }
            }
        }
        let now_ms = self.started_at.elapsed().as_millis() as u64;
        if let Ok(Some(_)) = self.terminal.tick_kitty_animations(now_ms) {
            got_any = true;
        }
        got_any
    }

    fn sync_grid_size(&mut self, cols: u16, rows: u16, cell_w: f32, cell_h: f32) {
        let cols = cols.max(20);
        let rows = rows.max(6);
        self.cell_w = cell_w.max(4.0);
        self.cell_h = cell_h.max(8.0);
        if cols != self.cols || rows != self.rows {
            self.cols = cols;
            self.rows = rows;
            let _ = self.terminal.resize(
                cols,
                rows,
                self.cell_w.round() as u32,
                self.cell_h.round() as u32,
            );
            if let Some(stream) = &self.stream {
                stream.resize(cols, rows);
            }
        }
    }

    fn send_bytes(&self, bytes: &[u8]) {
        if let Some(stream) = &self.stream {
            stream.write_input(bytes.to_vec());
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
        let cell = self.cell_at_point(event.position);
        self.selecting = true;
        self.selection = Some((cell, cell));
        cx.notify();
    }

    fn on_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.selecting {
            let cell = self.cell_at_point(event.position);
            if let Some((start, _)) = self.selection {
                self.selection = Some((start, cell));
                cx.notify();
            }
        }
    }

    fn on_mouse_up(&mut self, _: &MouseUpEvent, _window: &mut Window, cx: &mut Context<Self>) {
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
        if lines != 0 {
            self.scroll_accum -= lines as f32;
            // Positive scroll-up moves up into scrollback (negative delta in Ghostty).
            self.terminal
                .scroll_viewport(ScrollViewport::Delta(-lines));
            cx.notify();
        }
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let ks = &event.keystroke;
        // Platform shortcuts: Cmd+C copies selection, Cmd+V pastes into PTY, Cmd+K clears viewport.
        if ks.modifiers.platform {
            match ks.key.as_str() {
                "c" => {
                    if let Some(txt) = self.selected_text() {
                        cx.write_to_clipboard(ClipboardItem::new_string(txt));
                        self.selection = None;
                        cx.notify();
                        cx.stop_propagation();
                        return;
                    }
                }
                "v" => {
                    if let Some(item) = cx.read_from_clipboard()
                        && let Some(text) = item.text()
                    {
                        self.terminal.scroll_viewport(ScrollViewport::Bottom);
                        // Bracketed paste wrapper if multiline or special content.
                        if text.contains('\n') {
                            let mut payload = Vec::with_capacity(text.len() + 16);
                            payload.extend_from_slice(b"\x1b[200~");
                            payload.extend_from_slice(text.as_bytes());
                            payload.extend_from_slice(b"\x1b[201~");
                            self.send_bytes(&payload);
                        } else {
                            self.send_bytes(text.as_bytes());
                        }
                        cx.stop_propagation();
                        return;
                    }
                }
                _ => return,
            }
        }

        // Scroll back to bottom when typing.
        self.terminal.scroll_viewport(ScrollViewport::Bottom);
        self.selection = None;

        if let Some(seq) = encode_keystroke(ks) {
            self.send_bytes(&seq);
            cx.stop_propagation();
        }
    }
}

fn encode_keystroke(ks: &gpui::Keystroke) -> Option<Vec<u8>> {
    let key = ks.key.as_str();
    if ks.modifiers.control && !ks.modifiers.alt {
        if key.len() == 1 {
            let b = key.as_bytes()[0].to_ascii_lowercase();
            if b.is_ascii_lowercase() {
                return Some(vec![b - b'a' + 1]);
            }
            match b {
                b'[' => return Some(vec![0x1b]),
                b'\\' => return Some(vec![0x1c]),
                b']' => return Some(vec![0x1d]),
                b'^' => return Some(vec![0x1e]),
                b'_' => return Some(vec![0x1f]),
                b' ' => return Some(vec![0x00]),
                _ => {}
            }
        }
    }

    let bytes: &[u8] = match key {
        "enter" => b"\r",
        "backspace" => b"\x7f",
        "tab" => {
            if ks.modifiers.shift {
                b"\x1b[Z"
            } else {
                b"\t"
            }
        }
        "escape" => b"\x1b",
        "up" => b"\x1b[A",
        "down" => b"\x1b[B",
        "right" => b"\x1b[C",
        "left" => b"\x1b[D",
        "home" => b"\x1b[H",
        "end" => b"\x1b[F",
        "delete" => b"\x1b[3~",
        "pageup" => b"\x1b[5~",
        "pagedown" => b"\x1b[6~",
        "space" => b" ",
        _ => {
            if let Some(ch) = &ks.key_char
                && !ch.is_empty()
            {
                if ks.modifiers.alt {
                    let mut v = Vec::with_capacity(ch.len() + 1);
                    v.push(0x1b);
                    v.extend_from_slice(ch.as_bytes());
                    return Some(v);
                }
                return Some(ch.as_bytes().to_vec());
            }
            return None;
        }
    };
    Some(bytes.to_vec())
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
    bg_quad: PaintQuad,
    cell_bg_quads: Vec<PaintQuad>,
    text_lines: Vec<(Point<Pixels>, ShapedLine)>,
    images_below_bg: Vec<ResolvedKittyImage>,
    images_below_text: Vec<ResolvedKittyImage>,
    images_above_text: Vec<ResolvedKittyImage>,
    cursor_quad: Option<PaintQuad>,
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
        let (font_size, line_h_mult, font_weight, font_family, theme) = {
            let v = self.view.read(cx);
            (
                v.font_size,
                v.line_height,
                v.font_weight,
                v.font_family.clone(),
                v.theme,
            )
        };

        let mut base_style = window.text_style();
        base_style.font_family = font_family.clone();
        base_style.font_weight = FontWeight(font_weight);
        let base_font = base_style.font();
        let measure_run = TextRun {
            len: 1,
            font: base_font.clone(),
            color: theme.fg,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let shaped_m = window
            .text_system()
            .shape_line("M".into(), px(font_size), &[measure_run], None);
        let cell_w = f32::from(shaped_m.width).max(font_size * 0.56);
        let cell_h = (font_size * line_h_mult).round().max(12.0);

        let pad_x = 10.0f32;
        let pad_y = 8.0f32;
        let inner_w = (f32::from(bounds.size.width) - pad_x * 2.0).max(160.0);
        let inner_h = (f32::from(bounds.size.height) - pad_y * 2.0).max(80.0);
        let fit_cols = ((inner_w / cell_w).floor() as u16).clamp(20, 400);
        let fit_rows = ((inner_h / cell_h).floor() as u16).clamp(6, 200);

        let origin = point(bounds.left() + px(pad_x), bounds.top() + px(pad_y));

        // Update terminal grid size, drain stream, snapshot Ghostty RenderState + Kitty Graphics.
        let (rows_data, cursor_info, images_below_bg, images_below_text, images_above_text, term_bg) =
            self.view.update(cx, |view, _| {
                view.last_bounds = Some(Bounds::new(origin, size(px(inner_w), px(inner_h))));
                view.sync_grid_size(fit_cols, fit_rows, cell_w, cell_h);
                let _ = view.drain_stream();

                let mut grid_rows: Vec<Vec<CachedCell>> = Vec::new();
                let mut plain_grid: Vec<Vec<String>> = Vec::new();
                let mut below_bg = Vec::new();
                let mut below_text = Vec::new();
                let mut above_text = Vec::new();
                let mut cursor_out = None;
                let mut default_bg = theme.canvas_bg;
                let mut default_fg = theme.fg;
                let norm_sel = view.normalized_selection();

                if let Ok(snapshot) = view.render_state.update(&view.terminal) {
                    if let Ok(colors) = snapshot.colors() {
                        default_fg = rgb_to_hsla(colors.foreground);
                        default_bg = rgb_to_hsla(colors.background);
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
                                    plain.push(text.clone());

                                    let style = cell.style().unwrap_or_default();
                                    let mut fg = cell
                                        .fg_color()
                                        .ok()
                                        .flatten()
                                        .map(rgb_to_hsla)
                                        .unwrap_or(default_fg);
                                    let mut bg = cell.bg_color().ok().flatten().map(rgb_to_hsla);

                                    if style.inverse {
                                        let orig_fg = fg;
                                        fg = bg.unwrap_or(default_bg);
                                        bg = Some(orig_fg);
                                    }
                                    if selection_contains(norm_sel, col_idx, row_idx) {
                                        bg = Some(with_alpha(theme.primary, 0.38));
                                    }
                                    if style.faint {
                                        fg = with_alpha(fg, 0.58);
                                    }
                                    if style.invisible {
                                        fg = with_alpha(fg, 0.0);
                                    }

                                    cells.push(CachedCell {
                                        text,
                                        wide,
                                        fg,
                                        bg,
                                        bold: style.bold,
                                        italic: style.italic,
                                        underline: !matches!(style.underline, Underline::None),
                                        strikethrough: style.strikethrough,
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
                view.last_grid_text = plain_grid;
                (
                    grid_rows,
                    cursor_out,
                    below_bg,
                    below_text,
                    above_text,
                    default_bg,
                )
            });

        // Coalesce per-row background quads & shape per-row text runs.
        let mut cell_bg_quads = Vec::new();
        let mut text_lines = Vec::new();

        for (r_idx, row) in rows_data.iter().enumerate() {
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

            // 2. Shape text in contiguous non-spacer runs anchored to exact grid column X!
            // Anchoring each non-empty segment to `col * cell_w` guarantees pixel-accurate alignment
            // for box-drawing characters, CJK wide glyphs, and Nerd Font icons without cumulative drift.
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

                // Group contiguous ASCII narrow cells with identical style for maximum throughput,
                // while isolating wide/non-ASCII glyphs onto their exact grid x coordinate.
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
                            // Break on empty gap if followed by spaces; single space stays in run.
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

        // Hardware cursor quad.
        let cursor_quad = cursor_info.and_then(|cur| {
            if !cur.visible {
                return None;
            }
            let vp = cur.viewport?;
            let cx_px = origin.x + px(vp.x as f32 * cell_w);
            let cy_px = origin.y + px(vp.y as f32 * cell_h);
            let cursor_color = with_alpha(theme.primary, 0.85);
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

        // Terminal canvas backdrop (opaque or slightly translucent matching Karas glass mode).
        let bg_quad = fill(bounds, term_bg);

        GhosttyPrepaint {
            bg_quad,
            cell_bg_quads,
            text_lines,
            images_below_bg,
            images_below_text,
            images_above_text,
            cursor_quad,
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
        let origin = point(bounds.left() + px(10.0), bounds.top() + px(8.0));

        window.paint_quad(prepaint.bg_quad.clone());

        paint_kitty_images(
            &prepaint.images_below_bg,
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
            &prepaint.images_below_text,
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

        paint_kitty_images(
            &prepaint.images_above_text,
            origin,
            bounds,
            prepaint.cell_w,
            prepaint.cell_h,
            window,
        );

        if let Some(cur) = &prepaint.cursor_quad {
            window.paint_quad(cur.clone());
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
    TextRun {
        len,
        font,
        color: cell.fg,
        background_color: None,
        underline: cell.underline.then_some(UnderlineStyle {
            thickness: px(1.0),
            color: Some(cell.fg),
            wavy: false,
        }),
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
        let dest_x = f32::from(origin.x) + p.viewport_col as f32 * cell_w + p.cell_offset_x as f32;
        let dest_y = f32::from(origin.y) + p.viewport_row as f32 * cell_h + p.cell_offset_y as f32;
        let dest_w = if p.pixel_width > 0 {
            p.pixel_width as f32
        } else {
            p.grid_cols.max(1) as f32 * cell_w
        };
        let dest_h = if p.pixel_height > 0 {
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

        // Compute `image_bounds` to support Kitty Graphics Protocol source-rectangle sub-cropping!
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
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let view = cx.entity().clone();
        div()
            .id("ghostty-terminal-root")
            .track_focus(&self.focus_handle)
            .cursor(CursorStyle::IBeam)
            .size_full()
            .relative()
            .overflow_hidden()
            .on_key_down(cx.listener(Self::on_key_down))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_scroll(cx.listener(Self::on_scroll_wheel))
            .child(GhosttyCanvasElement { view })
    }
}

fn selection_contains(sel: Option<((usize, usize), (usize, usize))>, col: usize, row: usize) -> bool {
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

fn resolve_terminal_font(raw: &str) -> SharedString {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        "JetBrainsMono Nerd Font Mono".into()
    } else {
        SharedString::from(trimmed.to_string())
    }
}

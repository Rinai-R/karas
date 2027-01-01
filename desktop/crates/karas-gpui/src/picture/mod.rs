//! A picture on its own over the whole window: a photo, a screenshot, an SVG or a diagram.
//!
//! It is shown from the raster the conversation has. Once it rests, the part that is seen is drawn
//! anew for the size it has then, off the main thread, and laid over that.
//!
//! In a mode of its own a click or a drag puts a note on it, see [`notes`].

use std::sync::Arc;
use std::time::{Duration, Instant};

use base64::Engine as _;
use gpui::{
    AnyElement, App, Bounds, ContentMask, Context, CursorStyle, DismissEvent, DispatchPhase, Entity,
    EventEmitter, FocusHandle, Focusable, FontWeight, KeyDownEvent, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, PinchEvent, Pixels, Point, RenderImage, ScrollDelta, ScrollEvent,
    Size, SvgRenderer, Task, Window, canvas, div, point, prelude::*, px, size,
};
use image::{Frame, GenericImageView, ImageBuffer, Rgba, RgbaImage, imageops};
use karas_core::system::i18n::{Lang, tr};
use smallvec::SmallVec;

use crate::command::{Command, Run};
use crate::content::rich_media::{LightboxItem, rasterize_svg_cached, resolve_svg_theme_vars};
use crate::platform::opening::{self, Kind};
use crate::ui::components::{InputEvent, InputRedo, InputUndo, KarasTextInput, floating, svg_icon};
use crate::ui::mark::Key;
use crate::ui::motion::{ease_out_expo, modal_backdrop_fade, tooltip_view};
use crate::ui::theme::{KarasTheme, with_alpha};
use notes::{Desk, Grip, Mark, Marked, Notes, Outgoing, Shape};
use noting::{At, Extent, Over, over_picture};
use placing::Place;

pub mod notes;
pub mod noting;
mod placing;

/// Between the picture and the edges of the window while all of it is seen, and what the controls
/// need above it.
const MARGIN: f32 = 24.0;
const TOP: f32 = 56.0;
/// One press of a key or a button.
const STEP: f32 = 1.4;
const PAN_STEP: f32 = 90.0;
const GLIDE: Duration = Duration::from_millis(180);
/// How long nothing has to move before the picture is drawn anew.
const SETTLE: Duration = Duration::from_millis(120);
/// The most pixels drawn at once: 64 MB, which is more than a window on a 5K display has.
const MOST_PIXELS: f32 = 16.0 * 1024.0 * 1024.0;
/// GPUI draws no SVG larger than this.
const LONGEST: f32 = 8192.0;
/// Points of a drawn line that are closer look the same.
const APART: f32 = 2.5;

/// Where the picture is in the window: its top left corner, and how large one of its points is.
#[derive(Clone, Copy, Debug, PartialEq)]
struct View {
    scale: f32,
    at: Point<f32>,
}

/// A place in the window, and what of the picture was there as a zoom began. It stays the same all
/// through it, as the picture can't always follow: it is centred while it is small.
#[derive(Clone, Copy, Debug)]
struct Anchor {
    at: Point<f32>,
    held: Point<f32>,
}

impl Anchor {
    fn new(view: View, at: Point<f32>) -> Self {
        let along = |at: f32, start: f32| (at - start) / view.scale;
        Self { at, held: point(along(at.x, view.at.x), along(at.y, view.at.y)) }
    }
}

/// What a view of a picture has to keep to.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Room {
    window: Size<f32>,
    /// What isn't for the picture at the left and the right.
    sides: (f32, f32),
    picture: Size<f32>,
    /// At which it can be read or has a pixel for each of its own.
    actual: f32,
}

impl Room {
    fn fit_scale(&self) -> f32 {
        let (left, right) = self.sides;
        let wide = (self.window.width - left - right).max(1.0) / self.picture.width;
        let high = (self.window.height - TOP - MARGIN).max(1.0) / self.picture.height;
        // A small one isn't blown up.
        wide.min(high).min(1.0)
    }

    fn fit(&self) -> View {
        self.hold(View { scale: self.fit_scale(), at: Point::default() })
    }

    /// The nearest view in which the picture isn't lost: no smaller than fitted, centred where it
    /// is smaller than the window, and without a gap where it is larger.
    fn hold(&self, view: View) -> View {
        let fit = self.fit_scale();
        let scale = view.scale.clamp(fit, (fit * 8.0).max(self.actual * 8.0));
        let along = |at: f32, long: f32, start: f32, end: f32| {
            let spare = end - start - long;
            if spare >= 0.0 { start + spare / 2.0 } else { at.clamp(start + spare, start) }
        };
        let (wide, high) = (self.picture.width * scale, self.picture.height * scale);
        let (left, right) = self.sides;
        let x = along(view.at.x, wide, left, self.window.width - right);
        let y = along(view.at.y, high, TOP, self.window.height - MARGIN);
        View { scale, at: point(x, y) }
    }

    /// Shows it at another scale, with what the anchor holds at its place.
    fn zoom(&self, scale: f32, anchor: Anchor) -> View {
        let scale = self.hold(View { scale, at: Point::default() }).scale;
        let along = |at: f32, held: f32| at - held * scale;
        let (at, held) = (anchor.at, anchor.held);
        self.hold(View { scale, at: point(along(at.x, held.x), along(at.y, held.y)) })
    }

    /// The part of the picture that is seen, and as much of the window more on each side as `more`.
    fn seen(&self, view: View, more: f32) -> Bounds<f32> {
        let along = |at: f32, window: f32, long: f32| {
            let start = ((-window * more - at) / view.scale).clamp(0.0, long);
            let end = ((window * (1.0 + more) - at) / view.scale).clamp(start, long);
            (start, end)
        };
        let (left, right) = along(view.at.x, self.window.width, self.picture.width);
        let (top, bottom) = along(view.at.y, self.window.height, self.picture.height);
        Bounds::new(point(left, top), size(right - left, bottom - top))
    }
}

/// A part of the picture to be drawn, and with how many pixels for each of its points.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Part {
    of: Bounds<f32>,
    density: f32,
}

impl Part {
    /// With some around it, so that not every move needs another one, if that isn't too much.
    fn needed(room: &Room, view: View, pixels_per_point: f32) -> Self {
        let density = view.scale * pixels_per_point;
        let pixels = |of: &Bounds<f32>| of.size.width * of.size.height * density * density;
        let mut of = room.seen(view, 0.25);
        if pixels(&of) > MOST_PIXELS {
            of = room.seen(view, 0.0);
        }
        let less = (MOST_PIXELS / pixels(&of)).sqrt();
        let longest = LONGEST / (of.size.width.max(of.size.height) * density);
        Self { of, density: density * less.min(longest).min(1.0) }
    }

    fn pixels(&self) -> Size<u32> {
        let along = |long: f32| ((long * self.density).round() as u32).max(1);
        size(along(self.of.size.width), along(self.of.size.height))
    }

    /// It is still good for a view of `seen` that needs this one.
    fn does_for(&self, needed: &Part, seen: &Bounds<f32>) -> bool {
        (self.density / needed.density - 1.0).abs() < 0.005
            && self.of.left() <= seen.left() + 0.01
            && self.of.top() <= seen.top() + 0.01
            && self.of.right() >= seen.right() - 0.01
            && self.of.bottom() >= seen.bottom() - 0.01
    }

    fn draw_svg(mut self, svg: &str, whole: Size<f32>, renderer: &SvgRenderer) -> Option<Drawn> {
        let pixels = self.pixels();
        // Whole pixels, or the edges would blur.
        self.of.size =
            size(pixels.width as f32 / self.density, pixels.height as f32 / self.density);
        let Bounds { origin, size: part } = self.of;
        // GPUI only draws an SVG as a whole.
        let svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="{}" height="{}" viewBox="{} {} {} {}" preserveAspectRatio="none"><image width="{}" height="{}" preserveAspectRatio="none" href="data:image/svg+xml;base64,{}"/></svg>"#,
            pixels.width,
            pixels.height,
            origin.x,
            origin.y,
            part.width,
            part.height,
            whole.width,
            whole.height,
            base64::engine::general_purpose::STANDARD.encode(svg),
        );
        let svg = renderer.parse_svg(svg.as_bytes()).ok()?;
        let exact = gpui::SvgSize::ExactSize(size(pixels.width.into(), pixels.height.into()));
        Some(Drawn { image: renderer.render_parsed(&svg, exact).ok()?, part: self })
    }

    /// Scales a picture down, which the screen would do by leaving pixels out.
    fn draw_smaller(mut self, picture: &RenderImage) -> Option<Drawn> {
        let whole = picture.size(0).map(|side| side.0 as u32);
        let bytes = picture.as_bytes(0)?;
        let picture = ImageBuffer::<Rgba<u8>, _>::from_raw(whole.width, whole.height, bytes)?;
        let (left, top) = (self.of.left().floor(), self.of.top().floor());
        let right = self.of.right().ceil().min(whole.width as f32);
        let bottom = self.of.bottom().ceil().min(whole.height as f32);
        self.of = Bounds::new(point(left, top), size(right - left, bottom - top));
        let part = imageops::crop_imm(
            &picture,
            left as u32,
            top as u32,
            (right - left) as u32,
            (bottom - top) as u32,
        );
        let pixels = self.pixels();
        let smooth = imageops::FilterType::CatmullRom;
        let is_clear = part.inner().as_raw().chunks_exact(4).any(|pixel| pixel[3] != 255);
        let smaller = if is_clear {
            // What can't be seen has a colour too, which would show at the edges.
            let mut part = RgbaImage::from_fn(part.width(), part.height(), |x, y| part.get_pixel(x, y));
            weigh(&mut part, |colour, alpha| (colour * alpha + 127) / 255);
            let mut small = imageops::resize(&part, pixels.width, pixels.height, smooth);
            weigh(&mut small, |colour, alpha| (colour * 255 / alpha.max(1)).min(255));
            small
        } else {
            imageops::resize(&*part, pixels.width, pixels.height, smooth)
        };
        let image = RenderImage::new(SmallVec::from_elem(Frame::new(smaller), 1));
        Some(Drawn { image: Arc::new(image), part: self })
    }
}

fn weigh(picture: &mut RgbaImage, by: impl Fn(u32, u32) -> u32) {
    for Rgba([r, g, b, a]) in picture.pixels_mut() {
        for colour in [r, g, b] {
            *colour = by(u32::from(*colour), u32::from(*a)) as u8;
        }
    }
}

struct Drawn {
    image: Arc<RenderImage>,
    part: Part,
}

/// What is drawn off the main thread.
struct Job {
    item: LightboxItem,
    whole: Arc<RenderImage>,
    /// The whole has the colours of another theme.
    is_stale: bool,
    part: Option<Part>,
    th: KarasTheme,
    renderer: SvgRenderer,
}

impl Job {
    fn run(self) -> (Option<Arc<RenderImage>>, Option<Drawn>) {
        let natural = size(self.item.width as f32, self.item.height as f32);
        let Some(drawing) = &self.item.drawing else {
            return (None, self.part.and_then(|part| part.draw_smaller(&self.whole)));
        };
        let Some(svg) = drawing.svg(self.th, &self.renderer) else { return (None, None) };
        let whole = self.is_stale.then(|| rasterize_svg_cached(&svg, self.th, &self.renderer));
        let svg = resolve_svg_theme_vars(&svg, self.th);
        let part = self.part.and_then(|part| part.draw_svg(&svg, natural, &self.renderer));
        (whole.flatten().map(|whole| whole.render), part)
    }
}

/// The left button is down.
struct Press {
    at: Point<Pixels>,
    from: View,
    clicks: usize,
    /// It is a drag by now.
    moved: bool,
    /// The mark that it is on.
    held: Option<Held>,
}

/// A mark under the pressed button: a click writes about it, and a drag moves it or changes its size.
struct Held {
    mark: usize,
    grip: Grip,
    /// Where in the picture it was pressed, and the line as it was then.
    at: Point<f32>,
    line: Vec<Point<f32>>,
}

/// The note of a mark is being written.
struct Field {
    mark: usize,
    input: Entity<KarasTextInput>,
    /// All of them as they were, if the mark isn't new.
    before: Option<Vec<Mark>>,
    /// It is in the list, as there is no room beside the mark.
    is_listed: bool,
    /// How wide its words were at first. It gets no narrower while one writes.
    least: Option<f32>,
    /// Backspace asks for what is marked to go. Not once anything was written here: then it may be
    /// one press too many.
    can_say_remove: bool,
    _heard: gpui::Subscription,
}

/// What becomes of the notes.
#[derive(Clone, Copy, PartialEq)]
enum Way {
    Copy,
    Put,
}

/// What is known of a picture when it is opened.
#[derive(Default)]
pub struct Opened {
    pub id: Option<String>,
    pub marks: Vec<Mark>,
    pub first: usize,
    /// It takes notes from the start.
    pub is_noting: bool,
    pub is_unfolded: bool,
}

pub struct PictureViewer {
    item: LightboxItem,
    th: KarasTheme,
    lang: Lang,
    whole: Arc<RenderImage>,
    is_stale: bool,
    drawn: Option<Drawn>,
    /// Drops what it was about to draw when it is replaced.
    drawing: Option<Task<()>>,

    window: Size<Pixels>,
    pixels_per_point: f32,
    /// Where it is, or is gliding to from another.
    view: View,
    glide: Option<(View, Instant)>,
    /// Of the zoom that goes on until something else moves the picture.
    anchor: Option<Anchor>,
    press: Option<Press>,
    /// The first click of a double click may have opened it.
    was_pressed: bool,
    focus: FocusHandle,

    /// Where it was opened from.
    pub desk: Desk,
    /// It takes notes now.
    is_noting: bool,
    marks: Vec<Mark>,
    /// The highest number before them in the message.
    first: usize,
    /// What the picture is known by, once that is needed.
    id: Option<String>,
    /// How they were before each change, and what was undone.
    past: Vec<Vec<Mark>>,
    undone: Vec<Vec<Mark>>,
    field: Option<Field>,
    over: Option<Over>,
    /// Where the words of each mark are, if there is room, and how large.
    places: Vec<Option<Place>>,
    extents: Vec<Extent>,
    /// All notes are listed at the right, and not only their numbers.
    is_unfolded: bool,
    /// What is being drawn, in the points of the picture.
    line: Vec<Point<f32>>,
    /// The picture that goes out is being made.
    leaving: Option<(Way, Task<()>)>,
    said: Option<&'static str>,
}

impl EventEmitter<DismissEvent> for PictureViewer {}

impl EventEmitter<Marked> for PictureViewer {}

/// Notes that are to be put into the message at its desk.
impl EventEmitter<Notes> for PictureViewer {}

impl Focusable for PictureViewer {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.field.as_ref().map_or_else(|| self.focus.clone(), |field| field.input.focus_handle(cx))
    }
}

impl PictureViewer {
    pub fn new(
        item: LightboxItem,
        desk: Desk,
        opened: Opened,
        th: KarasTheme,
        lang: Lang,
        cx: &mut Context<Self>,
    ) -> Self {
        let Opened { id, marks, first, is_noting, is_unfolded } = opened;
        // A copy of a diagram may have the colours of another theme.
        let is_stale = is_noting && item.drawing.is_some();
        cx.on_release(|this, cx| {
            if let Some(drawn) = this.drawn.take() {
                cx.drop_image(drawn.image, None);
            }
        })
        .detach();
        Self {
            whole: item.render.clone(),
            item,
            th,
            lang,
            is_stale,
            drawn: None,
            drawing: None,
            window: Size::default(),
            pixels_per_point: 1.0,
            view: View { scale: 1.0, at: Point::default() },
            glide: None,
            anchor: None,
            press: None,
            was_pressed: false,
            focus: cx.focus_handle(),
            desk,
            is_noting,
            marks,
            first,
            id,
            past: Vec::new(),
            undone: Vec::new(),
            field: None,
            over: None,
            places: Vec::new(),
            extents: Vec::new(),
            is_unfolded,
            line: Vec::new(),
            leaving: None,
            said: None,
        }
    }

    pub fn set_look(&mut self, th: KarasTheme, lang: Lang, cx: &mut Context<Self>) {
        let is_other = (self.th.id, self.th.dark) != (th.id, th.dark);
        (self.th, self.lang) = (th, lang);
        if is_other && let Some(field) = &self.field {
            field.input.update(cx, |input, _| input.apply_theme(&th));
            self.show_removal(cx);
        }
        if is_other && self.item.drawing.is_some() {
            self.is_stale = true;
            self.draw_in(Duration::ZERO, cx);
        }
    }

    fn room(&self) -> Room {
        // Drawings come at twice their size, as large as the conversation shows them.
        let actual = if self.item.drawing.is_some() { 0.5 } else { 1.0 / self.pixels_per_point };
        Room {
            window: self.window.map(f32::from),
            sides: self.sides(),
            picture: size(self.item.width.max(1) as f32, self.item.height.max(1) as f32),
            actual,
        }
    }

    fn follow_window(&mut self, window: &Window, cx: &mut Context<Self>) {
        let (now, pixels) = (window.viewport_size(), window.scale_factor());
        if (self.window, self.pixels_per_point) == (now, pixels) {
            return;
        }
        let old = self.room();
        let is_new = self.window == Size::default();
        let was_fitted = self.view.scale <= old.fit_scale() * 1.001;
        (self.window, self.pixels_per_point) = (now, pixels);
        let room = self.room();
        if is_new {
            self.view = room.fit();
            // It comes up into its place like everything that opens.
            let below = View { at: self.view.at + point(0.0, 10.0), ..self.view };
            self.glide = Some((below, Instant::now()));
            return self.draw_in(Duration::ZERO, cx);
        }
        (self.glide, self.anchor) = (None, None);
        self.view = if was_fitted {
            room.fit()
        } else {
            // What is in the middle stays there.
            let by = point(room.window.width - old.window.width, room.window.height - old.window.height);
            room.hold(View { at: self.view.at + point(by.x / 2.0, by.y / 2.0), ..self.view })
        };
        self.draw_in(SETTLE, cx);
    }

    /// Where it is at this moment.
    fn shown(&self) -> View {
        let Some((from, since)) = self.glide else { return self.view };
        let t = ease_out_expo(since.elapsed().as_secs_f32() / GLIDE.as_secs_f32());
        // The same for both, so that what a zoom goes around stays.
        let along = |from: f32, to: f32| from + (to - from) * t;
        View {
            scale: along(from.scale, self.view.scale),
            at: point(along(from.at.x, self.view.at.x), along(from.at.y, self.view.at.y)),
        }
    }

    fn go(&mut self, view: View, cx: &mut Context<Self>) {
        (self.glide, self.anchor) = (None, None);
        if view != self.view {
            self.view = view;
            self.draw_in(SETTLE, cx);
        }
        cx.notify();
    }

    fn glide(&mut self, view: View, cx: &mut Context<Self>) {
        let from = self.shown();
        self.go(view, cx);
        self.glide = Some((from, Instant::now()));
    }

    /// Zooms from one view around a place in the window, at once or gliding there.
    fn zoom(
        &mut self,
        from: View,
        scale: f32,
        around: Point<Pixels>,
        go: fn(&mut Self, View, &mut Context<Self>),
        cx: &mut Context<Self>,
    ) {
        let around = around.map(f32::from);
        let anchor = self.anchor.filter(|anchor| anchor.at == around);
        let anchor = anchor.unwrap_or_else(|| Anchor::new(from, around));
        go(self, self.room().zoom(scale, anchor), cx);
        self.anchor = Some(anchor);
    }

    fn step(&mut self, by: f32, cx: &mut Context<Self>) {
        let (left, right) = self.sides();
        let middle = point((self.window.width + px(left - right)) / 2.0, self.window.height / 2.0);
        self.zoom(self.view, self.view.scale * by, middle, Self::glide, cx);
    }

    fn fit(&mut self, cx: &mut Context<Self>) {
        self.glide(self.room().fit(), cx);
    }

    fn is_fitted(&self) -> bool {
        self.view.scale <= self.room().fit_scale() * 1.001
    }

    fn panned(&self, from: View, by: Point<f32>) -> View {
        self.room().hold(View { at: from.at + by, ..from })
    }

    fn draw_in(&mut self, wait: Duration, cx: &mut Context<Self>) {
        self.drawing = Some(cx.spawn(async move |this, cx| {
            if !wait.is_zero() {
                cx.background_executor().timer(wait).await;
            }
            let Ok(Some(job)) = this.update(cx, |this, cx| this.job(cx)) else { return };
            let (th, had_part) = ((job.th.id, job.th.dark), job.part.is_some());
            let (whole, drawn) = cx.background_spawn(async move { job.run() }).await;
            let _ = this.update(cx, |this, cx| {
                if th != (this.th.id, this.th.dark) {
                    return;
                }
                if let Some(whole) = whole {
                    this.whole = whole;
                    this.is_stale = false;
                }
                if had_part {
                    this.replace_drawn(drawn, cx);
                }
                cx.notify();
            });
        }));
    }

    fn replace_drawn(&mut self, drawn: Option<Drawn>, cx: &mut Context<Self>) {
        if let Some(old) = std::mem::replace(&mut self.drawn, drawn) {
            // Its texture would stay for a while.
            cx.defer(move |cx| cx.drop_image(old.image, None));
        }
    }

    /// What has to be drawn for where it is now, if anything.
    fn job(&mut self, cx: &mut Context<Self>) -> Option<Job> {
        let room = self.room();
        let needed = Part::needed(&room, self.view, self.pixels_per_point);
        // Nothing makes a picture sharper than its own pixels.
        let has_all = self.item.drawing.is_none() && self.view.scale * self.pixels_per_point >= 1.0;
        if has_all {
            self.replace_drawn(None, cx);
            return None;
        }
        let seen = room.seen(self.view, 0.0);
        let does = self.drawn.as_ref().is_some_and(|drawn| drawn.part.does_for(&needed, &seen));
        if does && !self.is_stale {
            return None;
        }
        Some(Job {
            item: self.item.clone(),
            whole: self.whole.clone(),
            is_stale: self.is_stale,
            part: Some(needed),
            th: self.th,
            renderer: cx.svg_renderer(),
        })
    }

    fn place(&self, view: View) -> Bounds<Pixels> {
        let of = |long: u32| px(long as f32 * view.scale);
        Bounds::new(view.at.map(px), size(of(self.item.width), of(self.item.height)))
    }

    fn on_press(&mut self, down: &MouseDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        if down.click_count > 1 && !self.was_pressed {
            return;
        }
        self.was_pressed = true;
        let from = self.shown();
        self.go(from, cx);
        let mut held = None;
        if self.is_noting {
            let hit = self.held_at(&self.shapes(), down.position).filter(|_| !self.is_putting());
            self.over = hit.map(|(mark, grip)| Over { mark, at: At::Mark(grip) });
            let written = self.field.as_ref().map(|field| field.mark);
            // While a note is written, the first click only ends that, or goes on to another. Its own
            // mark can be dragged without ending it.
            if written.is_some() && hit.is_none_or(|(mark, _)| Some(mark) != written) {
                self.close_field(cx);
                if hit.is_none() {
                    return;
                }
            }
            held = hit.map(|(mark, grip)| {
                let line = self.marks[mark].line.clone();
                Held { mark, grip, at: self.in_picture(down.position), line }
            });
            if held.is_none() {
                if !self.place(from).contains(&down.position) {
                    return;
                }
                self.line = vec![self.within(down.position)];
            }
        }
        self.press = Some(Press { at: down.position, from, clicks: down.click_count, moved: false, held });
    }

    fn on_drag(&mut self, to: &MouseMoveEvent, cx: &mut Context<Self>) {
        let now = self.in_picture(to.position);
        let Some(press) = &mut self.press else { return };
        if to.pressed_button != Some(MouseButton::Left) {
            // It was let go where the window didn't hear of it.
            if let Some(Press { held: Some(held), moved: true, .. }) = self.press.take() {
                self.let_go(held, cx);
            }
            return cx.notify();
        }
        let by = (to.position - press.at).map(f32::from);
        press.moved |= by.x.hypot(by.y) > 3.0;
        if let Some(held) = &press.held {
            if press.moved {
                let whole = size(self.item.width as f32, self.item.height as f32);
                self.marks[held.mark].line = held.grip.drag(&held.line, now - held.at, whole, self.view.scale);
                cx.notify();
            }
        } else if self.is_noting {
            let at = self.within(to.position);
            let by = at - self.line.last().copied().unwrap_or(at);
            if by.x.hypot(by.y) * self.view.scale >= APART {
                self.line.push(at);
                cx.notify();
            }
        } else if press.moved {
            let from = press.from;
            self.go(self.panned(from, by), cx);
        }
    }

    fn on_release(&mut self, up: &MouseUpEvent, cx: &mut Context<Self>) {
        let Some(press) = self.press.take() else { return };
        cx.notify();
        if let Some(held) = press.held {
            if press.moved {
                self.let_go(held, cx);
                return self.hover_picture(up.position, cx);
            }
            self.over = None;
            if !self.close_field(cx) {
                self.open_field(held.mark, false, cx);
            }
            return;
        }
        if self.is_noting {
            let mut line = std::mem::take(&mut self.line);
            if !press.moved {
                line.truncate(1);
            }
            return self.add(line, cx);
        }
        if press.moved {
            return;
        }
        if !self.place(self.view).contains(&up.position) {
            cx.emit(DismissEvent);
        } else if press.clicks == 2 {
            let room = self.room();
            if self.is_fitted() {
                let closer = (room.fit_scale() * 2.5).max(room.actual);
                self.zoom(self.view, closer, up.position, Self::glide, cx);
            } else {
                self.fit(cx);
            }
        }
    }

    /// The mark stays where it was dragged.
    fn let_go(&mut self, held: Held, cx: &mut Context<Self>) {
        let mut before = self.marks.clone();
        before[held.mark].line = held.line;
        if before != self.marks {
            self.said = None;
            self.take_step(before, cx);
            self.keep(cx);
        }
    }

    fn is_dragging(&self) -> bool {
        self.press.as_ref().is_some_and(|press| press.held.is_some())
    }

    /// Two fingers pan. The wheel of a mouse zooms: a mouse has no pinch, and can drag to pan.
    fn on_scroll(&mut self, scroll: &ScrollEvent, _: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        let held = scroll.modifiers.platform || scroll.modifiers.control;
        match scroll.delta {
            ScrollDelta::Pixels(by) if held => {
                let from = self.shown();
                let scale = from.scale * (f32::from(by.y) * 0.006).exp();
                self.zoom(from, scale, scroll.position, Self::go, cx);
            }
            ScrollDelta::Pixels(by) => {
                self.go(self.panned(self.shown(), by.map(f32::from)), cx);
            }
            ScrollDelta::Lines(by) => {
                // A fast wheel tells of many at once.
                let scale = self.view.scale * (by.y.clamp(-3.0, 3.0) * 0.12).exp();
                self.zoom(self.view, scale, scroll.position, Self::glide, cx);
            }
        }
    }

    fn on_pinch(&mut self, pinch: &PinchEvent, _: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        let from = self.shown();
        self.zoom(from, from.scale * (1.0 + pinch.delta).max(0.1), pinch.position, Self::go, cx);
    }

    fn on_key(&mut self, down: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let held = &down.keystroke.modifiers;
        // What is typed is for the note.
        if held.platform || held.control || held.alt || self.field.is_some() {
            return;
        }
        let mut pan = |x: f32, y: f32| {
            self.glide(self.panned(self.view, point(x * PAN_STEP, y * PAN_STEP)), cx);
        };
        match down.keystroke.key.as_str() {
            "left" => pan(1.0, 0.0),
            "right" => pan(-1.0, 0.0),
            "up" => pan(0.0, 1.0),
            "down" => pan(0.0, -1.0),
            "+" | "=" => self.step(STEP, cx),
            "-" | "_" => self.step(1.0 / STEP, cx),
            "0" => self.fit(cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    /// The shortcuts for the size of the text are those for a picture's in other apps.
    fn on_command(&mut self, Run(command): &Run, _: &mut Window, cx: &mut Context<Self>) {
        match command {
            Command::LargerText => self.step(STEP, cx),
            Command::SmallerText => self.step(1.0 / STEP, cx),
            Command::DefaultText => self.fit(cx),
            _ => cx.propagate(),
        }
    }

    /// Leaves the note that is written, or else the taking of notes. `false` if it does neither.
    pub fn step_back(&mut self, cx: &mut Context<Self>) -> bool {
        if self.is_dragging() {
            // It goes back to where it was.
            if let Some(held) = self.press.take().and_then(|press| press.held) {
                self.marks[held.mark].line = held.line;
            }
            cx.notify();
            return true;
        }
        let had_field = self.field.is_some();
        let steps_back = self.close_field(cx) || self.is_noting;
        if steps_back && !had_field {
            self.set_noting(false, cx);
        }
        steps_back
    }

    /// The place in the picture that is nearest to one in the window.
    fn within(&self, at: Point<Pixels>) -> Point<f32> {
        let at = self.in_picture(at);
        point(at.x.clamp(0.0, self.item.width as f32), at.y.clamp(0.0, self.item.height as f32))
    }

    /// As [`Self::within`], but it may be beside the picture.
    fn in_picture(&self, at: Point<Pixels>) -> Point<f32> {
        (at.map(f32::from) - self.view.at).map(|along| along / self.view.scale)
    }

    /// The marks where they are in the window.
    fn shapes(&self) -> Vec<Shape> {
        self.shapes_in(self.shown())
    }

    fn shapes_in(&self, view: View) -> Vec<Shape> {
        let picture = self.place(view).map(f32::from);
        self.marks.iter().map(|mark| Shape::new(mark, view, picture, 1.0)).collect()
    }

    fn set_marks(&mut self, marks: Vec<Mark>, cx: &mut Context<Self>) {
        // The words of those that are still there stay where they are.
        let place = |mark: &Mark| {
            let at = self.marks.iter().position(|old| old.line == mark.line)?;
            self.places.get(at).copied().flatten()
        };
        self.places = marks.iter().map(place).collect();
        self.marks = marks;
        (self.said, self.over) = (None, None);
        self.keep(cx);
        cx.notify();
    }

    fn keep(&mut self, cx: &mut Context<Self>) {
        self.id.get_or_insert_with(|| notes::id_of(&self.item));
        cx.emit(Marked);
    }

    pub fn item(&self) -> &LightboxItem {
        &self.item
    }

    pub fn id(&self) -> &str {
        self.id.as_deref().unwrap_or_default()
    }

    pub fn marks(&self) -> &[Mark] {
        &self.marks
    }

    pub fn is_done_noting(&self) -> bool {
        self.is_noting && !self.marks.is_empty()
    }

    fn number_of(&self, mark: usize) -> usize {
        Mark::numbers(&self.marks[..=mark], self.first)[mark]
    }

    /// The notes before these in the message are as many now.
    pub fn count_from(&mut self, first: usize, cx: &mut Context<Self>) {
        if self.first != first {
            self.first = first;
            cx.notify();
        }
    }

    fn remember(&mut self, before: Vec<Mark>) {
        self.past.push(before);
        self.undone.clear();
    }

    /// Something else than its words was changed, maybe while these are written: what was written
    /// until then is undone after it, and what is written from now on before.
    fn take_step(&mut self, before: Vec<Mark>, cx: &mut Context<Self>) {
        if let Some(field) = &mut self.field {
            let written = field.before.replace(self.marks.clone()).filter(|written| *written != before);
            field.input.update(cx, |input, _| input.forget_undo());
            if let Some(written) = written {
                self.remember(written);
            }
        }
        self.remember(before);
    }

    /// They are on their way into the message and forgotten then, so none may change until that is
    /// done, or the change would be lost.
    fn is_putting(&self) -> bool {
        matches!(self.leaving, Some((Way::Put, _)))
    }

    fn add(&mut self, line: Vec<Point<f32>>, cx: &mut Context<Self>) {
        if line.is_empty() || self.is_putting() {
            return;
        }
        self.remember(self.marks.clone());
        let mark = Mark { line, note: String::new(), number: None };
        self.set_marks([self.marks.as_slice(), &[mark]].concat(), cx);
        self.open_field(self.marks.len() - 1, true, cx);
    }

    fn remove(&mut self, mark: usize, cx: &mut Context<Self>) {
        if self.is_putting() {
            return;
        }
        self.close_field(cx);
        let before = self.marks.clone();
        self.remember(before.clone());
        let others = before.into_iter().enumerate().filter(|(at, _)| *at != mark);
        self.set_marks(others.map(|(_, mark)| mark).collect(), cx);
    }

    fn undo(&mut self, cx: &mut Context<Self>) {
        if self.is_putting() || self.is_dragging() {
            return;
        }
        self.close_field(cx);
        if let Some(before) = self.past.pop() {
            self.undone.push(self.marks.clone());
            self.set_marks(before, cx);
        }
    }

    fn redo(&mut self, cx: &mut Context<Self>) {
        if self.is_putting() || self.is_dragging() {
            return;
        }
        self.close_field(cx);
        if let Some(after) = self.undone.pop() {
            self.past.push(self.marks.clone());
            self.set_marks(after, cx);
        }
    }

    fn open_field(&mut self, mark: usize, is_new: bool, cx: &mut Context<Self>) {
        if self.is_putting() {
            return;
        }
        let (th, ask) = (self.th, self.ask());
        let is_removal = self.marks[mark].is_removal();
        // What is typed takes its place.
        let note = if is_removal { String::new() } else { self.marks[mark].note.clone() };
        let can_say_remove = note.trim().is_empty() && !is_removal;
        let input = cx.new(|cx| {
            let mut input = KarasTextInput::new(cx, ask, true, true);
            input.max_visible_lines = Some(4);
            input.apply_theme(&th);
            input.set_text(note, cx);
            input
        });
        let heard = cx.subscribe(&input, |this, input, event, cx| match event {
            InputEvent::Changed(_) => {
                // At once, so that nothing that closes it loses any.
                if let Some(field) = &mut this.field {
                    field.can_say_remove = false;
                    this.marks[field.mark].note = input.read(cx).text().to_string();
                    this.said = None;
                    this.show_removal(cx);
                    this.keep(cx);
                }
            }
            InputEvent::NothingToDelete => this.say_remove(cx),
            InputEvent::Submitted(_) => {
                this.close_field(cx);
            }
            InputEvent::NothingToUndo => this.undo(cx),
            _ => {}
        });
        let before = (!is_new).then(|| self.marks.clone());
        self.field = Some(Field { mark, input, before, is_listed: false, least: None, can_say_remove, _heard: heard });
        self.show_removal(cx);
        cx.notify();
    }

    /// Asks for what is marked to go, in place of words.
    fn say_remove(&mut self, cx: &mut Context<Self>) {
        let Some(field) = self.field.as_mut().filter(|field| field.can_say_remove) else { return };
        field.can_say_remove = false;
        let (mark, before) = (field.mark, self.marks.clone());
        self.marks[mark].note = notes::remove_this(self.lang).to_string();
        self.said = None;
        self.take_step(before, cx);
        self.show_removal(cx);
        self.keep(cx);
        cx.notify();
    }

    /// The field says so while nothing is written in it.
    fn show_removal(&mut self, cx: &mut Context<Self>) {
        let (ask, th) = (self.ask(), self.th);
        let Some(field) = &self.field else { return };
        let mark = &self.marks[field.mark];
        let removal = mark.is_removal().then(|| mark.note.clone());
        field.input.update(cx, |input, cx| {
            input.placeholder_color = if removal.is_some() { th.danger } else { with_alpha(th.muted_fg, 0.72) };
            input.placeholder = removal.map_or(ask.into(), Into::into);
            cx.notify();
        });
    }

    /// Ends writing a note, if one is written. What it says stays.
    fn close_field(&mut self, cx: &mut Context<Self>) -> bool {
        let old = self.room();
        let Some(field) = self.field.take() else { return false };
        self.settle(old, cx);
        if let Some(before) = field.before.filter(|before| *before != self.marks) {
            self.remember(before);
        }
        cx.notify();
        true
    }

    /// Makes the picture that goes out, and then does with it what was asked.
    fn hand_out(&mut self, way: Way, cx: &mut Context<Self>) {
        self.close_field(cx);
        if self.marks.is_empty() || self.leaving.is_some() {
            return;
        }
        let out = Outgoing {
            item: self.item.clone(),
            marks: self.marks.clone(),
            first: self.first,
            th: self.th,
            lang: self.lang,
            renderer: cx.svg_renderer(),
        };
        let drawing = cx.spawn(async move |this, cx| {
            let saved = cx.background_spawn(async move { out.save() }).await;
            let _ = this.update(cx, |this, cx| {
                this.leaving = None;
                let lang = this.lang;
                match (saved, way) {
                    (Some((notes, picture)), Way::Copy) => {
                        notes::copy(notes, &picture, cx);
                        this.say(tr(lang, "Copied", "已复制"), cx);
                    }
                    (Some((notes, _)), Way::Put) => cx.emit(notes),
                    (None, _) => {
                        let failed = tr(lang, "The picture could not be made. Your marks are still here.", "图片没能生成，标注都还在。");
                        this.say(failed, cx);
                    }
                }
            });
        });
        self.leaving = Some((way, drawing));
        cx.notify();
    }

    pub fn say(&mut self, what: &'static str, cx: &mut Context<Self>) {
        self.said = Some(what);
        cx.notify();
    }

    /// They are in a message now.
    pub fn forget(&mut self, cx: &mut Context<Self>) {
        (self.past, self.undone) = Default::default();
        self.set_marks(Vec::new(), cx);
    }

    fn button(&self, id: &'static str) -> gpui::Stateful<gpui::Div> {
        let th = self.th;
        bare_button(id)
            .text_color(th.muted_fg)
            .hover(move |s| s.bg(with_alpha(th.fg, 0.10)).text_color(th.fg))
    }

    fn controls(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (th, lang) = (self.th, self.lang);
        let button = |id: &'static str, tip: &'static str, key: Option<&'static str>| {
            self.button(id).tooltip(tooltip_view(tip, key, th))
        };
        let icon = |path: &'static str| svg_icon(path, 14.0, th.muted_fg);
        let notes = match self.marks.len() {
            0 => tr(lang, "Notes", "批注").to_string(),
            count => format!("{} {count}", tr(lang, "Notes", "批注")),
        };
        let percent = 100.0 * self.view.scale / self.room().fit_scale();
        over_picture(div(), 9.0, th)
            .key("viewer-controls")
            .absolute()
            .top(px(12.0))
            .right(px(12.0))
            .occlude()
            .p(px(2.0))
            .flex()
            .items_center()
            .gap(px(1.0))
            .child(
                button("viewer-notes", tr(lang, "Mark it up for the agent", "标注给智能体看"), None)
                    .px(px(8.0))
                    .gap(px(5.0))
                    .when(self.is_noting, |d| d.bg(th.selected).text_color(th.fg))
                    .on_click(cx.listener(|this, _, _, cx| this.set_noting(!this.is_noting, cx)))
                    .child(svg_icon("icons/pencil.svg", 12.5, if self.is_noting { th.fg } else { th.muted_fg }))
                    .child(notes),
            )
            .child(
                button("viewer-out", tr(lang, "Zoom out", "缩小"), Some("−"))
                    .when(self.is_fitted(), |d| d.opacity(0.4))
                    .on_click(cx.listener(|this, _, _, cx| this.step(1.0 / STEP, cx)))
                    .child(icon("icons/minus.svg")),
            )
            .child(
                button("viewer-fit", tr(lang, "Fit to window", "适合窗口"), Some("0"))
                    .w(px(48.0))
                    .on_click(cx.listener(|this, _, _, cx| this.fit(cx)))
                    .child(format!("{percent:.0}%")),
            )
            .child(
                button("viewer-in", tr(lang, "Zoom in", "放大"), Some("+"))
                    .on_click(cx.listener(|this, _, _, cx| this.step(STEP, cx)))
                    .child(icon("icons/plus.svg")),
            )
            .when_some(self.item.source_path.clone(), |d, path| {
                let tip = tr(lang, "Open in its app", "用默认应用打开");
                d.child(
                    button("viewer-open", tip, None)
                        .px(px(8.0))
                        .on_click(move |_, _, _| opening::open(Kind::Named, &path))
                        .child(tr(lang, "Open", "打开")),
                )
            })
            .child(
                button("viewer-close", tr(lang, "Close", "关闭"), Some("esc"))
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(DismissEvent)))
                    .child(icon("icons/x.svg")),
            )
    }
}

/// What the pointer looks like on a mark, or while it drags one.
fn cursor_of(grip: Grip, on_all: CursorStyle) -> CursorStyle {
    match grip {
        Grip::All => on_all,
        Grip::Corner { right, bottom } if right == bottom => CursorStyle::ResizeUpLeftDownRight,
        Grip::Corner { .. } => CursorStyle::ResizeUpRightDownLeft,
    }
}

fn bare_button(id: &'static str) -> gpui::Stateful<gpui::Div> {
    div()
        .key(id)
        .h(px(26.0))
        .min_w(px(26.0))
        .flex_shrink_0()
        .rounded(px(6.0))
        .flex()
        .items_center()
        .justify_center()
        .cursor(CursorStyle::PointingHand)
        .text_size(px(12.0))
        .active(|s| s.opacity(0.68))
}

/// Paints the whole picture where nothing better was drawn, and that where it was.
fn paint(
    whole: &Arc<RenderImage>,
    place: Bounds<Pixels>,
    drawn: Option<(Arc<RenderImage>, Bounds<Pixels>)>,
    window: &mut Window,
) {
    // Cut off by a mask: GPUI cuts pictures between their pixels, which are large once zoomed.
    let mut paint = |image: &Arc<RenderImage>, at: Bounds<Pixels>, mask: Bounds<Pixels>| {
        if mask.size.width > px(0.0) && mask.size.height > px(0.0) {
            window.with_content_mask(Some(ContentMask { bounds: mask }), |window| {
                let _ = window.paint_image(at, at, Default::default(), image.clone(), 0, false);
            });
        }
    };
    let Some((image, at)) = drawn else { return paint(whole, place, place) };
    // Not below it: what is half clear would be seen twice.
    let (left, right) = (place.left(), place.right());
    let across = |from: Pixels, to: Pixels, top: Pixels, bottom: Pixels| {
        Bounds::from_corners(point(from, top), point(to, bottom))
    };
    // Less than a pixel is only rounding.
    let near = |a: Pixels, b: Pixels| if (a - b).abs() < px(1.0) { b } else { a };
    let (top, bottom) = (near(at.top(), place.top()), near(at.bottom(), place.bottom()));
    paint(whole, place, across(left, right, place.top(), top));
    paint(whole, place, across(left, right, bottom, place.bottom()));
    paint(whole, place, across(left, near(at.left(), left), top, bottom));
    paint(whole, place, across(near(at.right(), right), right, top, bottom));
    paint(&image, at, at);
}

impl Render for PictureViewer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.follow_window(window, cx);
        self.arrange(window, cx);
        let th = self.th;
        let view = self.shown();
        if self.glide.is_some_and(|(_, since)| since.elapsed() >= GLIDE) {
            self.glide = None;
        } else if self.glide.is_some() {
            window.request_animation_frame();
        }
        let place = self.place(view);
        let drawn = self.drawn.as_ref().map(|Drawn { image, part }| {
            let pixels = self.pixels_per_point;
            let origin = view.at + part.of.origin.map(|along| along * view.scale);
            let is_exact = (part.density / (view.scale * pixels) - 1.0).abs() < 0.001;
            let at = if is_exact {
                // One of its pixels for each of the screen.
                let origin = origin.map(|along| px((along * pixels).round() / pixels));
                Bounds::new(origin, image.size(0).map(|long| px(long.0 as f32 / pixels)))
            } else {
                Bounds::new(origin.map(px), part.of.size.map(|long| px(long * view.scale)))
            };
            (image.clone(), at)
        });
        let (whole, numbers) = (self.whole.clone(), Mark::numbers(&self.marks, self.first));
        let is_held = self.press.is_some();
        let held = self.press.as_ref().and_then(|press| press.held.as_ref().filter(|_| press.moved));
        let grabs = match held {
            Some(held) => Some(cursor_of(held.grip, CursorStyle::ClosedHand)),
            None => (is_held && !self.is_fitted() && !self.is_noting).then_some(CursorStyle::ClosedHand),
        };
        let shapes = if self.is_noting { self.shapes() } else { Vec::new() };
        let field = self.field_view(&shapes, cx);
        let words = self.words_view(&shapes, window, cx);
        let hidden_words = self.hidden_words_view(&shapes, window, cx);
        let notes = self.notes_view(cx);
        let has_bar = self.is_noting && !self.is_listed();
        let lit: Vec<_> = (0..shapes.len()).map(|mark| self.is_lit(mark)).collect();
        let line: Vec<_> =
            self.line.iter().map(|at| view.at + at.map(|along| along * view.scale)).collect();
        // Beside the picture too, and outside of the window.
        let this = cx.entity();
        let picture = canvas(
            |_, _, _| {},
            move |_, (), window, cx| {
                paint(&whole, place, drawn, window);
                // What is talked about is above the others.
                let marks = || shapes.iter().zip(&lit).zip(numbers.iter().copied());
                for is_lit in [false, true] {
                    marks().filter(|((_, lit), _)| **lit == is_lit).for_each(|((shape, _), number)| {
                        if is_lit {
                            shape.paint_corners(window);
                        }
                        shape.paint(number, is_lit, window, cx);
                    });
                }
                notes::paint_line(&line, 1.0, window);
                if !is_held {
                    return;
                }
                if let Some(cursor) = grabs {
                    window.set_window_cursor_style(cursor);
                }
                let that = this.clone();
                window.on_mouse_event(move |to: &MouseMoveEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture {
                        that.update(cx, |this, cx| this.on_drag(to, cx));
                    }
                });
                window.on_mouse_event(move |up: &MouseUpEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture && up.button == MouseButton::Left {
                        this.update(cx, |this, cx| this.on_release(up, cx));
                    }
                });
            },
        );
        let over = div()
            .key("viewer-picture")
            .absolute()
            .left(place.left())
            .top(place.top())
            .w(place.size.width)
            .h(place.size.height)
            // One as light or dark as what is behind it would have no end.
            .when(self.item.drawing.is_none(), |d| d.border_1().border_color(with_alpha(th.fg, 0.10)))
            .when(!self.is_fitted(), |d| d.cursor(CursorStyle::OpenHand))
            .when(self.is_noting, |d| {
                d.cursor(match self.over.map(|over| over.at) {
                    Some(At::Mark(grip)) => cursor_of(grip, CursorStyle::PointingHand),
                    Some(At::Around) | None => CursorStyle::Crosshair,
                    Some(_) => CursorStyle::PointingHand,
                })
                    .on_mouse_move(cx.listener(|this, to: &MouseMoveEvent, _, cx| this.hover_picture(to.position, cx)))
                    .on_hover(cx.listener(|this, is_over: &bool, _, cx| {
                        // It may be on its words or a number at the right by now.
                        let is_here = this.over.is_some_and(|over| matches!(over.at, At::Mark(_) | At::Around));
                        if !is_over && is_here && !this.is_dragging() {
                            this.hover(None, cx);
                        }
                    }))
            });
        // Nothing shines through, which would look like dirt around a drawing.
        let ground = with_alpha(th.code_bg, 1.0);
        // The bar needs more than a name: from the buttons of the window to the controls.
        let is_wide = self.window.width > px(1180.0);
        let (left, right) = match has_bar {
            false if self.is_listed() => (84.0, self.sides().1),
            false => (240.0, 240.0),
            true if is_wide => (330.0, 330.0),
            true => (84.0, 330.0),
        };
        let title = div()
            .absolute()
            .top(px(12.0))
            .left(px(left))
            .right(px(right))
            // As high as the controls beside it.
            .h(px(if has_bar { 32.0 } else { 30.0 }))
            .flex()
            .items_center()
            .justify_center()
            .when(has_bar, |d| d.child(self.notes_bar(cx)))
            .when(!has_bar, |d| d.child(
                div()
                    .px(px(10.0))
                    .py(px(4.0))
                    .rounded(px(7.0))
                    .bg(with_alpha(th.code_bg, 0.94))
                    .text_size(px(12.5))
                    .text_color(th.muted_fg)
                    .truncate()
                    .child(self.item.title.clone()),
            ));
        let viewer = div()
            .key("viewer")
            .key_context("KarasPicture")
            .track_focus(&self.focus)
            .absolute()
            .inset_0()
            .overflow_hidden()
            .bg(ground)
            .on_key_down(cx.listener(Self::on_key))
            .on_action(cx.listener(Self::on_command))
            .when(self.is_noting, |d| {
                d.on_action(cx.listener(|this, _: &InputUndo, _, cx| this.undo(cx)))
                    .on_action(cx.listener(|this, _: &InputRedo, _, cx| this.redo(cx)))
            })
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_press))
            .on_scroll(cx.listener(Self::on_scroll))
            .on_pinch(cx.listener(Self::on_pinch))
            .child(picture.absolute().inset_0())
            .child(over)
            .children(words)
            .children(field)
            .children(hidden_words)
            .children(notes)
            .child(title)
            .child(self.controls(cx));
        modal_backdrop_fade("viewer-fade", viewer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn room(picture: (f32, f32)) -> Room {
        Room {
            window: size(1440.0, 900.0),
            sides: (MARGIN, MARGIN),
            picture: size(picture.0, picture.1),
            actual: 0.5,
        }
    }

    #[test]
    fn what_is_drawn_has_a_limit_and_holds_all_that_is_seen() {
        for picture in [(1200.0, 200.0), (9000.0, 6000.0), (1200.0, 16000.0), (16.0, 16.0)] {
            for window in [size(1440.0, 900.0), size(3008.0, 1692.0), size(500.0, 300.0)] {
                let room = Room { window, ..room(picture) };
                let mut view = room.fit();
                for _ in 0..12 {
                    let part = Part::needed(&room, view, 2.0);
                    let pixels = part.pixels();
                    assert!(pixels.width.max(pixels.height) <= 8192, "{part:?}");
                    assert!(u64::from(pixels.width) * u64::from(pixels.height) < 17 << 20);
                    let seen = room.seen(view, 0.0);
                    assert!(part.does_for(&part, &seen), "{part:?} lacks some of {seen:?}");
                    view = room.zoom(view.scale * 1.5, Anchor::new(view, point(window.width, 0.0)));
                }
            }
        }
    }
}

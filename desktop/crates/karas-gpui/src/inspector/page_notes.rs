//! Notes on the page in the browser, as on a phone: a click takes what is there, a drag draws around
//! something, and the words are written beside it. They are in the draft of the composer from the
//! first mark on, as pictures of what was seen, see `app/page_notes.rs`.
//!
//! All of it is drawn by Karas over the page, which gets no click and no key meanwhile. The page only
//! answers what is where, and may lie about that.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use futures::channel::oneshot;
use futures::future::{self, Either};
use gpui::{
    AnyElement, Bounds, Context, CursorStyle, DispatchPhase, Entity, EventEmitter, FocusHandle, Focusable,
    FontWeight, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point,
    SharedString, Task, Window, canvas, div, point, prelude::*, px, size,
};
use karas_core::review::page::{Found, OnPage, PageSays, PlaceOn, one_line, page_name, without_anchor};
use karas_core::review::review_drafts::{NoteMark, NotedPicture};
use karas_core::system::i18n::{Lang, tr};

use super::browser::BrowserPane;
use super::web_page::{MARKUP, PageState, call, decoded};
use crate::content::rich_media::LightboxItem;
use crate::picture::notes::{DRAWN, Grip, Mark, PICKED, Shape, paint_line};
use crate::picture::noting::{
    BUTTON, CARET, DISC, Extent, LINE_HEIGHT, LONG, MOST_WIDE, PAD, SHORT, SIDES, TEXT, over_picture, shortened,
};
use crate::picture::placing::{Areas, Needed, Place, arrange};
use crate::picture::{View, cursor_of};
use crate::platform::keys;
use crate::ui::components::{InputRedo, InputUndo, svg_icon};
use crate::ui::mark::Key;
use crate::ui::motion::tooltip_view;
use crate::ui::note_field::{NoteEvent, NoteField, NoteKind, Steps, disc, is_removal};
use crate::ui::theme::with_alpha;

/// How long the page has to answer.
const PATIENCE: Duration = Duration::from_secs(2);
/// How often it is made sure that the page still tells of its marks.
const LOOK: Duration = Duration::from_secs(1);
/// Points of a drawn line that are closer look the same.
const APART: f32 = 2.5;
const EDGE: f32 = 8.0;

pub enum PageEvent {
    /// Someone wants to write on the page: [`BrowserPane::begin_noting`] with what there is already.
    Begin,
    /// The marks are others now.
    Marked,
    /// What was written is for the message, which comes next.
    Done,
}

impl EventEmitter<PageEvent> for BrowserPane {}

/// What was seen of a page as something was marked.
pub struct Shot {
    id: String,
    /// The address, as the page is told apart by, and how the picture is called.
    url: String,
    name: String,
    pub item: LightboxItem,
    /// How large it was on the screen.
    size: [f32; 2],
}

#[derive(Clone)]
pub struct PageMark {
    id: String,
    /// What it is on. Nothing if it was moved in the picture, and is only there.
    on: Option<OnPage>,
    /// What was drawn, where it was as the picture was taken. Empty if something was clicked.
    line: Vec<Point<f32>>,
    /// As the draft has it, for as long as it isn't moved: worked out again it would seem to be.
    kept: Option<Vec<[f32; 2]>>,
    note: String,
    /// The one it was sent with, if it was.
    number: Option<usize>,
    shot: Arc<Shot>,
}

impl PartialEq for PageMark {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
            && self.note == other.note
            && self.line == other.line
            && self.on == other.on
            && self.shot.id == other.shot.id
    }
}

/// A mark that is dragged, and how its line was before.
struct Held {
    mark: usize,
    grip: Grip,
    line: Vec<Point<f32>>,
}

struct Press {
    at: Point<f32>,
    moved: bool,
    held: Option<Held>,
}

struct Field {
    mark: usize,
    note: Entity<NoteField>,
    /// How wide its words were at first. It gets no narrower while one writes.
    least: Option<f32>,
    _heard: gpui::Subscription,
}

/// What is to be marked.
enum What {
    Click(Point<f32>),
    /// Drawn, by its points.
    Line(Vec<Point<f32>>),
    /// What was chosen with keys.
    Pointed,
}

pub struct Noting {
    marks: Vec<PageMark>,
    /// Their numbers in the message, which may have other pictures as well.
    numbers: Vec<usize>,
    /// Where the things of the marks are, as the page said last.
    places: HashMap<String, Option<PlaceOn>>,
    spots: HashMap<String, Place>,
    steps: Steps<Vec<PageMark>>,
    field: Option<Field>,
    pointed: Option<(String, PlaceOn)>,
    /// The page is being asked what the pointer is on, and where that went since.
    is_asked: bool,
    asks_next: Option<Point<f32>>,
    /// The mark that the pointer is on.
    over: Option<usize>,
    press: Option<Press>,
    line: Vec<Point<f32>>,
    asks: HashMap<u64, oneshot::Sender<Option<Box<Found>>>>,
    asked: u64,
    making: Option<Task<()>>,
    /// The page answered since it was loaded.
    is_there: bool,
    focus: FocusHandle,
    wants_focus: bool,
    said: Option<&'static str>,
    _looks: Task<()>,
}

/// What a mark is on that Karas can't see into: what is shown in there may be something else by now.
fn is_closed(on: &OnPage) -> bool {
    let tag = on.thing.tag.split(['#', '.', '[']).next().unwrap_or_default();
    matches!(tag, "iframe" | "canvas" | "video" | "embed" | "object")
}

fn bounds_of(place: PlaceOn) -> Bounds<f32> {
    Bounds::new(point(place.x, place.y), size(place.width, place.height))
}

impl PageMark {
    fn from_note(mark: &NoteMark, shot: &Arc<Shot>) -> Self {
        let [wide, high] = shot.size;
        let line = mark.line.iter().map(|[x, y]| point(x * wide, y * high));
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            on: mark.on.clone(),
            line: if mark.is_box { Vec::new() } else { line.collect() },
            kept: Some(mark.line.clone()),
            note: mark.text.clone(),
            number: mark.number,
            shot: shot.clone(),
        }
    }

    fn to_note(&self) -> NoteMark {
        let [wide, high] = self.shot.size;
        let is_box = self.line.is_empty();
        let line = match &self.on {
            Some(on) if is_box => {
                let [x, y, width, height] = on.at;
                vec![point(x, y), point(x + width, y + height)]
            }
            _ => self.line.clone(),
        };
        let within = |at: &Point<f32>| [(at.x / wide).clamp(0.0, 1.0), (at.y / high).clamp(0.0, 1.0)];
        NoteMark {
            line: self.kept.clone().unwrap_or_else(|| line.iter().map(within).collect()),
            text: self.note.clone(),
            number: self.number,
            on: self.on.clone(),
            is_box,
        }
    }

    /// Its line, or the corners of its box, where its thing is now.
    fn line_at(&self, place: PlaceOn) -> Vec<Point<f32>> {
        match &self.on {
            Some(on) if !self.line.is_empty() => {
                let by = point(place.x - on.at[0], place.y - on.at[1]);
                self.line.iter().map(|at| *at + by).collect()
            }
            _ => vec![point(place.x, place.y), bounds_of(place).bottom_right()],
        }
    }

    /// The same in a picture that was taken with its thing at `place`.
    fn moved_to(&mut self, shot: &Arc<Shot>, place: PlaceOn) {
        self.line = if self.line.is_empty() { Vec::new() } else { self.line_at(place) };
        if let Some(on) = &mut self.on {
            on.at = [place.x, place.y, place.width, place.height];
        }
        (self.shot, self.kept) = (shot.clone(), None);
    }

    fn is_removal(&self) -> bool {
        is_removal(&self.note)
    }
}

impl Noting {
    fn place(&self, mark: &PageMark) -> Option<PlaceOn> {
        self.places.get(&mark.id).copied().flatten()
    }
}

impl BrowserPane {
    fn here(&self) -> &str {
        without_anchor(&self.page.url)
    }

    #[cfg(test)]
    pub fn web_page(&self) -> super::web_page::WebPage {
        self.web.clone()
    }

    pub fn is_noting(&self) -> bool {
        self.noting.is_some()
    }

    /// Whose message notes would be for. Nobody else gets those that are being written.
    pub fn set_desk(&mut self, desk: Option<String>, cx: &mut Context<Self>) {
        if self.desk != desk {
            self.end_noting(cx);
            self.desk = desk;
            cx.notify();
        }
    }

    pub fn desk(&self) -> Option<&str> {
        self.desk.as_deref()
    }

    /// Goes on with the notes on pages that the message has.
    pub fn begin_noting(&mut self, pictures: Vec<(NotedPicture, LightboxItem)>, cx: &mut Context<Self>) {
        if self.desk.is_none() {
            return;
        }
        let marks = pictures.into_iter().flat_map(|(picture, item)| {
            // How large it was isn't kept, but how wide is in its name, and its shape is that of the picture.
            let wide = picture.name.rsplit(" · ").next().and_then(|px| px.strip_suffix(" px")?.parse().ok());
            let wide: f32 = wide.unwrap_or(item.width as f32);
            let high = wide * item.height as f32 / item.width.max(1) as f32;
            let url = picture.page.clone().unwrap_or_default();
            let shot = Arc::new(Shot { id: picture.id.clone(), url, name: picture.name.clone(), item, size: [wide, high] });
            picture.marks.iter().map(|mark| PageMark::from_note(mark, &shot)).collect::<Vec<_>>()
        });
        let looks = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(PATIENCE).await;
            let _ = this.update(cx, |this, cx| {
                if this.noting.as_ref().is_some_and(|noting| !noting.is_there) {
                    this.end_noting(cx);
                    this.trouble = Some(tr(this.lang, "This page can't be written on.", "这个页面不能批注。"));
                    cx.notify();
                }
            });
            loop {
                cx.background_executor().timer(LOOK).await;
                // It may have been loaded again so fast that nobody noticed.
                if this.update(cx, |this, _| this.web.run(&MARKUP)).is_err() {
                    break;
                }
            }
        });
        self.noting = Some(Noting {
            marks: marks.collect(),
            numbers: Vec::new(),
            places: HashMap::new(),
            spots: HashMap::new(),
            steps: Steps::default(),
            field: None,
            pointed: None,
            is_asked: false,
            asks_next: None,
            over: None,
            press: None,
            line: Vec::new(),
            asks: HashMap::new(),
            asked: 0,
            making: None,
            is_there: false,
            focus: cx.focus_handle(),
            wants_focus: true,
            said: None,
            _looks: looks,
        });
        self.trouble = None;
        self.web.run(&MARKUP);
        self.watch();
        cx.emit(PageEvent::Marked);
        cx.notify();
    }

    /// The page is as it always is from now on. What was written is in the message already.
    pub fn end_noting(&mut self, cx: &mut Context<Self>) {
        if self.noting.take().is_some() {
            self.web.run(&call("off()"));
            cx.notify();
        }
    }

    /// Leaves the note that is written, or else the taking of notes. `false` if it does neither.
    pub fn step_back(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(noting) = &mut self.noting else { return false };
        if noting.press.take().is_some() {
            noting.line.clear();
            cx.notify();
        } else if !self.close_field(cx) {
            self.end_noting(cx);
        }
        true
    }

    pub fn noting_has_keys(&self, window: &Window, cx: &gpui::App) -> bool {
        self.noting.as_ref().is_some_and(|noting| {
            let field = noting.field.as_ref().is_some_and(|field| field.note.focus_handle(cx).is_focused(window));
            field || noting.focus.is_focused(window)
        })
    }

    pub(super) fn focus_noting(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(noting) = &mut self.noting else { return };
        if !std::mem::take(&mut noting.wants_focus) {
            return;
        }
        let focus = noting.field.as_ref().map_or_else(|| noting.focus.clone(), |field| field.note.focus_handle(cx));
        window.focus(&focus, cx);
    }

    /// The pictures that the marks are in, in the order of these. One of the page as it was is there
    /// twice if another is between its marks, as the numbers go on from picture to picture.
    pub fn noted(&self) -> Vec<(NotedPicture, LightboxItem)> {
        let Some(noting) = &self.noting else { return Vec::new() };
        let mut all: Vec<(NotedPicture, LightboxItem)> = Vec::new();
        for group in noting.marks.chunk_by(|a, b| a.shot.id == b.shot.id) {
            let shot = &group[0].shot;
            let again = all.iter().filter(|(picture, _)| picture.id.split('~').next() == Some(&shot.id)).count();
            let id = if again == 0 { shot.id.clone() } else { format!("{}~{again}", shot.id) };
            let picture = NotedPicture {
                id,
                name: shot.name.clone(),
                title: shot.item.title.clone(),
                source_path: None,
                size: [shot.item.width, shot.item.height],
                drawn_from: None,
                page: Some(shot.url.clone()),
                marks: group.iter().map(PageMark::to_note).collect(),
            };
            all.push((picture, shot.item.clone()));
        }
        all
    }

    /// The numbers that the marks have in the message, in the order of [`Self::noted`].
    pub fn set_numbers(&mut self, numbers: Vec<usize>, cx: &mut Context<Self>) {
        if let Some(noting) = self.noting.as_mut().filter(|noting| noting.numbers != numbers) {
            noting.numbers = numbers;
            cx.notify();
        }
    }

    /// Asks the page to tell where the things of the marks on it are, for as long as it is marked up.
    fn watch(&self) {
        let Some(noting) = &self.noting else { return };
        let here = self.here();
        let marks = noting.marks.iter().filter(|mark| mark.shot.url == here);
        let marks: Vec<_> = marks
            .filter_map(|mark| {
                let on = mark.on.as_ref()?;
                Some(serde_json::json!({ "id": mark.id, "selector": on.thing.selector, "signs": on.signs }))
            })
            .collect();
        self.web.run(&call(&format!("watch({})", serde_json::Value::from(marks))));
    }

    /// The page is another one now, or was loaded again.
    pub(super) fn page_changed(&mut self, cx: &mut Context<Self>) {
        let Some(noting) = &mut self.noting else { return };
        noting.places.clear();
        (noting.pointed, noting.is_asked, noting.asks_next) = (None, false, None);
        self.web.run(&MARKUP);
        self.watch();
        cx.notify();
    }

    pub(super) fn heard(&mut self, said: &str, cx: &mut Context<Self>) {
        // Any page can speak at any time.
        let Some(noting) = &mut self.noting else { return };
        let Some(said) = PageSays::read(said) else { return };
        noting.is_there = true;
        match said {
            PageSays::Started => {
                noting.places.clear();
                return self.watch();
            }
            PageSays::Found(ask, found) => {
                if let Some(answer) = noting.asks.remove(&ask) {
                    let _ = answer.send(found);
                }
                return;
            }
            PageSays::Places(places) => {
                // Only of what was asked for.
                let known = |id: &String| noting.marks.iter().any(|mark| mark.id == *id);
                noting.places = places.into_iter().filter(|(id, _)| known(id)).collect();
            }
            PageSays::Pointed(pointed) => {
                noting.is_asked = false;
                noting.pointed = pointed.filter(|_| noting.over.is_none() && noting.press.is_none());
                if let Some(next) = noting.asks_next.take() {
                    self.point_at(next);
                }
            }
        }
        cx.notify();
    }

    /// Asks what is there, once it has said so of the place before.
    fn point_at(&mut self, at: Point<f32>) {
        let Some(noting) = &mut self.noting else { return };
        if noting.is_asked {
            noting.asks_next = Some(at);
            return;
        }
        noting.is_asked = true;
        self.web.run(&call(&format!("point({}, {})", at.x, at.y)));
    }

    /// Marks something, or moves the mark `old` to it.
    fn mark(&mut self, what: What, old: Option<usize>, cx: &mut Context<Self>) {
        let (web, area) = (self.web.clone(), self.area.size.map(f32::from));
        let Some(noting) = self.noting.as_mut().filter(|noting| noting.making.is_none()) else { return };
        let id = old.map_or_else(|| uuid::Uuid::new_v4().to_string(), |old| noting.marks[old].id.clone());
        noting.asked += 1;
        let (ask, quoted) = (noting.asked, serde_json::Value::from(id.as_str()));
        let (tell, told) = oneshot::channel();
        noting.asks.insert(ask, tell);
        let line = match what {
            What::Click(at) => {
                web.run(&call(&format!("at({ask}, {quoted}, {}, {})", at.x, at.y)));
                Vec::new()
            }
            What::Line(line) => {
                let all = line.iter().fold(Bounds::new(line[0], size(0.0, 0.0)), |all, at| {
                    all.union(&Bounds::new(*at, size(0.0, 0.0)))
                });
                let Bounds { origin, size } = all;
                let all = serde_json::json!({ "x": origin.x, "y": origin.y, "width": size.width, "height": size.height });
                web.run(&call(&format!("over({ask}, {quoted}, {all})")));
                line
            }
            What::Pointed => {
                web.run(&call(&format!("take({ask}, {quoted})")));
                Vec::new()
            }
        };
        let picture = web.picture();
        // The page says these as well, but could say those of another.
        let PageState { url, title, .. } = web.state(&self.page.url);
        let url = without_anchor(&url).to_string();
        let making = cx.spawn(async move |this, cx| {
            let made = {
                let made = async {
                    let found = told.await.ok().flatten();
                    let picture = picture.await.ok();
                    cx.background_spawn(async move { Some((found?, decoded(&picture?)?)) }).await
                };
                let late = cx.background_executor().timer(PATIENCE);
                futures::pin_mut!(made, late);
                match future::select(made, late).await {
                    Either::Left((made, _)) => made,
                    Either::Right(_) => None,
                }
            };
            let _ = this.update(cx, |this, cx| {
                let Some(noting) = &mut this.noting else { return };
                (noting.making, noting.line) = (None, Vec::new());
                noting.asks.remove(&ask);
                let Some((found, render)) = made else {
                    let gone = tr(this.lang, "The page didn't answer. Try again.", "页面没有反应，请再试一次。");
                    noting.said = Some(gone);
                    return cx.notify();
                };
                let pixels = render.size(0).map(|side| side.0 as u32);
                let item = LightboxItem {
                    title: if title.is_empty() { url.clone() } else { one_line(&title, 120) },
                    render,
                    width: pixels.width,
                    height: pixels.height,
                    source_path: None,
                    drawing: None,
                };
                let high = area.width * pixels.height as f32 / pixels.width.max(1) as f32;
                let shot = Shot {
                    id: format!("page-{}", uuid::Uuid::new_v4().simple()),
                    name: page_name(&url, area.width.into()),
                    url,
                    item,
                    size: [area.width, high],
                };
                this.put_mark(id, *found, line, Arc::new(shot), cx);
            });
        });
        noting.making = Some(making);
        (noting.said, noting.pointed) = (None, None);
        cx.notify();
    }

    fn put_mark(&mut self, id: String, found: Found, line: Vec<Point<f32>>, shot: Arc<Shot>, cx: &mut Context<Self>) {
        let Some(noting) = &mut self.noting else { return };
        let before = noting.marks.clone();
        let Found { mut thing, signs, place, .. } = found;
        thing.drawn = !line.is_empty();
        // What is marked already is written about once.
        let is_it = |mark: &PageMark| {
            let on = mark.on.as_ref().filter(|_| mark.line.is_empty() && mark.shot.url == shot.url);
            on.is_some_and(|on| on.thing.selector == thing.selector) && noting.place(mark) == Some(place)
        };
        if let Some(there) = noting.marks.iter().position(|mark| mark.id != id && !thing.drawn && is_it(mark)) {
            if noting.marks.iter().all(|mark| mark.id != id) {
                self.open_field(there, false, cx);
            }
            return;
        }
        let on = Some(OnPage { thing, signs, at: [place.x, place.y, place.width, place.height] });
        let old = noting.marks.iter().position(|mark| mark.id == id);
        noting.places.insert(id.clone(), Some(place));
        let new = PageMark { id, on, line, kept: None, note: String::new(), number: None, shot: shot.clone() };
        let at = match old {
            Some(at) => {
                let PageMark { note, number, .. } = &noting.marks[at];
                let (note, number) = (note.clone(), *number);
                noting.marks[at] = PageMark { note, number, ..new };
                at
            }
            None => {
                noting.marks.push(new);
                noting.marks.len() - 1
            }
        };
        // Those next to it that can be seen in its picture as well are in that now.
        let whole = Bounds::new(Point::default(), size(shot.size[0], shot.size[1]));
        let places = noting.places.clone();
        let seen = |mark: &PageMark| {
            mark.on.as_ref().filter(|on| mark.number.is_none() && mark.shot.url == shot.url && !is_closed(on))?;
            let place = places.get(&mark.id).copied().flatten()?;
            let inside = bounds_of(place).intersect(&whole).size;
            let enough = |inside: f32, all: f32| inside > all.min(24.0) / 2.0;
            (enough(inside.width, place.width) && enough(inside.height, place.height)).then_some(place)
        };
        let (earlier, later) = noting.marks.split_at_mut(at);
        for mark in earlier.iter_mut().rev() {
            let Some(place) = seen(mark) else { break };
            mark.moved_to(&shot, place);
        }
        for mark in &mut later[1..] {
            let Some(place) = seen(mark) else { break };
            mark.moved_to(&shot, place);
        }
        noting.spots.retain(|id, _| *id != noting.marks[at].id);
        self.step(before, cx);
        if old.is_none() {
            self.open_field(at, true, cx);
        }
    }

    /// Something else than the words was changed, maybe while these are written.
    fn step(&mut self, before: Vec<PageMark>, cx: &mut Context<Self>) {
        let Some(noting) = &mut self.noting else { return };
        if let Some(field) = &noting.field {
            field.note.update(cx, |note, cx| note.forget_undo(cx));
        }
        noting.steps.step(before, &noting.marks);
        noting.over = None;
        self.changed(cx);
    }

    fn changed(&mut self, cx: &mut Context<Self>) {
        self.watch();
        cx.emit(PageEvent::Marked);
        cx.notify();
    }

    /// A mark is being moved or made, so that none may go meanwhile.
    fn is_busy(&self) -> bool {
        self.noting.as_ref().is_none_or(|noting| noting.press.is_some() || noting.making.is_some())
    }

    fn remove(&mut self, mark: usize, cx: &mut Context<Self>) {
        if self.is_busy() {
            return;
        }
        self.close_field(cx);
        let Some(noting) = &mut self.noting else { return };
        let before = noting.marks.clone();
        noting.marks.remove(mark);
        self.step(before, cx);
    }

    fn undo(&mut self, cx: &mut Context<Self>) {
        if self.is_busy() {
            return;
        }
        self.close_field(cx);
        let Some(noting) = &mut self.noting else { return };
        if let Some(before) = noting.steps.undo(&noting.marks) {
            (noting.marks, noting.over) = (before, None);
            self.changed(cx);
        }
    }

    fn redo(&mut self, cx: &mut Context<Self>) {
        if self.is_busy() {
            return;
        }
        self.close_field(cx);
        let Some(noting) = &mut self.noting else { return };
        if let Some(after) = noting.steps.redo(&noting.marks) {
            (noting.marks, noting.over) = (after, None);
            self.changed(cx);
        }
    }

    fn open_field(&mut self, mark: usize, is_new: bool, cx: &mut Context<Self>) {
        let (th, lang) = (self.theme, self.lang);
        let Some(noting) = &mut self.noting else { return };
        let ask = tr(lang, "What should change here?", "这里要怎么改？");
        let kind = NoteKind { ask, rows: LONG, can_remove: true };
        let words = &noting.marks[mark].note;
        let note = cx.new(|cx| NoteField::new(words, kind, &th, lang, cx));
        let heard = cx.subscribe(&note, |this, _, event, cx| {
            let Some(noting) = &mut this.noting else { return };
            let Some(mark) = noting.field.as_ref().map(|field| field.mark) else { return };
            match event {
                NoteEvent::Written(words) => {
                    noting.marks[mark].note = words.clone();
                    cx.emit(PageEvent::Marked);
                    cx.notify();
                }
                NoteEvent::Removal(words) => {
                    let before = noting.marks.clone();
                    noting.marks[mark].note = words.clone();
                    this.step(before, cx);
                }
                NoteEvent::Done => {
                    this.close_field(cx);
                }
                NoteEvent::NothingToUndo => this.undo(cx),
            }
        });
        noting.steps.begin((!is_new).then(|| noting.marks.clone()));
        noting.field = Some(Field { mark, note, least: None, _heard: heard });
        (noting.wants_focus, noting.pointed) = (true, None);
        cx.notify();
    }

    /// Ends writing a note, if one is written. What it says stays.
    fn close_field(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(noting) = &mut self.noting else { return false };
        if noting.field.take().is_none() {
            return false;
        }
        noting.steps.end(&noting.marks);
        noting.wants_focus = true;
        cx.notify();
        true
    }

    pub(super) fn theme_noting(&mut self, cx: &mut Context<Self>) {
        let th = self.theme;
        if let Some(field) = self.noting.as_ref().and_then(|noting| noting.field.as_ref()) {
            field.note.update(cx, |note, cx| note.apply_theme(&th, cx));
        }
    }

    /// The marks that can be seen, and how each is drawn. Nothing of them is outside of the page,
    /// wherever that says they are.
    fn shapes(&self) -> Vec<(usize, Shape)> {
        let Some(noting) = &self.noting else { return Vec::new() };
        let whole = Bounds::new(Point::default(), self.area.size.map(f32::from));
        let here = self.here();
        let marks = noting.marks.iter().enumerate().filter(|(_, mark)| mark.shot.url == here);
        let shape = |(at, mark): (usize, &PageMark)| {
            let mut line = mark.line_at(noting.place(mark)?);
            let held = noting.press.as_ref().filter(|press| press.moved).and_then(|press| press.held.as_ref());
            if let Some(held) = held.filter(|held| held.mark == at) {
                line.clone_from(&held.line);
            }
            let is_box = mark.line.is_empty();
            if is_box {
                let seen = Bounds::from_corners(line[0], line[1]).intersect(&whole);
                if seen.size.width <= 0.0 || seen.size.height <= 0.0 {
                    return None;
                }
                line = vec![seen.origin, seen.bottom_right()];
            } else if !line.iter().any(|at| whole.contains(at)) {
                return None;
            }
            let mark = Mark { line, note: String::new(), number: None, on: None, is_box };
            Some((at, Shape::new(&mark, View { scale: 1.0, at: Point::default() }, whole, 1.0)))
        };
        marks.filter_map(shape).collect()
    }

    /// The marks on this page whose things aren't there, or are something else now.
    pub fn lost(&self) -> Vec<usize> {
        let Some(noting) = &self.noting else { return Vec::new() };
        let here = self.here();
        let is_lost = |mark: &PageMark| match &mark.on {
            Some(_) => noting.places.get(&mark.id).is_some_and(Option::is_none),
            None => true,
        };
        let marks = noting.marks.iter().enumerate().filter(|(_, mark)| mark.shot.url == here);
        marks.filter(|(_, mark)| is_lost(mark)).map(|(at, _)| at).collect()
    }

    fn local(&self, at: Point<Pixels>) -> Point<f32> {
        let at = (at - self.area.origin).map(f32::from);
        let most = self.area.size.map(f32::from);
        point(at.x.clamp(0.0, most.width), at.y.clamp(0.0, most.height))
    }

    fn held_at(&self, at: Point<f32>) -> Option<(usize, Grip)> {
        let noting = self.noting.as_ref()?;
        let shapes = self.shapes();
        let corner = |(mark, shape): &(usize, Shape)| Some((*mark, shape.corner_at(at).filter(|_| noting.over == Some(*mark))?));
        let on = shapes.iter().rev().find(|(_, shape)| shape.is_at(at)).map(|(mark, _)| (*mark, Grip::All));
        shapes.iter().rev().find_map(corner).or(on)
    }

    fn on_move(&mut self, to: &MouseMoveEvent, cx: &mut Context<Self>) {
        let at = self.local(to.position);
        if self.noting.as_ref().is_none_or(|noting| noting.press.is_some() || noting.making.is_some()) {
            return;
        }
        let held = self.held_at(at).map(|(mark, _)| mark);
        let around = || {
            let over = self.noting.as_ref()?.over?;
            let shapes = self.shapes();
            shapes.iter().any(|(mark, shape)| *mark == over && shape.is_around(at)).then_some(over)
        };
        let over = held.or_else(around);
        let Some(noting) = &mut self.noting else { return };
        if noting.over != over {
            noting.over = over;
            cx.notify();
        }
        if over.is_some() || noting.field.is_some() {
            if noting.pointed.take().is_some() {
                cx.notify();
            }
            return;
        }
        self.point_at(at);
    }

    fn on_press(&mut self, down: &MouseDownEvent, cx: &mut Context<Self>) {
        cx.stop_propagation();
        let at = self.local(down.position);
        let hit = self.held_at(at);
        let Some(noting) = self.noting.as_mut().filter(|noting| noting.making.is_none()) else { return };
        noting.wants_focus = true;
        let written = noting.field.as_ref().map(|field| field.mark);
        // While a note is written, the first click only ends that, or goes on to another mark.
        if written.is_some() && hit.is_none_or(|(mark, _)| Some(mark) != written) {
            self.close_field(cx);
            if hit.is_none() {
                return;
            }
        }
        let Some(noting) = &mut self.noting else { return };
        let held = hit.and_then(|(mark, grip)| {
            let line = noting.marks[mark].line_at(noting.places.get(&noting.marks[mark].id).copied().flatten()?);
            Some(Held { mark, grip, line })
        });
        if held.is_none() {
            noting.line = vec![at];
        }
        noting.press = Some(Press { at, moved: false, held });
        cx.notify();
    }

    fn on_drag(&mut self, to: &MouseMoveEvent, cx: &mut Context<Self>) {
        let (at, whole) = (self.local(to.position), self.area.size.map(f32::from));
        let Some(noting) = &mut self.noting else { return };
        let Some(press) = &mut noting.press else { return };
        if to.pressed_button != Some(MouseButton::Left) {
            // It was let go where the window didn't hear of it.
            (noting.press, noting.line) = (None, Vec::new());
            return cx.notify();
        }
        let by = at - press.at;
        press.moved |= by.x.hypot(by.y) > 3.0;
        if let Some(held) = &mut press.held {
            if press.moved {
                let mark = &noting.marks[held.mark];
                let Some(place) = noting.places.get(&mark.id).copied().flatten() else { return };
                held.line = held.grip.drag(&mark.line_at(place), by, whole, 1.0);
            }
        } else {
            let far = at - noting.line.last().copied().unwrap_or(at);
            if far.x.hypot(far.y) >= APART {
                noting.line.push(at);
            }
        }
        cx.notify();
    }

    fn on_release(&mut self, up: &MouseUpEvent, cx: &mut Context<Self>) {
        let at = self.local(up.position);
        let Some(noting) = &mut self.noting else { return };
        let Some(press) = noting.press.take() else { return };
        cx.notify();
        let Some(held) = press.held else {
            let what = if press.moved { What::Line(noting.line.clone()) } else { What::Click(press.at) };
            return self.mark(what, None, cx);
        };
        if !press.moved {
            if !self.close_field(cx) {
                self.open_field(held.mark, false, cx);
            }
            return;
        }
        // What is there now is what it is on.
        let is_box = noting.marks[held.mark].line.is_empty();
        let what = if is_box { What::Click(at) } else { What::Line(held.line) };
        self.mark(what, Some(held.mark), cx);
    }

    fn on_key(&mut self, down: &KeyDownEvent, cx: &mut Context<Self>) {
        let held = &down.keystroke.modifiers;
        // What is typed is for the note.
        let Some(noting) = self.noting.as_mut().filter(|noting| noting.field.is_none()) else { return };
        if held.platform || held.control || held.alt {
            return;
        }
        let way = match (down.keystroke.key.as_str(), held.shift) {
            ("tab", false) => "next",
            ("tab", true) => "back",
            ("enter", false) => "into",
            ("enter", true) => "out",
            ("space", _) if noting.pointed.is_some() => {
                self.mark(What::Pointed, None, cx);
                return cx.stop_propagation();
            }
            _ => return,
        };
        noting.over = None;
        self.web.run(&call(&format!("step('{way}')")));
        cx.stop_propagation();
    }

    /// Stands in place of the address, which can't be used meanwhile.
    pub(super) fn noting_bar(&self, cx: &mut Context<Self>) -> AnyElement {
        let (th, lang) = (self.theme, self.lang);
        let Some(noting) = &self.noting else { return div().into_any_element() };
        let can_say_remove = noting.field.as_ref().is_some_and(|field| field.note.read(cx).can_say_remove());
        let hint = match noting.over {
            _ if noting.said.is_some() => noting.said.unwrap_or_default(),
            _ if can_say_remove => tr(lang, "Backspace asks to remove this.", "按退格键，表示去掉这个。"),
            Some(_) => tr(lang, "Click to write, drag to move it.", "点一下写字，拖动可移走。"),
            None => tr(lang, "Click something, or draw a circle.", "点一下，或画一圈。滚动照常。"),
        };
        div()
            .key("page-notes-bar")
            .h(px(38.0))
            .flex_shrink_0()
            .px(px(8.0))
            .flex()
            .items_center()
            .gap(px(6.0))
            .child(
                div()
                    .key("page-undo")
                    .size(px(26.0))
                    .flex_shrink_0()
                    .rounded(px(7.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor(CursorStyle::PointingHand)
                    .hover(move |s| s.bg(th.hover))
                    .when(!noting.steps.can_undo(), |d| d.opacity(0.4))
                    .tooltip(tooltip_view(tr(lang, "Undo", "撤销"), Some(keys::on_mac_or_else("⌘Z", "Ctrl+Z")), th))
                    .on_click(cx.listener(|this, _, _, cx| this.undo(cx)))
                    .child(svg_icon("icons/undo-2.svg", 14.0, th.muted_fg)),
            )
            .child(div().flex_1().min_w_0().truncate().text_size(px(12.0)).text_color(th.muted_fg).key(if noting.said.is_some() { "page-said" } else { "page-hint" }).child(hint))
            .child(
                div()
                    .key("page-notes-done")
                    .h(px(26.0))
                    .px(px(10.0))
                    .flex_shrink_0()
                    .rounded(px(6.0))
                    .flex()
                    .items_center()
                    .cursor(CursorStyle::PointingHand)
                    .text_size(px(12.0))
                    .font_weight(FontWeight::MEDIUM)
                    .bg(th.primary)
                    .text_color(th.primary_fg)
                    .hover(move |s| s.bg(with_alpha(th.primary, 0.88)))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.end_noting(cx);
                        cx.emit(PageEvent::Done);
                    }))
                    .child(tr(lang, "Done", "完成")),
            )
            .into_any_element()
    }

    /// What lies over the page and keeps it from the mouse.
    pub(super) fn noting_layer(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.noting.as_ref()?;
        let shapes = self.shapes();
        let words = self.words(&shapes, window, cx);
        let lost = self.lost_bar(cx);
        let th = self.theme;
        let noting = self.noting.as_ref()?;
        let whole = Bounds::new(Point::default(), self.area.size.map(f32::from));
        let pointed = noting.pointed.as_ref().filter(|_| noting.making.is_none()).and_then(|(tag, place)| {
            let seen = bounds_of(*place).intersect(&whole);
            (seen.size.width > 0.0 && seen.size.height > 0.0).then(|| (tag.clone(), *place, seen))
        });
        let pointed = pointed.map(|(tag, place, seen)| {
            let below = seen.bottom() + 24.0 < whole.bottom();
            let frame = div()
                .absolute()
                .left(px(seen.left()))
                .top(px(seen.top()))
                .w(px(seen.size.width))
                .h(px(seen.size.height))
                .rounded(px(4.0))
                .border_1()
                .border_color(gpui::rgb(PICKED))
                .bg(gpui::rgba(PICKED << 8 | 0x1a));
            let label = div()
                .key("page-pointed")
                .absolute()
                .left(px(seen.left().min(whole.right() - 160.0).max(0.0)))
                .top(px(if below { seen.bottom() + 4.0 } else { (seen.bottom() - 22.0).max(0.0) }))
                .max_w(px(260.0))
                .truncate()
                .px(px(6.0))
                .rounded(px(4.0))
                .bg(gpui::rgb(PICKED))
                .text_color(gpui::white())
                .text_size(px(11.0))
                .line_height(px(18.0))
                .font_family(th.fonts.mono)
                .child(format!("{tag} · {}×{}", place.width.round(), place.height.round()));
            [frame.into_any_element(), label.into_any_element()]
        });
        let lit = noting.over.or(noting.field.as_ref().map(|field| field.mark));
        let numbers: Vec<_> = shapes.iter().map(|(at, _)| self.number(*at)).collect();
        let (line, is_held) = (noting.line.clone(), noting.press.is_some());
        let grips = self.held_at(self.local(window.mouse_position())).map(|(_, grip)| grip);
        let this = cx.entity();
        let drawing = canvas(
            {
                let this = this.clone();
                move |area, _, cx| {
                    this.update(cx, |this, cx| {
                        if this.area != area {
                            this.area = area;
                            cx.notify();
                        }
                    });
                }
            },
            move |area, (), window, cx| {
                let origin = area.origin.map(f32::from);
                // What is talked about is above the others.
                for is_lit in [false, true] {
                    let marks = shapes.iter().zip(&numbers).filter(|((at, _), _)| (Some(*at) == lit) == is_lit);
                    for ((_, shape), number) in marks {
                        let shape = shape.offset(origin);
                        if is_lit {
                            shape.paint_corners(window);
                        }
                        shape.paint(*number, is_lit, window, cx);
                    }
                }
                let line: Vec<_> = line.iter().map(|at| *at + origin).collect();
                paint_line(&line, 1.0, window);
                if !is_held {
                    return;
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
        let cursor = match grips {
            Some(grip) => cursor_of(grip, CursorStyle::PointingHand),
            None => CursorStyle::Crosshair,
        };
        let layer = div()
            .key("page-notes")
            .key_context("KarasPicture")
            .track_focus(&noting.focus)
            .absolute()
            .inset_0()
            .overflow_hidden()
            .occlude()
            .cursor(cursor)
            .on_mouse_move(cx.listener(|this, to: &MouseMoveEvent, _, cx| this.on_move(to, cx)))
            .on_mouse_down(MouseButton::Left, cx.listener(|this, down, _, cx| this.on_press(down, cx)))
            .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
            .on_scroll(cx.listener(|this, _, _, cx| {
                this.web.hand_on_scroll();
                if let Some(noting) = &mut this.noting {
                    noting.pointed = None;
                }
                cx.stop_propagation();
                cx.notify();
            }))
            .on_key_down(cx.listener(|this, down, _, cx| this.on_key(down, cx)))
            .on_action(cx.listener(|this, _: &InputUndo, _, cx| this.undo(cx)))
            .on_action(cx.listener(|this, _: &InputRedo, _, cx| this.redo(cx)))
            .child(drawing.absolute().inset_0())
            .children(pointed.into_iter().flatten())
            .children(words)
            .children(lost);
        Some(layer.into_any_element())
    }

    fn number(&self, mark: usize) -> usize {
        self.noting.as_ref().and_then(|noting| noting.numbers.get(mark).copied()).unwrap_or(mark + 1)
    }

    /// The words of the marks that are seen, beside them, and the field for those that are written.
    fn words(&mut self, shapes: &[(usize, Shape)], window: &Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let ask = tr(self.lang, "What should change here?", "这里要怎么改？");
        let area = Bounds::new(Point::default(), self.area.size.map(f32::from));
        let area = Bounds::from_corners(area.origin + point(EDGE, EDGE), area.bottom_right() - point(EDGE, EDGE));
        // Sides of a card that fits even into a narrow panel.
        let most = MOST_WIDE.min(area.size.width) - SIDES;
        let Some(noting) = &mut self.noting else { return Vec::new() };
        let written = noting.field.as_ref().map(|field| field.mark);
        let mut extents: Vec<Extent> = Vec::new();
        for (at, _) in shapes {
            let note = &noting.marks[*at].note;
            let words = if Some(*at) == written { note } else { note.trim_end() };
            let mut extent = Extent::of(if words.trim().is_empty() { ask } else { words }, window);
            extent.wide = extent.wide.min(most);
            if let Some(field) = noting.field.as_mut().filter(|field| field.mark == *at) {
                extent.wide = extent.wide.max(*field.least.get_or_insert(extent.wide));
            }
            extents.push(extent);
        }
        let needed = |(at, extent): (&(usize, Shape), &Extent)| {
            let is_written = Some(at.0) == written;
            let rows = extent.rows.min(if is_written { LONG } else { SHORT });
            let now = extent.with_sides(rows);
            let most = if is_written { Extent { wide: most, rows: LONG }.with_sides(LONG) } else { now };
            Needed { now, most, is_empty: noting.marks[at.0].note.trim().is_empty() }
        };
        let needed: Vec<_> = shapes.iter().zip(&extents).map(needed).collect();
        let old: Vec<_> = shapes.iter().map(|(at, _)| noting.spots.get(&noting.marks[*at].id).copied()).collect();
        let bare: Vec<Shape> = shapes.iter().map(|(_, shape)| shape.offset(Point::default())).collect();
        let here = written.and_then(|mark| shapes.iter().position(|(at, _)| *at == mark));
        let spots = arrange(&bare, &needed, &old, here, Areas { seen: area, whole: area });
        for ((at, _), spot) in shapes.iter().zip(&spots) {
            let id = &noting.marks[*at].id;
            match spot {
                Some(spot) => noting.spots.insert(id.clone(), *spot),
                None => noting.spots.remove(id),
            };
        }
        // Words that have no room beside their mark, as it is larger than the page, are at the bottom.
        let mut bottom = area.bottom() - if self.lost().is_empty() { 0.0 } else { 52.0 };
        let mut at_bottom = |now: gpui::Size<f32>| {
            bottom -= now.height;
            let place = Bounds::new(point(area.left(), bottom), now);
            bottom -= 6.0;
            place
        };
        let mut cards = Vec::new();
        for (ix, (at, shape)) in shapes.iter().enumerate() {
            let is_written = Some(*at) == written;
            let rows = extents[ix].rows.min(if is_written { LONG } else { SHORT });
            let now = extents[ix].with_sides(rows);
            let place = spots[ix].map(|spot| spot.of(shape.keep_clear(), now));
            let place = place.unwrap_or_else(|| at_bottom(now));
            cards.push(self.card(*at, extents[ix], rows, place, window, cx));
        }
        // One whose thing just went is still written.
        if let Some(mark) = written.filter(|_| here.is_none()) {
            let extent = Extent { wide: most, rows: 1 };
            let place = at_bottom(extent.with_sides(1));
            cards.push(self.card(mark, extent, 1, place, window, cx));
        }
        cards
    }

    fn card(&self, mark: usize, extent: Extent, rows: usize, here: Bounds<f32>, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let (th, lang) = (self.theme, self.lang);
        let Some(noting) = &self.noting else { return div().into_any_element() };
        let one = &noting.marks[mark];
        let field = noting.field.as_ref().filter(|field| field.mark == mark);
        let colour = if one.line.is_empty() { PICKED } else { DRAWN };
        let is_lit = noting.over == Some(mark) || field.is_some();
        let edge = with_alpha(gpui::rgb(colour).into(), if is_lit { 1.0 } else { 0.45 });
        let id = if field.is_some() { "page-note".to_string() } else { format!("page-words-{mark}") };
        let card = over_picture(div(), 9.0, th)
            .key(SharedString::from(id))
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .absolute()
            .left(px(here.left()))
            .top(px(here.top()))
            .w(px(here.size.width))
            .h(px(here.size.height))
            .border_color(edge)
            .pt(px(PAD))
            .pl(px(PAD))
            .pr(px(3.0))
            .flex()
            .items_start()
            .child(disc(self.number(mark), colour, DISC).mt(px((LINE_HEIGHT - DISC) / 2.0)).mr(px(6.0)));
        if let Some(field) = field {
            let input = div().w(px(extent.wide)).flex_shrink_0().flex().child(field.note.read(cx).input().clone());
            let remove = div()
                .key("page-remove-note")
                .size(px(BUTTON))
                .ml_auto()
                .mt(px((LINE_HEIGHT - BUTTON) / 2.0))
                .rounded(px(5.0))
                .flex()
                .items_center()
                .justify_center()
                .cursor(CursorStyle::PointingHand)
                .hover(move |s| s.bg(th.hover))
                .tooltip(tooltip_view(tr(lang, "Remove the mark", "移除这个标注"), None, th))
                .on_click(cx.listener(move |this, _, _, cx| this.remove(mark, cx)))
                .child(svg_icon("icons/trash-2.svg", 13.0, th.muted_fg));
            return card.child(input).child(remove).into_any_element();
        }
        let note = one.note.trim_end();
        let is_empty = note.trim().is_empty();
        let text: SharedString = match is_empty {
            true => tr(lang, "What should change here?", "这里要怎么改？").into(),
            false => shortened(note, rows, window).unwrap_or_else(|| note.to_string()).into(),
        };
        let colour = match is_empty {
            true => with_alpha(th.muted_fg, 0.72),
            false if one.is_removal() => th.danger,
            false => th.fg,
        };
        card.cursor(CursorStyle::IBeam)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.close_field(cx);
                this.open_field(mark, false, cx);
            }))
            .child(
                div()
                    .w(px(extent.wide - CARET))
                    .flex_shrink_0()
                    .text_size(px(TEXT))
                    .line_height(px(LINE_HEIGHT))
                    .text_color(colour)
                    .child(text),
            )
            .into_any_element()
    }

    /// Says which marks aren't shown, as what they are on can't be told from the page any more.
    fn lost_bar(&self, _: &mut Context<Self>) -> Option<AnyElement> {
        let (th, lang) = (self.theme, self.lang);
        let lost = self.lost();
        let noting = self.noting.as_ref().filter(|_| !lost.is_empty())?;
        let colour = |mark: &usize| match noting.marks[*mark].line.is_empty() {
            true => PICKED,
            false => DRAWN,
        };
        let discs = lost.iter().take(6).map(|mark| disc(self.number(*mark), colour(mark), DISC));
        let (head, rest) = match lang {
            Lang::Zh => {
                (format!("页面变了，认不出这 {} 处", lost.len()), "截图和你的话都还在，照样会发。")
            }
            Lang::En if lost.len() == 1 => {
                ("The page changed, and this can't be recognised".into(), "Its picture and your words are kept, and still sent.")
            }
            Lang::En => {
                (format!("The page changed, and these {} can't be recognised", lost.len()), "Their pictures and your words are kept, and still sent.")
            }
        };
        let bar = over_picture(div(), 9.0, th)
            .key("page-lost")
            .absolute()
            .left(px(EDGE))
            .right(px(EDGE))
            .bottom(px(EDGE))
            .px(px(10.0))
            .py(px(7.0))
            .flex()
            .items_center()
            .gap(px(8.0))
            .child(div().flex().flex_shrink_0().gap(px(3.0)).children(discs))
            .child(
                div()
                    .min_w_0()
                    .text_size(px(12.0))
                    .line_height(px(17.0))
                    .text_color(th.fg)
                    .child(head)
                    .child(div().text_color(th.muted_fg).child(rest)),
            );
        Some(bar.into_any_element())
    }
}

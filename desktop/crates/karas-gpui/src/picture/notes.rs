//! Notes on a picture: numbered marks in its own coordinates, how they look on the screen and in
//! the picture that goes out, and what is said of them.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};

use gpui::{
    App, BorderStyle, Bounds, ClipboardEntry, ClipboardItem, ClipboardString, FontWeight, LineCap,
    LineJoin, PathBuilder, PathStyle, Point, RenderImage, Size, StrokeOptions, SvgRenderer,
    TextAlign, TextRun, Window, fill, point, px, quad, size,
};
use image::{ImageEncoder, Rgb, RgbImage, codecs};
use karas_core::review::page::OnPage;
use karas_core::review::review_drafts::{self, DrawnFrom, NoteMark, NotedPicture};
use karas_core::system::i18n::{Lang, tr};
use regex::Regex;
use serde::{Deserialize, Serialize};

use super::{Drawn, LONGEST, Part, View};
use crate::content::image_cache::load_local_file_image;
use crate::content::rich_media::{Drawing, LightboxItem, resolve_svg_theme_vars};
use crate::ui::note_field;
use crate::ui::theme::KarasTheme;

/// The same in every picture, whatever the theme, and as on the phone.
pub const PICKED: u32 = 0x3e7bfa;
pub const DRAWN: u32 = 0xe5484d;
const BADGE: f32 = 12.0;
/// From where a mark points to, to the middle of its number.
const PIN: f32 = 23.0;
/// How far around a point that was clicked belongs to it: half a line of large text.
const AROUND: f32 = 20.0;
/// The most pixels of a picture that goes out, and from how many bytes on it is a JPEG.
const MOST_SENT: f32 = 6.0e6;
const LARGE: usize = 4_000_000;
/// The longest side of a small picture is made this long, or the marks would cover it.
const LEAST: f32 = 640.0;
/// A side of what was drawn that is shorter stays as it is: it was meant to be a line along the other.
const FLAT: f32 = 12.0;
/// How large what is drawn gets at least, and how near a corner of it the pointer has to be.
const SMALLEST: f32 = 16.0;
const REACH: f32 = 8.0;

/// What a mark is held by while it is dragged.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Grip {
    /// The mark itself, which moves as a whole.
    All,
    /// A corner of what was drawn: whether it is at the right, and at the bottom.
    Corner { right: bool, bottom: bool },
}

impl Grip {
    /// A line that was dragged `by` so much, all in the points of a picture of this size.
    /// `scale` is how large one of them is in the window.
    pub fn drag(self, line: &[Point<f32>], by: Point<f32>, picture: Size<f32>, scale: f32) -> Vec<Point<f32>> {
        let all = bounds_of(line);
        let (start, end) = (all.origin, all.bottom_right());
        let Self::Corner { right, bottom } = self else {
            let within = |by: f32, start: f32, end: f32, long: f32| by.min(long - end).max(-start);
            let by = point(
                within(by.x, start.x, end.x, picture.width),
                within(by.y, start.y, end.y, picture.height),
            );
            return line.iter().map(|at| *at + by).collect();
        };
        // Where the other side stays, and by how much the line gets longer from there.
        let along = |is_end: bool, start: f32, end: f32, by: f32, long: f32| {
            let old = end - start;
            if old * scale < FLAT {
                return (start, 1.0);
            }
            let least = (SMALLEST / scale).min(old);
            match is_end {
                true => (start, ((end + by).min(long) - start).max(least) / old),
                false => (end, (end - (start + by).max(0.0)).max(least) / old),
            }
        };
        let (x, wider) = along(right, start.x, end.x, by.x, picture.width);
        let (y, higher) = along(bottom, start.y, end.y, by.y, picture.height);
        line.iter().map(|at| point(x + (at.x - x) * wider, y + (at.y - y) * higher)).collect()
    }
}

fn bounds_of(line: &[Point<f32>]) -> Bounds<f32> {
    let start = Bounds::new(line[0], size(0.0, 0.0));
    line.iter().fold(start, |all, at| all.union(&Bounds::new(*at, size(0.0, 0.0))))
}

#[derive(Clone, Debug, PartialEq)]
pub struct Mark {
    /// What was drawn, in the points of the picture, or only the one that was clicked.
    pub line: Vec<Point<f32>>,
    pub note: String,
    /// The one it was sent with, if it was.
    pub number: Option<usize>,
    /// What of a page it is on.
    pub on: Option<OnPage>,
    /// `line` has two corners of a box around that, which was clicked and not drawn.
    pub is_box: bool,
}

impl Mark {
    pub fn is_removal(&self) -> bool {
        note_field::is_removal(&self.note)
    }

    pub fn colour(&self) -> u32 {
        if self.line.len() > 1 && !self.is_box { DRAWN } else { PICKED }
    }

    /// The marks of a picture that is this wide and high.
    pub fn all_of(picture: &NotedPicture, [wide, high]: [f32; 2]) -> Vec<Self> {
        let at = |&[x, y]: &[f32; 2]| point(x * wide, y * high);
        let mark = |mark: &NoteMark| Self {
            line: mark.line.iter().map(at).collect(),
            note: mark.text.clone(),
            number: mark.number,
            on: mark.on.clone(),
            is_box: mark.is_box,
        };
        picture.marks.iter().map(mark).collect()
    }

    pub fn to_notes(marks: &[Self], item: &LightboxItem) -> Vec<NoteMark> {
        let (wide, high) = (item.width.max(1) as f32, item.height.max(1) as f32);
        let line = |mark: &Self| mark.line.iter().map(|at| [at.x / wide, at.y / high]).collect();
        let note = |mark: &Self| NoteMark {
            line: line(mark),
            text: mark.note.clone(),
            number: mark.number,
            on: mark.on.clone(),
            is_box: mark.is_box,
        };
        marks.iter().map(note).collect()
    }

    /// `first` is the highest number before them.
    pub fn numbers(marks: &[Self], first: usize) -> Vec<usize> {
        review_drafts::numbers(marks.iter().map(|mark| mark.number), first)
    }
}

/// Where the text of a note goes once it is done.
#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub enum Desk {
    /// The composer of a session, or of a bot that has none yet.
    Composer(Option<String>),
    /// The side chat of a session.
    Side(Option<String>),
    Topic(String),
}

/// The marks are others now.
pub struct Marked;

/// Tells a picture from others by what it shows.
pub fn id_of(item: &LightboxItem) -> String {
    let mut key = DefaultHasher::new();
    match &item.drawing {
        Some(drawing) => drawing.source().hash(&mut key),
        None => (item.width, item.render.as_bytes(0)).hash(&mut key),
    }
    format!("{:016x}", key.finish())
}

/// A picture with its marks, to be kept.
pub fn noted(item: &LightboxItem, id: &str, marks: &[Mark]) -> NotedPicture {
    let name = match (&item.drawing, &item.source_path) {
        (Some(drawing), _) => match begins(drawing) {
            begin if begin.is_empty() => item.title.clone(),
            begin => format!("{} “{begin}”", item.title),
        },
        (None, Some(path)) => path.clone(),
        (None, None) => item.title.clone(),
    };
    NotedPicture {
        id: id.to_string(),
        name,
        title: item.title.clone(),
        source_path: item.source_path.clone(),
        size: [item.width, item.height],
        drawn_from: item.drawing.as_ref().map(source_of),
        page: None,
        marks: Mark::to_notes(marks, item),
    }
}

fn source_of(drawing: &Drawing) -> DrawnFrom {
    match drawing {
        Drawing::Mermaid(source) => DrawnFrom::Mermaid(source.to_string()),
        Drawing::Svg(source) => DrawnFrom::Svg(source.to_string()),
    }
}

/// The picture that was kept, as it was then.
pub fn item_of(picture: &NotedPicture) -> Option<LightboxItem> {
    let render = load_local_file_image(&picture.copy())?.render;
    Some(LightboxItem { render, ..nothing(picture) })
}

/// The same without anything to see, which a diagram doesn't need to be drawn.
pub fn nothing(picture: &NotedPicture) -> LightboxItem {
    LightboxItem {
        title: picture.title.clone(),
        render: Arc::new(RenderImage::new(Vec::new())),
        width: picture.size[0],
        height: picture.size[1],
        source_path: picture.source_path.clone(),
        drawing: picture.drawn_from.as_ref().map(|from| match from {
            DrawnFrom::Mermaid(source) => Drawing::Mermaid(source.as_str().into()),
            DrawnFrom::Svg(source) => Drawing::Svg(source.as_str().into()),
        }),
    }
}

pub fn png_of(item: &LightboxItem) -> Option<Vec<u8>> {
    let size = item.render.size(0).map(|side| side.0 as u32);
    let mut pixels = item.render.as_bytes(0)?.to_vec();
    // Those of GPUI begin with blue.
    pixels.chunks_exact_mut(4).for_each(|pixel| pixel.swap(0, 2));
    let mut png = Vec::new();
    let fast = codecs::png::PngEncoder::new_with_quality(
        &mut png,
        codecs::png::CompressionType::Fast,
        codecs::png::FilterType::Adaptive,
    );
    fast.write_image(&pixels, size.width, size.height, image::ExtendedColorType::Rgba8).ok()?;
    Some(png)
}

/// Some of the line from one point to another is within `area`.
fn crosses(from: Point<f32>, to: Point<f32>, area: &Bounds<f32>) -> bool {
    let (mut enters, mut leaves) = (0.0_f32, 1.0_f32);
    let by = to - from;
    for (at, by, low, high) in
        [(from.x, by.x, area.left(), area.right()), (from.y, by.y, area.top(), area.bottom())]
    {
        if by.abs() < f32::EPSILON {
            if at < low || at > high {
                return false;
            }
            continue;
        }
        let (one, other) = ((low - at) / by, (high - at) / by);
        enters = enters.max(one.min(other));
        leaves = leaves.min(one.max(other));
    }
    enters <= leaves
}

/// A mark where it is seen.
pub struct Shape {
    line: Vec<Point<f32>>,
    pub badge: Point<f32>,
    colour: u32,
    /// How large a point of its drawing is.
    unit: f32,
    is_box: bool,
}

impl Shape {
    /// `picture` is where all of the picture is, in the same coordinates as `view` gives.
    pub fn new(mark: &Mark, view: View, picture: Bounds<f32>, unit: f32) -> Self {
        let mut line: Vec<_> =
            mark.line.iter().map(|at| view.at + at.map(|along| along * view.scale)).collect();
        if mark.is_box {
            // All around, a little outside of what it is on.
            let all = bounds_of(&line).dilate(2.0 * unit);
            line = vec![all.origin, all.top_right(), all.bottom_right(), all.bottom_left(), all.origin];
        }
        let is_drawn = line.len() > 1;
        let mut badge = line[0];
        let room = (BADGE + 2.0) * unit;
        if !is_drawn {
            // Beside what is meant, not on it.
            let above = badge.y - PIN * unit;
            badge.y = if above - room < picture.top() { badge.y + PIN * unit } else { above };
        }
        let within = |at: f32, start: f32, end: f32| at.min(end - room).max(start + room);
        badge.x = within(badge.x, picture.left(), picture.right());
        badge.y = within(badge.y, picture.top(), picture.bottom());
        Self { line, badge, colour: mark.colour(), unit, is_box: mark.is_box }
    }

    fn is_drawn(&self) -> bool {
        self.line.len() > 1
    }

    /// The same, `by` so much farther.
    pub fn offset(&self, by: Point<f32>) -> Self {
        let line = self.line.iter().map(|at| *at + by).collect();
        Self { line, badge: self.badge + by, ..*self }
    }

    /// What nothing may lie on while it is talked about.
    pub fn keep_clear(&self) -> Bounds<f32> {
        if self.is_drawn() {
            return self.bounds();
        }
        self.bounds().union(&Bounds::centered_at(self.line[0], size(AROUND * 2.0, AROUND * 2.0)))
    }

    /// Something at `over` would hide some of the line, the number or what was clicked.
    pub fn is_below(&self, over: &Bounds<f32>) -> bool {
        if !self.keep_clear().intersects(over) {
            return false;
        }
        if !self.is_drawn() {
            return true;
        }
        let badge = Bounds::centered_at(self.badge, size(BADGE * 2.0 + 3.0, BADGE * 2.0 + 3.0));
        let around = over.dilate(3.0);
        badge.intersects(over) || self.line.windows(2).any(|two| crosses(two[0], two[1], &around))
    }

    pub fn bounds(&self) -> Bounds<f32> {
        let around = Bounds::centered_at(self.badge, size(BADGE * 2.0, BADGE * 2.0));
        self.line.iter().fold(around, |all, at| all.union(&Bounds::new(*at, size(0.0, 0.0))))
    }

    pub fn is_at(&self, at: Point<f32>) -> bool {
        let far = |a: Point<f32>| (a.x - at.x).hypot(a.y - at.y);
        let near_line = self.line.windows(2).any(|two| {
            let (from, along) = (two[0], two[1] - two[0]);
            let long = (along.x * along.x + along.y * along.y).max(f32::EPSILON);
            let part = ((at.x - from.x) * along.x + (at.y - from.y) * along.y) / long;
            far(from + along.map(|side| side * part.clamp(0.0, 1.0))) < 7.0
        });
        near_line || self.is_on_badge(at)
    }

    fn is_on_badge(&self, at: Point<f32>) -> bool {
        (self.badge.x - at.x).hypot(self.badge.y - at.y) < BADGE + 3.0
    }

    /// The corners that can be dragged. There are none on what is too small to hold them apart, and a
    /// point has no size.
    fn corners(&self) -> impl Iterator<Item = (Grip, Point<f32>)> + use<> {
        let all = self.bounds_of_line();
        // How large a box is isn't up to who clicked.
        let has_any = self.is_drawn() && !self.is_box && all.size.width.max(all.size.height) >= FLAT * 2.0;
        let corners = [(false, false), (true, false), (true, true), (false, true)];
        corners.into_iter().filter(move |_| has_any).map(move |(right, bottom)| {
            let x = if right { all.right() } else { all.left() };
            let y = if bottom { all.bottom() } else { all.top() };
            (Grip::Corner { right, bottom }, point(x, y))
        })
    }

    /// The corner that is there. The number can lie on one, and is what the mark is held by then.
    pub fn corner_at(&self, at: Point<f32>) -> Option<Grip> {
        let is_near = |corner: Point<f32>| (corner.x - at.x).abs() < REACH && (corner.y - at.y).abs() < REACH;
        let near = self.corners().find(|(_, corner)| is_near(*corner)).map(|(grip, _)| grip);
        near.filter(|_| !self.is_on_badge(at))
    }

    /// On the way from the line to one of its corners.
    pub fn is_around(&self, at: Point<f32>) -> bool {
        self.is_drawn() && self.bounds_of_line().dilate(REACH).contains(&at)
    }

    /// What a mark is resized by, around it.
    pub fn paint_corners(&self, window: &mut Window) {
        let colour = gpui::rgb(self.colour);
        let around = self.bounds_of_line().map(px);
        if self.corners().next().is_some() {
            let edge = gpui::rgba(self.colour << 8 | 0x73);
            window.paint_quad(quad(around, px(0.0), gpui::transparent_black(), px(1.0), edge, BorderStyle::Solid));
        }
        for (_, corner) in self.corners() {
            let square = Bounds::centered_at(corner.map(px), size(px(8.0), px(8.0)));
            window.paint_quad(quad(square, px(2.0), gpui::white(), px(1.5), colour, BorderStyle::Solid));
        }
    }

    /// What the number points with: the tip, and two places at its sides.
    fn pin(&self) -> [Point<f32>; 3] {
        let (tip, by) = (self.line[0], self.line[0] - self.badge);
        let long = by.x.hypot(by.y).max(f32::EPSILON);
        let side = point(-by.y, by.x).map(|along| along / long * BADGE * 0.95 * self.unit);
        [tip, self.badge + side, self.badge - side]
    }

    /// The marks of a picture where it is shown small. The numbers are smaller too, and move away from
    /// what they are about and from each other.
    pub fn small(marks: &[Mark], picture: Bounds<f32>) -> Vec<Self> {
        const UNIT: f32 = 0.62;
        let radius = (BADGE + 1.5) * UNIT;
        let view = View { scale: 1.0, at: picture.origin };
        let mut shapes: Vec<Self> =
            marks.iter().map(|mark| Self::new(mark, view, picture, UNIT)).collect();
        for at in 0..shapes.len() {
            let (tip, is_drawn) = (shapes[at].line[0], shapes[at].is_drawn());
            // Up from a point, and outwards from what is drawn around.
            let away = match is_drawn {
                true => tip - shapes[at].bounds_of_line().center(),
                false => point(0.0, -1.0),
            };
            let far = if is_drawn { radius } else { PIN * UNIT };
            let place = |turn: f32| {
                let angle = away.y.atan2(away.x) + turn;
                tip + point(angle.cos(), angle.sin()).map(|along| along * far)
            };
            let is_free = |place: &Point<f32>| {
                let apart = |other: Point<f32>, least: f32| (other.x - place.x).hypot(other.y - place.y) >= least;
                let others = shapes.iter().enumerate();
                place.x >= picture.left() + radius
                    && place.x <= picture.right() - radius
                    && place.y >= picture.top() + radius
                    && place.y <= picture.bottom() - radius
                    && others.filter(|(other, _)| *other != at).all(|(other, shape)| {
                        apart(shape.line[0], radius) && (other > at || apart(shape.badge, radius * 2.0 + 1.0))
                    })
            };
            let turns = [0.0, 0.7, -0.7, 1.4, -1.4, 2.2, -2.2, 3.1];
            if let Some(place) = turns.into_iter().map(place).find(is_free) {
                shapes[at].badge = place;
            }
        }
        shapes
    }

    fn bounds_of_line(&self) -> Bounds<f32> {
        bounds_of(&self.line)
    }

    /// `is_lit`: it is the one that is talked about.
    pub fn paint(&self, number: usize, is_lit: bool, window: &mut Window, cx: &mut App) {
        let at = |at: Point<f32>| at.map(px);
        if self.is_box {
            let (around, unit) = (self.bounds_of_line().map(px), self.unit);
            let colour = gpui::rgb(self.colour);
            let ground = gpui::rgba(self.colour << 8 | 0x1a);
            window.paint_quad(quad(around, px(6.0 * unit), ground, px(2.5 * unit), colour, BorderStyle::Solid));
        } else if self.is_drawn() {
            paint_line(&self.line, self.unit, window);
        } else {
            for (colour, edge) in [(0xffffff, true), (self.colour, false)] {
                let style = StrokeOptions { line_width: 3.0 * self.unit, line_join: LineJoin::Round, ..Default::default() };
                let mut path = match edge {
                    true => PathBuilder::default().with_style(PathStyle::Stroke(style)),
                    false => PathBuilder::fill(),
                };
                path.add_polygon(&self.pin().map(at), true);
                if let Ok(path) = path.build() {
                    window.paint_path(path, gpui::rgb(colour));
                }
            }
        }
        let mut disc = |radius: f32, colour: gpui::Rgba| {
            let radius = radius * self.unit;
            let round = Bounds::centered_at(at(self.badge), size(px(radius * 2.0), px(radius * 2.0)));
            window.paint_quad(fill(round, colour).corner_radii(px(radius)));
        };
        if is_lit {
            disc(BADGE + 6.0, gpui::rgba(self.colour << 8 | 0x73));
        }
        disc(BADGE + 1.5, gpui::rgb(0xffffff));
        disc(BADGE, gpui::rgb(self.colour));
        let mut font = window.text_style().font();
        font.weight = FontWeight::BOLD;
        let text = number.to_string();
        let run = TextRun {
            len: text.len(),
            font,
            color: gpui::white(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let size = px(letters(number) * self.unit);
        let text = window.text_system().shape_line(text.into(), size, &[run], None);
        let high = px(BADGE * 2.0 * self.unit);
        let origin = at(self.badge) - point(text.width() / 2.0, high / 2.0);
        let _ = text.paint(origin, high, TextAlign::Left, None, window, cx);
    }

    fn svg(&self, number: usize) -> String {
        let (unit, colour) = (self.unit, format!("#{:06x}", self.colour));
        let round = r#"stroke-linejoin="round" stroke-linecap="round""#;
        let mark = if self.is_box {
            let Bounds { origin: Point { x, y }, size } = self.bounds_of_line();
            format!(
                r#"<rect x="{x}" y="{y}" width="{}" height="{}" rx="{}" fill="{colour}" fill-opacity="0.1" stroke="{colour}" stroke-width="{}"/>"#,
                size.width, size.height, 6.0 * unit, 2.5 * unit,
            )
        } else if self.is_drawn() {
            let path = path_of(&self.line);
            let line = |width: f32, colour: &str| {
                format!(r#"<path d="{path}" fill="none" stroke="{colour}" stroke-width="{}" {round}/>"#, width * unit)
            };
            line(7.0, r##"#ffffff" stroke-opacity="0.75"##) + &line(4.0, &colour)
        } else {
            let [a, b, c] = self.pin();
            let path = format!("M{} {}L{} {}L{} {}Z", a.x, a.y, b.x, b.y, c.x, c.y);
            let edge = 3.0 * unit;
            format!(r##"<path d="{path}" stroke="#ffffff" stroke-width="{edge}" {round}/><path d="{path}" fill="{colour}"/>"##)
        };
        let Point { x, y } = self.badge;
        let letters = letters(number) * unit;
        format!(
            r##"{mark}<circle cx="{x}" cy="{y}" r="{}" fill="#ffffff"/><circle cx="{x}" cy="{y}" r="{}" fill="{colour}"/><text x="{x}" y="{}" font-family="Helvetica" font-size="{letters}" font-weight="bold" fill="#ffffff" text-anchor="middle">{number}</text>"##,
            (BADGE + 1.5) * unit,
            BADGE * unit,
            y + letters * 0.36,
        )
    }
}

fn letters(number: usize) -> f32 {
    if number < 100 { 13.0 } else { 10.0 }
}

/// The points of a line without corners: each with where the line goes on from it.
fn bends(line: &[Point<f32>]) -> impl Iterator<Item = (Point<f32>, Point<f32>)> {
    line.windows(2).map(|two| (two[0], point((two[0].x + two[1].x) / 2.0, (two[0].y + two[1].y) / 2.0)))
}

pub fn paint_line(line: &[Point<f32>], unit: f32, window: &mut Window) {
    let [first, .., last] = line else { return };
    for (width, colour) in [(7.0, gpui::rgba(0xffffffbf)), (4.0, gpui::rgb(DRAWN))] {
        let style = StrokeOptions {
            line_width: width * unit,
            line_cap: LineCap::Round,
            line_join: LineJoin::Round,
            ..Default::default()
        };
        let mut path = PathBuilder::default().with_style(PathStyle::Stroke(style));
        path.move_to(first.map(px));
        bends(line).for_each(|(bend, to)| path.curve_to(to.map(px), bend.map(px)));
        path.line_to(last.map(px));
        if let Ok(path) = path.build() {
            window.paint_path(path, colour);
        }
    }
}

fn path_of(line: &[Point<f32>]) -> String {
    let (first, last) = (line[0], line[line.len() - 1]);
    let bends = bends(line).map(|(bend, to)| format!("Q{} {} {} {}", bend.x, bend.y, to.x, to.y));
    format!("M{} {}{}L{} {}", first.x, first.y, bends.collect::<String>(), last.x, last.y)
}

/// Marks on their way out of the viewer.
pub struct Outgoing {
    pub item: LightboxItem,
    pub marks: Vec<Mark>,
    /// The highest number before them.
    pub first: usize,
    pub th: KarasTheme,
    pub lang: Lang,
    pub renderer: SvgRenderer,
}

/// A saved picture with its marks, and what is said of them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Notes {
    pub picture: PathBuf,
    pub text: String,
    /// The same, for where the picture itself can't go.
    pub with_path: String,
}

impl Outgoing {
    pub fn draw(&self) -> Option<RgbImage> {
        let natural = size(self.item.width as f32, self.item.height as f32);
        let longest = natural.width.max(natural.height);
        let less = (MOST_SENT / (natural.width * natural.height)).sqrt().min(LONGEST / longest);
        let density = less.min((LEAST / longest).max(1.0));
        let part = Part { of: Bounds::new(Point::default(), natural), density };
        let svg = self.item.drawing.as_ref().and_then(|drawing| drawing.svg(self.th, &self.renderer));
        let drawn = match svg {
            Some(svg) => {
                part.draw_svg(&resolve_svg_theme_vars(&svg, self.th), natural, &self.renderer)
            }
            None => part.draw_smaller(&self.item.render),
        };
        let Drawn { image, .. } = drawn?;
        let whole = image.size(0).map(|side| side.0 as u32);

        // A drawing is clear where nothing is, and made for what is behind it here.
        let ground = self.th.code_bg.to_rgb();
        let ground = [ground.r, ground.g, ground.b].map(|part| (part * 255.0).round() as u8);
        let mut picture = RgbImage::from_pixel(whole.width, whole.height, Rgb(ground));
        lay(&image, &mut picture)?;
        let marks = self.marks_svg(size(whole.width as f32, whole.height as f32), natural.width);
        let marks = self.renderer.parse_svg(marks.as_bytes()).ok()?;
        let exact = gpui::SvgSize::ExactSize(image.size(0));
        lay(&*self.renderer.render_parsed(&marks, exact).ok()?, &mut picture)?;
        Some(picture)
    }

    fn marks_svg(&self, whole: gpui::Size<f32>, natural: f32) -> String {
        // An agent sees it scaled down, so on a large one they are larger, if that isn't narrow.
        let (long, short) = (whole.width.max(whole.height), whole.width.min(whole.height));
        let unit = (long / 1400.0).min(short / 250.0).clamp(1.0, 4.0);
        let view = View { scale: whole.width / natural, at: Point::default() };
        let picture = Bounds::new(Point::default(), whole);
        let marks = self.marks.iter().zip(Mark::numbers(&self.marks, self.first));
        let marks = marks.map(|(mark, number)| Shape::new(mark, view, picture, unit).svg(number));
        format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}">{}</svg>"#,
            marks.collect::<String>(),
            w = whole.width,
            h = whole.height,
        )
    }

    /// The picture with its marks as a file, and how that is called.
    pub fn file(&self) -> Option<(String, Vec<u8>)> {
        let (bytes, kind) = encoded(&self.draw()?)?;
        let id = &uuid::Uuid::new_v4().to_string()[..8];
        Some((format!("notes-{}-{id}.{kind}", self.file_stem()), bytes))
    }

    /// Draws and saves it, for whoever is told its path.
    pub fn save(self) -> Option<(Notes, Vec<u8>)> {
        let (name, bytes) = self.file()?;
        let path = std::env::temp_dir().join(name);
        std::fs::write(&path, &bytes).ok()?;
        let text = self.text();
        let marked = tr(self.lang, "The picture with the marks: ", "带标注的图：");
        let with_path = format!("{text}\n{marked}{}", path.display());
        Some((Notes { picture: path, text, with_path }, bytes))
    }

    /// Without what would have to be quoted where the path is pasted.
    fn file_stem(&self) -> String {
        let name = match &self.item.source_path {
            Some(path) => Path::new(path).file_stem().unwrap_or_default().to_string_lossy(),
            None => self.item.title.as_str().into(),
        };
        let words = name.split(|c: char| !c.is_alphanumeric()).filter(|word| !word.is_empty());
        words.collect::<Vec<_>>().join("-").chars().take(40).collect()
    }

    pub fn text(&self) -> String {
        let name = match (&self.item.drawing, &self.item.source_path) {
            (Some(drawing), _) => match begins(drawing) {
                begin if begin.is_empty() => self.item.title.clone(),
                begin => format!("{}{} “{begin}”", tr(self.lang, "the ", ""), self.item.title),
            },
            (None, Some(path)) => path.clone(),
            (None, None) => self.item.title.clone(),
        };
        let head = match self.lang {
            Lang::Zh => format!("对 {name} 的标注："),
            Lang::En => format!("Notes on {name}:"),
        };
        let notes = self.marks.iter().zip(Mark::numbers(&self.marks, self.first)).map(|(mark, number)| {
            let note = mark.note.split_whitespace().collect::<Vec<_>>().join(" ");
            let note = if note.is_empty() { tr(self.lang, "see the picture", "见图") } else { &note };
            format!("\n{number}. {note}")
        });
        let source = self.item.drawing.as_ref().and_then(|drawing| source_of(drawing).to_send());
        let source = source.map(|source| format!("\n{}", source.quoted(self.lang))).unwrap_or_default();
        head + &notes.collect::<String>() + &source
    }
}

/// What tells a diagram from others in the same conversation: how its source begins, or what an SVG
/// says first.
fn begins(drawing: &Drawing) -> String {
    static SAID: LazyLock<Regex> = LazyLock::new(|| Regex::new(r">([^<>{}]+)<").unwrap());
    let source = drawing.source();
    let lines: Vec<&str> = match drawing {
        Drawing::Mermaid(_) => source.lines().collect(),
        Drawing::Svg(_) => SAID.captures_iter(source).map(|said| said.extract::<1>().1[0]).collect(),
    };
    let lines = lines.iter().map(|line| line.trim());
    let lines = lines.filter(|line| !line.is_empty() && !line.starts_with("%%") && *line != "---");
    let begin = lines.take(2).collect::<Vec<_>>().join(" · ");
    match begin.char_indices().nth(80) {
        Some((end, _)) => format!("{}…", &begin[..end]),
        None => begin,
    }
}

/// Lays an image over an opaque picture of the same size.
fn lay(image: &RenderImage, picture: &mut RgbImage) -> Option<()> {
    let over = image.as_bytes(0)?.chunks_exact(4);
    for (Rgb(under), over) in picture.pixels_mut().zip(over) {
        let alpha = u32::from(over[3]);
        // Those of GPUI begin with blue.
        for (under, over) in under.iter_mut().zip([over[2], over[1], over[0]]) {
            *under = ((u32::from(over) * alpha + u32::from(*under) * (255 - alpha) + 127) / 255) as u8;
        }
    }
    Some(())
}

/// A PNG, or a JPEG of a photo, which would be too large for some agents.
fn encoded(picture: &RgbImage) -> Option<(Vec<u8>, &'static str)> {
    let (width, height) = picture.dimensions();
    let rgb = image::ExtendedColorType::Rgb8;
    let mut png = Vec::new();
    codecs::png::PngEncoder::new(&mut png).write_image(picture, width, height, rgb).ok()?;
    if png.len() <= LARGE {
        return Some((png, "png"));
    }
    let mut jpeg = Vec::new();
    codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 90).write_image(picture, width, height, rgb).ok()?;
    Some((jpeg, "jpg"))
}

/// What Karas finds beside the text on the clipboard.
#[derive(Serialize, Deserialize)]
struct Beside {
    karas_notes: Notes,
}

/// Copies the words, which lead to the picture by its path, and the picture itself for apps that
/// take one.
pub fn copy(notes: Notes, picture: &[u8], cx: &mut App) {
    let is_png = notes.picture.extension().is_some_and(|kind| kind == "png");
    let text = ClipboardString::new(notes.with_path.clone());
    let text = text.with_json_metadata(Beside { karas_notes: notes });
    cx.write_to_clipboard(ClipboardItem { entries: vec![ClipboardEntry::String(text)] });
    // Tests have a clipboard of their own, and this would be the user's.
    if !cfg!(test) {
        add_picture(&objc2_app_kit::NSPasteboard::generalPasteboard(), picture, is_png);
    }
}

/// GPUI drops the picture of an item that has text too.
fn add_picture(to: &objc2_app_kit::NSPasteboard, picture: &[u8], is_png: bool) {
    let kind = if is_png { "public.png" } else { "public.jpeg" };
    let data = objc2_foundation::NSData::with_bytes(picture);
    to.setData_forType(Some(&data), &objc2_foundation::NSString::from_str(kind));
}

/// The notes that were copied from a picture, if their picture is still there.
pub fn copied(item: &ClipboardItem) -> Option<Notes> {
    let notes = item.entries().iter().find_map(|entry| match entry {
        ClipboardEntry::String(text) => text.metadata_json::<Beside>(),
        _ => None,
    })?;
    Some(notes.karas_notes).filter(|notes| notes.picture.exists())
}

#[cfg(test)]
mod tests {
    use objc2_app_kit::NSPasteboard;
    use objc2_foundation::NSString;

    use super::*;

    #[test]
    fn a_pasteboard_has_the_words_and_the_picture() {
        // One of its own, and not the user's.
        let board = NSPasteboard::pasteboardWithUniqueName();
        board.clearContents();
        let text = NSString::from_str("public.utf8-plain-text");
        assert!(board.setString_forType(&NSString::from_str("Notes"), &text));
        add_picture(&board, b"picture", true);
        assert_eq!(board.stringForType(&text).unwrap().to_string(), "Notes");
        let picture = board.dataForType(&NSString::from_str("public.png")).unwrap();
        assert_eq!(picture.to_vec(), b"picture");
    }

    #[test]
    fn a_diagram_is_named_by_how_it_begins() {
        let named = |drawing| begins(&drawing);
        let mermaid = "%%{init: {}}%%\n\nflowchart LR\n  A[Client] --> B[Gateway]\n  B --> C\n";
        assert_eq!(named(Drawing::Mermaid(mermaid.into())), "flowchart LR · A[Client] --> B[Gateway]");
        let svg = "<svg><style>.a{fill:red}</style><title>Traffic</title>\n<text>in</text><text>out</text></svg>";
        assert_eq!(named(Drawing::Svg(svg.into())), "Traffic · in");
        assert_eq!(named(Drawing::Svg("<svg><rect/></svg>".into())), "");
        let long = format!("graph TD\n{}", "长".repeat(200));
        assert_eq!(named(Drawing::Mermaid(long.into())).chars().count(), 81);
    }
}

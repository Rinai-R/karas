//! The picture behind the window. It lies there once, under the sidebar and the panes alike, and
//! keeps its proportions whatever the window's are.

use std::path::Path;
use std::sync::Arc;

use gpui::{
    Bounds, Corners, Pixels, Point, RenderImage, Size, Window, canvas, div, point, prelude::*, px,
    size,
};
use image::imageops::{self, FilterType};
use image::{DynamicImage, Frame, ImageDecoder, ImageReader, RgbaImage};
use karas_core::agents::openui::resolve_image_path;
use karas_core::system::config::{BackgroundImage, karas_config_dir};
use smallvec::SmallVec;

/// As large as a picture is kept, for its longer side.
const MAX_SIDE: u32 = 3840;
/// Small patterns are put together to blocks of this size, so that few have to be drawn.
const MIN_BLOCK: u32 = 512;
/// How much of the window a picture in the corner takes at most, before zooming.
const CORNER_SHARE: f32 = 0.42;
const CORNER_MARGIN: f32 = 20.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fit {
    Cover,
    Contain,
    Corner,
    Tile,
}

/// What a picture is made from. As long as this stays the same, so does the picture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Source {
    path: String,
    fit: String,
    blur: u32,
    dark: bool,
}

impl Source {
    pub fn of(image: &BackgroundImage, dark: bool) -> Self {
        Self { path: image.path.clone(), fit: image.fit.clone(), blur: image.blur, dark }
    }

    /// Reads the picture and gets it ready to draw. Takes a moment for a large one.
    pub fn load(&self) -> Option<Picture> {
        let folder = karas_config_dir();
        let path = resolve_image_path(&self.path, &folder.to_string_lossy())?;
        let mut picture = decode(&path)?;
        let (width, height) = (picture.width(), picture.height());
        if width == 0 || height == 0 {
            return None;
        }
        let natural = size(width as f32, height as f32);
        if width.max(height) > MAX_SIDE {
            picture = picture.resize(MAX_SIDE, MAX_SIDE, FilterType::Triangle);
        }
        let mut picture = picture.into_rgba8();
        let see_through = is_see_through(&picture);
        let fit = match self.fit.as_str() {
            "cover" => Fit::Cover,
            "contain" => Fit::Contain,
            "corner" => Fit::Corner,
            "tile" | "mirror" => Fit::Tile,
            _ => usual_fit(natural, see_through),
        };
        if fit != Fit::Corner {
            tone(&mut picture, self.dark);
        }
        // What `contain` leaves free shows the same picture, out of focus.
        let around = (fit == Fit::Contain && !see_through).then(|| {
            let small = imageops::resize(&picture, 96, 96, FilterType::Triangle);
            to_render_image(imageops::fast_blur(&small, 7.0))
        });
        if self.blur > 0 {
            picture = blurred(picture, self.blur as f32 * width.min(MAX_SIDE) as f32 / 1440.0);
        }
        if around.is_some() {
            feather(&mut picture);
        }
        let mut natural = natural;
        if fit == Fit::Tile {
            let (block, times) = block_of(&picture, self.fit == "mirror");
            picture = block;
            natural = size(natural.width * times.width, natural.height * times.height);
        }
        Some(Picture { fit, natural, image: to_render_image(picture), around })
    }
}

/// A picture ready to be drawn.
pub struct Picture {
    pub fit: Fit,
    /// Its size in pixels before it was made smaller.
    natural: Size<f32>,
    image: Arc<RenderImage>,
    around: Option<Arc<RenderImage>>,
}

/// Where a picture lies.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Place {
    pub x: f32,
    pub y: f32,
    pub zoom: f32,
}

impl Place {
    pub fn of(image: &BackgroundImage, fit: Fit) -> Self {
        let usual = if fit == Fit::Corner { 1.0 } else { 0.5 };
        let part = |at: Option<f64>| at.unwrap_or(usual) as f32;
        Self { x: part(image.x), y: part(image.y), zoom: image.zoom as f32 }
    }
}

/// A picture and where it lies.
#[derive(Clone)]
pub struct Laid {
    pub picture: Arc<Picture>,
    pub place: Place,
}

impl Laid {
    pub fn paint(&self, bounds: Bounds<Pixels>, whole: Size<f32>, window: &mut Window) {
        self.picture.paint(bounds, whole, self.place, window);
    }

    /// How strongly a picture in the corner shows, over the colors of the panes: beneath them
    /// there would be next to nothing of it.
    pub fn sticker_opacity(main_cover: f64) -> f32 {
        ((1.0 - main_cover) * 3.0).clamp(0.0, 1.0) as f32
    }

    pub fn is_sticker(&self) -> bool {
        self.picture.fit == Fit::Corner
    }

    /// A picture in the corner, for on top of the panes.
    pub fn sticker(self, main_cover: f64) -> impl IntoElement {
        let paint = canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let whole = bounds.size;
                self.paint(bounds, size(whole.width.into(), whole.height.into()), window);
            },
        );
        div().absolute().inset_0().opacity(Self::sticker_opacity(main_cover)).child(paint.size_full())
    }
}

/// The picture shown now, and the one asked for.
#[derive(Default)]
pub struct Background {
    pub source: Option<Source>,
    pub picture: Option<Arc<Picture>>,
    /// What was asked for couldn't be read.
    pub missing: bool,
}

/// The mouse on the picture in the settings, which picks the part that stays in view.
#[derive(Debug, Clone, Copy)]
pub enum Drag {
    Start(Point<Pixels>),
    /// `shrunk` is how much smaller than the window the picture is drawn there.
    Move { to: Point<Pixels>, shrunk: f32 },
    End,
}

impl Picture {
    /// Its bounds in a window of this size, and the room they are placed in.
    fn bounds(&self, window: Size<f32>, place: Place, scale_factor: f32) -> (Size<f32>, Size<f32>) {
        let natural = self.natural;
        let (across, down) = (window.width / natural.width, window.height / natural.height);
        let scale = match self.fit {
            // Smaller than this it wouldn't cover the window anymore.
            Fit::Cover => across.max(down) * place.zoom.max(1.0),
            Fit::Contain => across.min(down) * place.zoom,
            Fit::Corner => (across.min(down) * CORNER_SHARE).min(1.0 / scale_factor) * place.zoom,
            Fit::Tile => {
                // Whole pixels, or there are seams between the tiles.
                let whole = |n: f32| (n * place.zoom).round().max(1.0) / scale_factor;
                return (size(whole(natural.width), whole(natural.height)), window);
            }
        };
        (size(natural.width * scale, natural.height * scale), window)
    }

    /// The part of the picture to keep in view after the mouse dragged it by `by`.
    pub fn dragged(&self, window: Size<f32>, place: Place, by: (f32, f32), scale_factor: f32) -> Place {
        let (own, room) = self.bounds(window, place, scale_factor);
        let moved = |at: f32, by: f32, free: f32| {
            if free.abs() < 1.0 { at } else { (at + by / free).clamp(0.0, 1.0) }
        };
        Place {
            x: moved(place.x, by.0, room.width - own.width),
            y: moved(place.y, by.1, room.height - own.height),
            ..place
        }
    }

    /// Draws it into `bounds` as it lies in a window of the size `whole`.
    pub fn paint(&self, bounds: Bounds<Pixels>, whole: Size<f32>, place: Place, window: &mut Window) {
        let shrunk = f32::from(bounds.size.width) / whole.width;
        let (own, room) = self.bounds(whole, place, window.scale_factor());
        let margin = if self.fit == Fit::Corner { CORNER_MARGIN } else { 0.0 };
        let start = |at: f32, room: f32, own: f32| {
            let free = room - own;
            let free_within = if free > 2.0 * margin { free - 2.0 * margin } else { free };
            (free - free_within) / 2.0 + free_within * at
        };
        let (left, top) = (start(place.x, room.width, own.width), start(place.y, room.height, own.height));
        let mut draw = |image: &Arc<RenderImage>, x: f32, y: f32, own: Size<f32>| {
            let at = bounds.origin + point(px(x * shrunk), px(y * shrunk));
            let lies = Bounds::new(at, size(px(own.width * shrunk), px(own.height * shrunk)));
            let _ = window.paint_image(bounds, lies, Corners::default(), image.clone(), 0, false);
        };
        if let Some(around) = &self.around {
            // Beyond the window, since it runs out into nothing at its own edges.
            let over = size(whole.width * 0.04, whole.height * 0.04);
            let larger = size(whole.width + 2.0 * over.width, whole.height + 2.0 * over.height);
            draw(around, -over.width, -over.height, larger);
        }
        if self.fit != Fit::Tile {
            return draw(&self.image, left, top, own);
        }
        let mut y = top.rem_euclid(own.height) - own.height;
        while y < whole.height {
            let mut x = left.rem_euclid(own.width) - own.width;
            while x < whole.width {
                draw(&self.image, x, y, own);
                x += own.width;
            }
            y += own.height;
        }
    }
}

/// A cutout goes in the corner, a small picture is a pattern, and an upright one would lose most
/// of itself if it had to cover the window.
fn usual_fit(natural: Size<f32>, see_through: bool) -> Fit {
    if see_through {
        Fit::Corner
    } else if natural.width.max(natural.height) <= 512.0 {
        Fit::Tile
    } else if natural.width < natural.height {
        Fit::Contain
    } else {
        Fit::Cover
    }
}

fn decode(path: &Path) -> Option<DynamicImage> {
    fn read(path: &Path) -> Option<DynamicImage> {
        let mut decoder = ImageReader::open(path).ok()?.with_guessed_format().ok()?.into_decoder().ok()?;
        // Photos from a phone lie on their side and say so.
        let orientation = decoder.orientation().ok()?;
        let mut picture = DynamicImage::from_decoder(decoder).ok()?;
        picture.apply_orientation(orientation);
        Some(picture)
    }
    read(path).or_else(|| {
        // HEIC, AVIF and TIFF, which macOS reads itself.
        let png = std::env::temp_dir().join(format!("karas-background-{}.png", uuid::Uuid::new_v4()));
        let made = path.is_file()
            && std::process::Command::new("/usr/bin/sips")
                .args(["-s", "format", "png"])
                .arg(path)
                .arg("--out")
                .arg(&png)
                .output()
                .is_ok_and(|out| out.status.success());
        let picture = made.then(|| read(&png)).flatten();
        let _ = std::fs::remove_file(&png);
        picture
    })
}

/// Whether a good part of it is clear, and not only its rounded corners.
fn is_see_through(picture: &RgbaImage) -> bool {
    let clear = picture.pixels().filter(|p| p.0[3] < 128).count();
    clear * 10 > picture.pixels().len()
}

/// Takes a picture that is too bright for a dark window, or too dark for a light one, as far
/// towards it as text needs.
fn tone(picture: &mut RgbaImage, dark: bool) {
    const MIDDLE: f32 = 0.45;
    let light = |p: &image::Rgba<u8>| {
        0.299 * f32::from(p.0[0]) + 0.587 * f32::from(p.0[1]) + 0.114 * f32::from(p.0[2])
    };
    let count = picture.pixels().len() as f64;
    let mean = (picture.pixels().map(|p| f64::from(light(p))).sum::<f64>() / count / 255.0) as f32;
    let far = if dark { mean } else { 1.0 - mean };
    if far <= MIDDLE {
        return;
    }
    let keep = MIDDLE / far;
    let table: Vec<u8> = (0..=255u8)
        .map(|v| {
            let v = f32::from(v);
            (if dark { v * keep } else { 255.0 - (255.0 - v) * keep }).round() as u8
        })
        .collect();
    for p in picture.pixels_mut() {
        for v in &mut p.0[..3] {
            *v = table[*v as usize];
        }
    }
}

/// Lets the edges run out into what is around the picture.
fn feather(picture: &mut RgbaImage) {
    let (width, height) = picture.dimensions();
    let over = (width.min(height) as f32 * 0.12).max(1.0);
    for (x, y, p) in picture.enumerate_pixels_mut() {
        let edge = x.min(width - 1 - x).min(y).min(height - 1 - y) as f32;
        let t = (edge / over).min(1.0);
        p.0[3] = (f32::from(p.0[3]) * t * t * (3.0 - 2.0 * t)).round() as u8;
    }
}

fn blurred(picture: RgbaImage, sigma: f32) -> RgbaImage {
    // Nothing fine is left, so it takes no more pixels than this.
    let smaller = (sigma / 6.0).max(1.0);
    let side = |n: u32| ((n as f32 / smaller).round() as u32).max(1);
    let (width, height) = picture.dimensions();
    let mut small = if smaller > 1.0 {
        imageops::resize(&picture, side(width), side(height), FilterType::Triangle)
    } else {
        picture
    };
    // What is clear has a color too, which mustn't run into the rest.
    let clear = small.pixels().any(|p| p.0[3] < 255);
    let weigh = |picture: &mut RgbaImage, back: bool| {
        for p in picture.pixels_mut().filter(|p| p.0[3] > 0) {
            let alpha = f32::from(p.0[3]) / 255.0;
            for v in &mut p.0[..3] {
                *v = (f32::from(*v) * if back { 1.0 / alpha } else { alpha }).round() as u8;
            }
        }
    };
    if clear {
        weigh(&mut small, false);
    }
    let mut out = imageops::fast_blur(&small, sigma / smaller);
    if clear {
        weigh(&mut out, true);
    }
    out
}

/// What is repeated, and how often the picture is in it each way.
fn block_of(picture: &RgbaImage, mirrored: bool) -> (RgbaImage, Size<f32>) {
    let (width, height) = picture.dimensions();
    let times = |side: u32| {
        let times = MIN_BLOCK.div_ceil(side);
        if mirrored { times.next_multiple_of(2) } else { times }
    };
    let (across, down) = (times(width), times(height));
    if (across, down) == (1, 1) {
        return (picture.clone(), size(1.0, 1.0));
    }
    let mut block = RgbaImage::new(width * across, height * down);
    for row in 0..down {
        for col in 0..across {
            let mut one = picture.clone();
            if mirrored && col % 2 == 1 {
                imageops::flip_horizontal_in_place(&mut one);
            }
            if mirrored && row % 2 == 1 {
                imageops::flip_vertical_in_place(&mut one);
            }
            imageops::replace(&mut block, &one, i64::from(col * width), i64::from(row * height));
        }
    }
    (block, size(across as f32, down as f32))
}

fn to_render_image(mut picture: RgbaImage) -> Arc<RenderImage> {
    for p in picture.pixels_mut() {
        p.0.swap(0, 2);
    }
    Arc::new(RenderImage::new(SmallVec::from_elem(Frame::new(picture), 1)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(fit: Fit, width: f32, height: f32) -> Picture {
        let one = to_render_image(RgbaImage::new(1, 1));
        Picture { fit, natural: size(width, height), image: one, around: None }
    }

    #[test]
    fn a_picture_keeps_its_proportions_in_any_window() {
        let place = Place { x: 0.5, y: 0.5, zoom: 1.0 };
        for (width, height) in [(1600.0, 900.0), (900.0, 1600.0), (4000.0, 500.0), (300.0, 300.0)] {
            for whole in [size(1440.0, 900.0), size(900.0, 1400.0), size(3000.0, 700.0)] {
                for fit in [Fit::Cover, Fit::Contain, Fit::Corner, Fit::Tile] {
                    let (own, _) = picture(fit, width, height).bounds(whole, place, 2.0);
                    let off = own.width / own.height / (width / height);
                    assert!((off - 1.0).abs() < 0.02, "{fit:?} {width}x{height} in {whole:?}");
                    let covers = own.width >= whole.width - 0.1 && own.height >= whole.height - 0.1;
                    let within = own.width <= whole.width + 0.1 && own.height <= whole.height + 0.1;
                    assert!(fit != Fit::Cover || covers);
                    assert!(!matches!(fit, Fit::Contain | Fit::Corner) || within);
                }
            }
        }
    }

    #[test]
    fn dragging_moves_the_picture_with_the_mouse_and_never_uncovers_the_window() {
        let picture = picture(Fit::Cover, 1000.0, 1000.0);
        let whole = size(1000.0, 500.0);
        let start = Place { x: 0.5, y: 0.5, zoom: 1.0 };
        let down = picture.dragged(whole, start, (80.0, 100.0), 2.0);
        // It is as wide as the window, so there is nothing to choose sideways.
        assert_eq!((down.x, down.y), (0.5, 0.3));
        assert_eq!(picture.dragged(whole, start, (0.0, 9000.0), 2.0).y, 0.0);
    }

    #[test]
    fn a_mirrored_pattern_meets_itself_at_every_edge() {
        let one = RgbaImage::from_fn(300, 200, |x, y| image::Rgba([x as u8, y as u8, 0, 255]));
        let (block, times) = block_of(&one, true);
        assert_eq!((times.width, times.height), (2.0, 4.0));
        for y in 0..block.height() {
            assert_eq!(block.get_pixel(299, y), block.get_pixel(300, y));
            assert_eq!(block.get_pixel(0, y), block.get_pixel(599, y));
        }
        for x in 0..block.width() {
            assert_eq!(block.get_pixel(x, 199), block.get_pixel(x, 200));
            assert_eq!(block.get_pixel(x, 0), block.get_pixel(x, 799));
        }
    }
}

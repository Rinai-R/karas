//! Draws formulas and diagrams for phones, as PNG in the phone's colours.

use std::io::Cursor;
use std::sync::Arc;
use std::thread;

use gpui::{DevicePixels, RenderImage, SvgRenderer, SvgSize, size};
use image::{ImageFormat, Rgb, RgbImage};
use karas_core::remote::sketches::{Draw, Sketch, SketchKind};
use roxmltree::{Document, ParsingOptions};

use crate::content::mermaid::diagram_now;
use crate::content::rich_media::{math_svg, resolve_svg_theme_vars};
use crate::ui::theme::KarasTheme;

/// What a phone can show and is sent at most.
const MOST_SIDE: f32 = 4096.0;
const MOST_PIXELS: f32 = 12_000_000.0;
const MOST_BYTES: usize = 6 * 1024 * 1024;
/// Every brace or tag within another takes some, and only what is used takes memory.
const STACK: usize = 256 * 1024 * 1024;

pub fn drawer(renderer: SvgRenderer) -> Draw {
    Arc::new(move |sketch| {
        thread::scope(|scope| {
            let draw = || draw(sketch, &renderer);
            thread::Builder::new().stack_size(STACK).spawn_scoped(scope, draw).ok()?.join().ok()?
        })
    })
}

fn draw(sketch: &Sketch, renderer: &SvgRenderer) -> Option<Vec<u8>> {
    let th = KarasTheme::of_phone(sketch.dark, &sketch.ink, &sketch.ground);
    // gpui draws everything at twice the scale it is given.
    let (svg, scale) = match sketch.kind {
        // Which is at half its size, see there.
        SketchKind::Math => (math_svg(sketch.source.trim(), sketch.size, th.fg)?, sketch.scale),
        SketchKind::Mermaid => (diagram_now(&sketch.source, th, renderer)?.to_string(), sketch.scale / 2.0),
        SketchKind::Svg => (resolve_svg_theme_vars(&without_files(&sketch.source)?, th), sketch.scale / 2.0),
    };
    let parsed = renderer.parse_svg(svg.as_bytes()).ok()?;
    let mut drawn = renderer.render_parsed(&parsed, scale).ok()?;
    loop {
        let (width, height) = (drawn.size(0).width.0 as f32, drawn.size(0).height.0 as f32);
        let mut over = (width.max(height) / MOST_SIDE).max((width * height / MOST_PIXELS).sqrt());
        if over <= 1.0 {
            let png = png_of(&drawn, &sketch.ground)?;
            if png.len() <= MOST_BYTES {
                return Some(png);
            }
            over = 1.5;
        }
        let smaller = size(DevicePixels((width / over) as i32), DevicePixels(1));
        drawn = renderer.render_parsed(&parsed, SvgSize::Size(smaller)).ok()?;
    }
}

/// Only what is in the SVG itself is drawn. The renderer would read any picture on this computer that
/// it names.
fn without_files(svg: &str) -> Option<String> {
    // What is in one has no place of its own in the source.
    if svg.contains("<!ENTITY") {
        return None;
    }
    // As the renderer reads it, so that both see the same names.
    let options = ParsingOptions { allow_dtd: true, ..Default::default() };
    let read = Document::parse_with_options(svg, options).ok()?;
    let is_outside = |to: &str| !to.starts_with('#') && !to.starts_with("data:");
    let links: Vec<_> = (read.descendants().flat_map(|node| node.attributes()))
        .filter(|link| link.name() == "href" && is_outside(link.value()))
        .map(|link| link.range_value())
        .collect();
    let mut inner = svg.to_string();
    // From the end, as what follows one moves.
    for link in links.into_iter().rev() {
        inner.replace_range(link, "");
    }
    Some(inner)
}

/// On its ground, as a phone may show it on another.
fn png_of(drawn: &RenderImage, ground: &str) -> Option<Vec<u8>> {
    let (width, height) = (drawn.size(0).width.0 as u32, drawn.size(0).height.0 as u32);
    let hex = u32::from_str_radix(ground.trim_start_matches('#'), 16).ok()?;
    let ground = [hex >> 16, hex >> 8 & 0xff, hex & 0xff];
    let mut picture = RgbImage::new(width, height);
    for (to, from) in picture.pixels_mut().zip(drawn.as_bytes(0)?.chunks_exact(4)) {
        let [b, g, r, a] = [from[0], from[1], from[2], from[3]].map(u32::from);
        let over = |c: u32, ground: u32| ((c * a + ground * (255 - a) + 127) / 255) as u8;
        *to = Rgb([over(r, ground[0]), over(g, ground[1]), over(b, ground[2])]);
    }
    let mut png = Cursor::new(Vec::new());
    picture.write_to(&mut png, ImageFormat::Png).ok()?;
    Some(png.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::assets::KarasAssets;

    fn sketch(kind: SketchKind, source: &str) -> Sketch {
        let (ink, ground) = ("#151b26".to_string(), "#eff3f9".to_string());
        Sketch { kind, source: source.into(), dark: false, ink, ground, size: 18.0, scale: 3.0 }
    }

    fn drawn(sketch: &Sketch) -> Option<RgbImage> {
        let png = drawer(SvgRenderer::new(Arc::new(KarasAssets)))(sketch)?;
        Some(image::load_from_memory(&png).unwrap().to_rgb8())
    }

    fn darkest(picture: &RgbImage) -> u8 {
        picture.pixels().map(|pixel| pixel[0]).min().unwrap()
    }

    #[test]
    fn each_kind_is_drawn_in_the_colours_of_the_phone() {
        let svg = "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 100 40\"><rect width=\"50\" height=\"40\" fill=\"currentColor\"/></svg>";
        for (kind, source) in [
            (SketchKind::Math, "\\begin{bmatrix} 1 & 0 \\\\ 0 & 1 \\end{bmatrix} \\boxed{x}"),
            (SketchKind::Mermaid, "flowchart LR\n A[Start] --> B[End]"),
            (SketchKind::Svg, svg),
        ] {
            let light = sketch(kind, source);
            let picture = drawn(&light).unwrap();
            assert_eq!(picture.get_pixel(picture.width() - 1, 0).0, [0xef, 0xf3, 0xf9], "{kind:?}");
            assert!(darkest(&picture) < 0x40, "{kind:?}");
            let dark = Sketch { dark: true, ink: "#e6ebf3".into(), ground: "#11161e".into(), ..light };
            let picture = drawn(&dark).unwrap();
            assert_eq!(picture.get_pixel(picture.width() - 1, 0).0, [0x11, 0x16, 0x1e], "{kind:?}");
            assert!(picture.pixels().any(|pixel| pixel[0] > 0xc0), "{kind:?}");
        }
        let picture = drawn(&sketch(SketchKind::Svg, svg)).unwrap();
        assert_eq!(picture.dimensions(), (300, 120));
        // As large as the text around it: a capital letter takes about 0.7 of its size.
        let letter = drawn(&sketch(SketchKind::Math, "H")).unwrap();
        let rows = letter.rows().filter(|row| row.clone().any(|pixel| pixel[0] < 0x80)).count();
        assert!((32..44).contains(&rows), "{rows}");
    }

    #[test]
    fn what_cant_be_read_isnt_drawn() {
        for (kind, source) in [
            (SketchKind::Math, "\\frac{1}{"),
            (SketchKind::Math, "\\undefined{x}"),
            (SketchKind::Mermaid, "What is this?"),
            (SketchKind::Svg, "<svg"),
            (SketchKind::Svg, "words"),
        ] {
            assert!(drawn(&sketch(kind, source)).is_none(), "{source}");
        }
    }

    #[test]
    fn no_file_gets_into_a_drawing() {
        let path = std::env::temp_dir().join(format!("karas-sketch-{}.png", std::process::id()));
        RgbImage::from_pixel(8, 8, Rgb([200, 0, 0])).save(&path).unwrap();
        let file = path.display().to_string();
        let encoded = file.replacen('/', "&#47;", 1);
        let is_red = |pixel: &Rgb<u8>| pixel[0] > 150 && pixel[1] < 80;
        let with = |before: &str, tag: &str| {
            format!("{before}<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:xlink=\"http://www.w3.org/1999/xlink\" viewBox=\"0 0 40 40\">{tag}</svg>")
        };
        // The renderer does read such a file.
        let svg = with("", &format!("<image href=\"{file}\" width=\"40\" height=\"40\"/>"));
        let renderer = SvgRenderer::new(Arc::new(KarasAssets));
        let raw = renderer.render_parsed(&renderer.parse_svg(svg.as_bytes()).unwrap(), 1.0).unwrap();
        let raw = image::load_from_memory(&png_of(&raw, "#ffffff").unwrap()).unwrap().to_rgb8();
        assert!(raw.pixels().any(is_red));
        let mut tags = vec![
            format!("<image href=\"{file}\" width=\"40\" height=\"40\"/>"),
            format!("<image xlink:href = '{file}' width=\"40\" height=\"40\"/>"),
            format!("<image href=\"{encoded}\" width=\"40\" height=\"40\"/>"),
            format!("<filter id=\"f\"><feImage href=\"{file}\"/></filter><rect width=\"40\" height=\"40\" filter=\"url(#f)\"/>"),
            // What looks like a harmless name, within another value.
            format!("<image id=\"href='#\" href=\"{file}\" class=\"'\" width=\"40\" height=\"40\"/>"),
            format!("<image id=\"href='data:\" href=\"{file}\" class=\"'\" width=\"40\" height=\"40\"/>"),
            format!("<image xmlns:x=\"http://www.w3.org/1999/xlink\" x:href=\"{file}\" href=\"{file}\" width=\"40\" height=\"40\"/>"),
        ];
        tags.retain(|tag| drawn(&sketch(SketchKind::Svg, &with("", tag))).expect(tag).pixels().any(is_red));
        assert!(tags.is_empty(), "{tags:#?}");
        let diagram = format!("flowchart LR\n A@{{ img: \"{file}\", w: 40, h: 40 }} --> B");
        assert!(!drawn(&sketch(SketchKind::Mermaid, &diagram)).unwrap().pixels().any(is_red));
        // A link is no picture, and what is within is drawn.
        let link = with("<!DOCTYPE svg>", "<a href=\"https://example.com/é\"><rect width=\"40\" height=\"40\" fill=\"#c80000\"/></a>");
        assert!(drawn(&sketch(SketchKind::Svg, &link)).unwrap().pixels().any(is_red));
        let hidden = with(
            &format!("<!DOCTYPE svg [<!ENTITY a '<image href=\"{file}\" width=\"40\" height=\"40\"/>'>]>"),
            "&a;",
        );
        assert!(drawn(&sketch(SketchKind::Svg, &hidden)).is_none());
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn a_source_cant_take_the_computer_down() {
        let svg = |tag: &str, inner: &str| format!("<svg xmlns=\"http://www.w3.org/2000/svg\" {tag}>{inner}</svg>");
        let huge = drawn(&sketch(SketchKind::Svg, &svg("width=\"90000\" height=\"60000\"", "<circle r=\"9\"/>"))).unwrap();
        let (width, height) = huge.dimensions();
        assert!(width.max(height) <= 4096 && width * height <= 12_000_000, "{width} {height}");
        assert!((width as f32 / height as f32 - 1.5).abs() < 0.01);
        // Each twice the one before it.
        let uses: String = (1..40)
            .map(|n| format!("<g id=\"a{n}\"><use href=\"#a{0}\"/><use href=\"#a{0}\"/></g>", n - 1))
            .collect();
        drawn(&sketch(SketchKind::Svg, &svg("viewBox=\"0 0 9 9\"", &format!("<rect id=\"a0\" width=\"9\"/>{uses}"))));
        let deep = |open: &str, close: &str| {
            let n = 20_000 / (open.len() + close.len());
            open.repeat(n) + "x" + &close.repeat(n)
        };
        for (open, close) in [("{", "}"), ("\\sqrt", ""), ("\\left(", "\\right)"), ("x^{", "}")] {
            drawn(&sketch(SketchKind::Math, &deep(open, close)));
        }
        drawn(&sketch(SketchKind::Svg, &svg("viewBox=\"0 0 9 9\"", &deep("<g>", "</g>"))));
        drawn(&sketch(SketchKind::Mermaid, &format!("flowchart LR\n{}", deep("subgraph a\n", "end\n"))));
    }
}

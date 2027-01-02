//! Mermaid diagrams as SVG in the colours of the theme. `merman` reads them and lays them out, with
//! the widths the letters have once they are drawn. That takes from 10 ms to a second, so it is only
//! done in the background.

use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, LazyLock};

use anyhow::{Context as _, Result};
use gpui::{SvgRenderer, SvgTextFont};
use merman::svg::{LineTextMeasurer, LineTextMetrics, SvgPipeline, TextStyle};
use merman::theme::{Appearance, ThemeCompiler, ThemeSelection};
use merman::{MermaidConfig, Renderer, SvgEnvironment};
use parking_lot::Mutex;
use regex::{Captures, Regex};
use serde_json::json;

use crate::content::coloring::aside;
use crate::content::rich_media::{fast_hash, hsla_to_hex, rasterize_svg_cached};
use crate::ui::theme::{KarasTheme, with_alpha};

/// What the system has for Chinese. It has Latin letters too, so mixed text comes from one font.
const FONTS: [&str; 2] = [
    cfg_select! {
        target_os = "macos" => { "PingFang SC" }
        windows => { "Microsoft YaHei" }
        _ => { "Noto Sans CJK SC" }
    },
    "sans-serif",
];
const TEXT_SIZE: f64 = 13.0;
/// From one line to the next, in heights of the letters.
const LINE: f64 = 1.4;
/// Where the text of a box is wrapped. Narrower ones break short names.
const WRAP: f64 = 200.0;
const MAX_KEPT: usize = 256;

static NAME_LINE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(class="actor actor-box"[^>]*><tspan[^>]* dy=")([-0-9.]+)""#).unwrap()
});

/// The source and the look, as the colours of a theme can be changed.
type Key = (u64, u64);

fn key(source: &str, th: KarasTheme) -> Key {
    let colors = [th.code_bg, th.card, th.fg, th.muted_fg, th.primary, th.warning, th.danger];
    (fast_hash(source), fast_hash(&colors.map(hsla_to_hex).concat()))
}

/// `None` while it is drawn, and in it what can't be.
static DRAWN: LazyLock<Mutex<HashMap<Key, Option<Option<Arc<str>>>>>> =
    LazyLock::new(Default::default);

pub enum Diagram {
    Ready(Arc<str>),
    /// Its source has to do meanwhile.
    Coming,
    /// It has a mistake, or is of a kind that isn't drawn.
    Unreadable,
}

/// The SVG of a diagram, which is asked for if it isn't there.
pub fn diagram(source: &str, th: KarasTheme, renderer: &SvgRenderer) -> Diagram {
    let key = key(source, th);
    let mut drawn = DRAWN.lock();
    match drawn.get(&key) {
        Some(Some(Some(svg))) => return Diagram::Ready(svg.clone()),
        Some(Some(None)) => return Diagram::Unreadable,
        Some(None) => return Diagram::Coming,
        None => {}
    }
    make_room(&mut drawn);
    drawn.insert(key, None);
    drop(drawn);
    let (source, renderer) = (source.to_string(), renderer.clone());
    aside(false, move || {
        let svg = draw(&source, th, &renderer);
        if let Some(svg) = &svg {
            // So that the frame that shows it needn't.
            rasterize_svg_cached(svg, th, &renderer);
        }
        DRAWN.lock().insert(key, Some(svg));
    });
    Diagram::Coming
}

/// The same at once, for what isn't on the main thread.
pub fn diagram_now(source: &str, th: KarasTheme, renderer: &SvgRenderer) -> Option<Arc<str>> {
    let key = key(source, th);
    if let Some(Some(svg)) = DRAWN.lock().get(&key) {
        return svg.clone();
    }
    let svg = draw(source, th, renderer);
    let mut drawn = DRAWN.lock();
    make_room(&mut drawn);
    drawn.insert(key, Some(svg.clone()));
    svg
}

fn make_room(drawn: &mut HashMap<Key, Option<Option<Arc<str>>>>) {
    if drawn.len() >= MAX_KEPT {
        drawn.retain(|_, svg| svg.is_none());
    }
}

fn draw(source: &str, th: KarasTheme, renderer: &SvgRenderer) -> Option<Arc<str>> {
    // Anyone may have written it, and a panic would take a thread from what colours code.
    let drawn = catch_unwind(AssertUnwindSafe(|| render(source, th, renderer)));
    match drawn.unwrap_or_else(|_| Err(anyhow::anyhow!("it panicked"))) {
        Ok(svg) => Some(svg.into()),
        Err(why) => {
            log::debug!("no diagram: {why:#}");
            None
        }
    }
}

fn render(source: &str, th: KarasTheme, renderer: &SvgRenderer) -> Result<String> {
    let widths = Widths { renderer: renderer.clone(), known: Default::default() };
    let drawing = Renderer::builder()
        .with_svg_environment(SvgEnvironment::deterministic().with_line_text_measurer(widths))
        .with_svg_pipeline(SvgPipeline::resvg_safe())
        .with_native_theme(look(th)?)
        .with_site_config(MermaidConfig::from_value(json!({ "flowchart": { "wrappingWidth": WRAP } })))
        // Its edges go around boxes.
        .with_prefer_shoal_layout(true)
        .build()?;
    let svg = drawing.render_svg(source)?;
    // The lines of a name are only as far apart as they are high, and Chinese ones touch.
    let apart = NAME_LINE.replace_all(svg.svg(), |line: &Captures| {
        let dy: f64 = line[2].parse().unwrap_or_default();
        format!("{}{}\"", &line[1], dy * LINE)
    });
    Ok(apart.into_owned())
}

fn look(th: KarasTheme) -> Result<ThemeSelection> {
    let (appearance, name) =
        if th.dark { (Appearance::Dark, "dark") } else { (Appearance::Light, "light") };
    let color = hsla_to_hex;
    let over = |color, alpha| hsla_to_hex(with_alpha(th.code_bg, 1.0).blend(with_alpha(color, alpha)));
    let look = json!({
        "schema_version": 2,
        "seed": {
            "canvas": color(th.code_bg),
            "surface": color(th.card),
            "ink": color(th.fg),
            "accent": color(th.primary),
            "warn": color(th.warning),
            "danger": color(th.danger),
        },
        "roles": {
            "surface.node": over(th.fg, if th.dark { 0.07 } else { 0.0 }),
            "surface.container": over(th.fg, 0.03),
            // One of another shape isn't more important, nor picked.
            "surface.emphasis": over(th.fg, if th.dark { 0.07 } else { 0.0 }),
            "surface.callout": over(th.warning, 0.14),
            "stroke.border": over(th.fg, 0.38),
            "stroke.connector": over(th.fg, 0.55),
            "text.primary": color(th.fg),
            "text.title": color(th.muted_fg),
            "text.callout": color(th.fg),
        },
        "typography": { "sans": FONTS, "code_family": "sans", "base_size_px": TEXT_SIZE },
        "form": { "radius": 8, "edge_label_bg": "canvas" },
        "appearances": { name: {} },
    });
    let look = serde_json::from_value(look).context("the look of diagrams")?;
    let theme = ThemeCompiler::new().with_auto_fix_contrast(true).compile(&look, Some(appearance))?;
    Ok(ThemeSelection::compiled(theme))
}

/// Measures text the way it is drawn later.
struct Widths {
    renderer: SvgRenderer,
    known: Mutex<HashMap<String, f64>>,
}

impl LineTextMeasurer for Widths {
    fn measure_line(&self, text: &str, style: &TextStyle) -> Option<LineTextMetrics> {
        let font = SvgTextFont {
            family: style.font_family.as_deref().unwrap_or(FONTS[0]),
            size: style.font_size as f32,
            weight: style.font_weight.as_deref().unwrap_or("normal"),
            style: style.font_style.as_deref().unwrap_or("normal"),
        };
        let key = format!("{} {} {} {}\n{text}", font.family, font.size, font.weight, font.style);
        let known = self.known.lock().get(&key).copied();
        let width = match known {
            Some(width) => width,
            None => {
                let width = f64::from(self.renderer.measure_text_width(text, &font).ok()?);
                self.known.lock().insert(key, width);
                width
            }
        };
        // Chinese letters reach further up and down than Latin ones.
        Some(LineTextMetrics::new(width, style.font_size * 1.06, style.font_size * 0.34))
    }
}

#[cfg(test)]
mod tests {
    use gpui::WindowAppearance;
    use karas_core::system::config::KarasConfig;
    use usvg::tiny_skia_path::{PathSegment, Point, Rect};

    use super::*;
    use crate::ui::assets::KarasAssets;

    fn drawn(source: &str) -> Option<Arc<str>> {
        let th = KarasTheme::resolve(&KarasConfig::default(), WindowAppearance::Dark);
        draw(source, th, &SvgRenderer::new(Arc::new(KarasAssets)))
    }

    /// Where everything is in a drawing.
    #[derive(Default)]
    struct Places {
        texts: Vec<(String, Rect)>,
        boxes: Vec<Rect>,
        edges: Vec<Vec<Point>>,
    }

    impl Places {
        fn of(svg: &str) -> Self {
            let mut fonts = usvg::fontdb::Database::new();
            fonts.load_system_fonts();
            let options = usvg::Options { fontdb: Arc::new(fonts), ..Default::default() };
            let mut places = Self::default();
            places.take(usvg::Tree::from_str(svg, &options).unwrap().root());
            places
        }

        fn take(&mut self, group: &usvg::Group) {
            for node in group.children() {
                match node {
                    usvg::Node::Group(group) => self.take(group),
                    usvg::Node::Text(text) => {
                        let words = text.chunks().iter().map(|chunk| chunk.text()).collect();
                        self.texts.push((words, text.abs_bounding_box()));
                    }
                    usvg::Node::Path(path) if path.stroke().is_some() => match path.fill() {
                        Some(_) => self.boxes.push(path.abs_bounding_box()),
                        None => self.edges.push(along(path)),
                    },
                    _ => {}
                }
            }
        }

        fn words(&self) -> String {
            self.texts.iter().map(|(words, _)| words.replace(' ', "")).collect()
        }

        /// The boxes with a text in them and no other box.
        fn nodes(&self) -> impl Iterator<Item = &Rect> {
            let has_box = |outer: &Rect| self.boxes.iter().any(|b| b != outer && is_in(b, outer));
            self.boxes.iter().filter(move |outer| {
                self.texts.iter().any(|(_, text)| is_in(&middle(text), outer)) && !has_box(outer)
            })
        }
    }

    fn along(path: &usvg::Path) -> Vec<Point> {
        let path = path.data().clone().transform(path.abs_transform()).unwrap();
        let mut points: Vec<Point> = vec![];
        for segment in path.segments() {
            let from = points.last().copied().unwrap_or_default();
            let mut curve = |a: Point, b: Point, to: Point| {
                points.extend((1..=20).map(|step| {
                    let t = step as f32 / 20.0;
                    let mix = |p: Point, q: Point| Point::from_xy(p.x + (q.x - p.x) * t, p.y + (q.y - p.y) * t);
                    let (p, q, r) = (mix(from, a), mix(a, b), mix(b, to));
                    mix(mix(p, q), mix(q, r))
                }));
            };
            match segment {
                PathSegment::MoveTo(to) => points.push(to),
                PathSegment::LineTo(to) => curve(from, to, to),
                PathSegment::QuadTo(a, to) => curve(a, a, to),
                PathSegment::CubicTo(a, b, to) => curve(a, b, to),
                PathSegment::Close => {}
            }
        }
        points
    }

    fn middle(of: &Rect) -> Rect {
        let (x, y) = ((of.left() + of.right()) / 2.0, (of.top() + of.bottom()) / 2.0);
        Rect::from_ltrb(x, y, x, y).unwrap()
    }

    fn is_in(inner: &Rect, outer: &Rect) -> bool {
        inner.left() >= outer.left()
            && inner.right() <= outer.right()
            && inner.top() >= outer.top()
            && inner.bottom() <= outer.bottom()
    }

    /// By how much two overlap, across and down.
    fn overlap(a: &Rect, b: &Rect) -> (f32, f32) {
        (a.right().min(b.right()) - a.left().max(b.left()), a.bottom().min(b.bottom()) - a.top().max(b.top()))
    }

    const SHAPES: [(&str, &str); 7] = [
        (
            "flowchart LR\n A --> B --> C\n A & B --> D\n A -- some text --> E[(Stock)]\n E --> F{{\"Six sides\"}}\n F -.->|\"quoted, label\"| G([Round ends])\n G ==> H((Ring))\n H --> A\n H --> J{Left?}\n J -->|yes| K\n J -->|no| C\n C --> C",
            "A B C D some text Stock Six sides quoted, label Round ends Ring Left? yes no K",
        ),
        (
            "flowchart TD\n subgraph one [First part]\n  A[\"Line one<br/>line two<br>line three\"] --> B\n end\n subgraph two [\"第二组：处理\"]\n  C[\"一段很长的中文标签，用来看看它会不会在合适的宽度换行而不是跑出方框\"] --> D[\"A long label with 中文 in it that has to be wrapped at a sensible width and not run out of its box\"]\n end\n B --> C\n D -->|\"回到 <br/> 开头\"| A",
            "First part Line one line two line three B 第二组：处理 一段很长的中文标签，用来看看它会不会在合适的宽度换行而不是跑出方框 A long label with 中文 in it that has to be wrapped at a sensible width and not run out of its box 回到开头",
        ),
        (
            "flowchart LR\n shop[Shop] <-->|Orders and changes| core\n phone[Phone] <-->|Questions, answers| core\n subgraph core [\"Planner (always on)\"]\n  log[(Every order<br/>as it came)]\n  day[Plan of the day]\n end\n core -->|Loading list, once more when it changes| van1[Van one]\n core -->|Loading list| van2[Van two]\n van1 -.->|Where it is| core",
            "Shop Orders and changes Phone Questions, answers Planner (always on) Every order as it came Plan of the day Loading list, once more when it changes Van one Loading list Van two Where it is",
        ),
        (
            "graph TD\n a[Start] --> b[Read] --> c[Check] --> d[Pack] --> e[Send] --> f[Done]\n f --> a\n e --> b\n d -->|try again| c\n a --> f\n b --> e",
            "Start Read Check Pack Send Done try again",
        ),
        (
            "sequenceDiagram\n participant U as 顾客<br/>Customer\n participant S as Shop\n U->>S: 第一行说明 first line<br/>第二行说明 second line, which is a good deal longer\n Note over U,S: 一条备注<br/>in two lines\n S-->>S: 自己处理\n alt 成功\n S-->>U: ok\n else 失败\n S-->>U: error\n end",
            "顾客 Customer Shop 第一行说明 first line 第二行说明 second line, which is a good deal longer 一条备注 in two lines 自己处理 成功 ok 失败 error",
        ),
        (
            "stateDiagram-v2\n [*] --> Idle\n Idle --> Busy: 开始 start\n Busy --> Idle: done\n state Busy {\n  [*] --> Reading\n  Reading --> Writing\n }\n Busy --> [*]",
            "Idle Busy 开始 start done Reading Writing",
        ),
        (
            "flowchart TB\n in[\"Input<br/>4096 × 8192\"]\n in --> p0[Part 0] --> w0[Work 0-15] --> r0[Z₀]\n in --> p1[Part 1] --> w1[Work 16-31] --> r1[Z₁]\n in --> p2[Part 2] --> w2[Work 32-47] --> r2[Z₂]\n in --> p3[Part 3] --> w3[Work 48-63] --> r3[Z₃]\n r0 & r1 & r2 & r3 --> sum[\"All of them, 合起来\"]",
            "Input 4096 × 8192 Part 0 Work 0-15 Z₀ Part 1 Part 2 Part 3 Z₃ All of them, 合起来",
        ),
    ];

    #[test]
    fn everything_is_drawn_in_its_place() {
        for (source, words) in SHAPES {
            let svg = drawn(source).unwrap_or_else(|| panic!("not drawn: {source}"));
            let places = Places::of(&svg);
            let all = places.words();
            for word in words.split(' ') {
                assert!(all.contains(word), "{word} is missing: {all}");
            }
            assert!(!all.contains("<br") && !all.contains('"'), "{all}");
            for (n, (text, at)) in places.texts.iter().enumerate() {
                for (other, there) in &places.texts[..n] {
                    let (across, down) = overlap(at, there);
                    assert!(across < 1.0 || down < 3.0, "{text} is over {other}");
                }
                for outer in places.boxes.iter().filter(|outer| is_in(&middle(at), outer)) {
                    let (across, down) = overlap(at, outer);
                    let whole = across > at.width() - 0.5 && down > at.height() - 0.5;
                    assert!(whole, "{text} is out of its box: {at:?} {outer:?}");
                }
            }
            let nodes: Vec<_> = places.nodes().collect();
            assert!(nodes.len() > 1 && !places.edges.is_empty(), "{source}");
            for edge in &places.edges {
                let ends = [edge[0], edge[edge.len() - 1]];
                let near = |p: &Point, of: &Rect, by: f32| {
                    p.x > of.left() - by && p.x < of.right() + by && p.y > of.top() - by && p.y < of.bottom() + by
                };
                // A frame of a sequence diagram ends in none, and neither do its lines to the feet.
                for node in nodes.iter().filter(|node| !ends.iter().any(|end| near(end, node, 14.0))) {
                    assert!(!edge.iter().any(|p| near(p, node, -4.0)), "an edge goes through {node:?} in {source}");
                }
            }
        }
    }

    #[test]
    fn what_cant_be_drawn_right_isnt_drawn() {
        for source in [
            "flowchart TD\n A[\"not closed --> B",
            "flowchart LR\n A -->|has {braces} (and more)| B",
            "flowchart LR\n A[\"$$x^2$$\"] --> B",
            "pie\n \"a\": 3",
            "What is this?",
            "",
        ] {
            assert!(drawn(source).is_none(), "{source}");
        }
    }
}

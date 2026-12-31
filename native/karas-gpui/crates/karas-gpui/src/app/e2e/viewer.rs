//! The viewer of a picture, worked as one works a picture on a Mac.

use gpui::PinchEvent;
use image::Rgb;

use super::*;

const LONG: &str = "```svg\n<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 1200 160\"><rect width=\"1200\" height=\"160\" fill=\"#e02020\"/></svg>\n```\n";

/// Tells by its colour which part of it is where.
pub(super) fn a_photo(core: &FakeCore) {
    let address = core.add_session("omp", "work");
    let cwd = core.terminal(&address)["cwd"].as_str().unwrap().to_string();
    let photo = image::RgbImage::from_fn(1800, 1200, |x, y| {
        Rgb([(x * 255 / 1799) as u8, (y * 255 / 1199) as u8, 40])
    });
    photo.save(format!("{cwd}/photo.png")).unwrap();
    core.reply(&address, "Look: ![photo](photo.png)");
}

pub(super) fn drawing(svg: &'static str) -> impl Fn(&FakeCore) {
    move |core| {
        let address = core.add_session("omp", "work");
        core.reply(&address, svg);
    }
}

/// Opens the only picture and waits until it rests.
pub(super) fn open(t: &mut E2e) {
    let is_picture = |id: &String| id.starts_with("md-img-") || id.starts_with("diag-body-");
    t.until("a picture", |t| t.all("").iter().any(is_picture));
    t.run(300);
    let picture = t.all("").into_iter().find(is_picture).unwrap();
    t.click(&picture);
    t.bounds("viewer-picture");
    t.run(500);
}

fn colour(t: &mut E2e, at: Point<Pixels>) -> [u8; 3] {
    let seen = t.picture_of(Bounds::centered_at(at, size(px(2.0), px(2.0))));
    let [r, g, b, _] = seen.get_pixel(1, 1).0;
    [r, g, b]
}

/// Which part of the photo is there, from 0 to 1 along and down.
#[track_caller]
pub(super) fn part(t: &mut E2e, at: Point<Pixels>) -> (f32, f32) {
    let [x, y, b] = colour(t, at);
    assert!(b.abs_diff(40) < 6, "the photo isn't at {at:?}");
    (f32::from(x) / 255.0, f32::from(y) / 255.0)
}

#[track_caller]
pub(super) fn assert_part(t: &mut E2e, at: Point<Pixels>, wanted: (f32, f32)) {
    let is = part(t, at);
    let off = (is.0 - wanted.0).abs().max((is.1 - wanted.1).abs());
    assert!(off < 0.012, "{is:?} is at {at:?} and not {wanted:?}");
}

/// How much of the photo is across 200 points of the window.
fn across(t: &mut E2e) -> f32 {
    let [left, right] = [620.0, 820.0].map(|x| part(t, point(px(x), px(450.0))).0);
    right - left
}

pub(super) fn pinch(t: &mut E2e, at: Point<Pixels>, delta: f32) {
    t.move_to(at, None);
    t.input(PlatformInput::Pinch(PinchEvent { position: at, delta, ..Default::default() }));
}

pub(super) fn scroll(t: &mut E2e, delta: ScrollDelta, modifiers: Modifiers) {
    let position = t.mouse;
    t.input(PlatformInput::Scroll(ScrollEvent { position, delta, modifiers, ..Default::default() }));
}

fn double_click(t: &mut E2e, at: Point<Pixels>) {
    t.move_to(at, None);
    for clicks in [1, 2] {
        t.press(MouseButton::Left, clicks);
        t.release(MouseButton::Left, clicks);
    }
    t.run(400);
}

#[test]
fn every_way_to_zoom_keeps_what_is_under_the_pointer() {
    e2e(a_photo, |t| {
        open(t);
        t.shot("fitted");
        let fitted = across(t);
        let at = point(px(500.0), px(330.0));
        let wanted = part(t, at);
        for _ in 0..5 {
            pinch(t, at, 0.08);
        }
        assert_part(t, at, wanted);
        let pinched = across(t);
        assert!(pinched < fitted * 0.75, "{pinched} of {fitted}");
        // Nor does it move once it is drawn anew.
        t.run(400);
        assert_part(t, at, wanted);

        let at = point(px(1010.0), px(610.0));
        let wanted = part(t, at);
        t.move_to(at, None);
        let held = Modifiers { platform: true, ..Default::default() };
        scroll(t, ScrollDelta::Pixels(point(px(0.0), px(60.0))), held);
        assert_part(t, at, wanted);
        let scrolled = across(t);
        assert!(scrolled < pinched * 0.8, "{scrolled} of {pinched}");
        // The wheel of a mouse, which has no other way.
        scroll(t, ScrollDelta::Lines(point(0.0, 2.0)), Modifiers::default());
        t.run(400);
        assert_part(t, at, wanted);
        let wheeled = across(t);
        assert!(wheeled < scrolled * 0.9, "{wheeled} of {scrolled}");

        // As often as one likes, it ends fitted.
        for _ in 0..40 {
            pinch(t, at, -0.2);
        }
        assert!((across(t) - fitted).abs() < 0.01);
        let at = point(px(430.0), px(300.0));
        let wanted = part(t, at);
        double_click(t, at);
        assert_part(t, at, wanted);
        assert!(across(t) < fitted * 0.5);
        t.shot("closer");
        double_click(t, at);
        assert!((across(t) - fitted).abs() < 0.01);
    });
}

#[test]
fn a_zoomed_picture_moves_with_the_hand_and_is_never_lost() {
    e2e(a_photo, |t| {
        open(t);
        let middle = point(px(720.0), px(466.0));
        for _ in 0..6 {
            pinch(t, middle, 0.15);
        }
        let wanted = part(t, middle);
        let to = middle + point(px(130.0), px(-90.0));
        t.drag(middle, to);
        assert_part(t, to, wanted);
        scroll(t, ScrollDelta::Pixels(point(px(-60.0), px(40.0))), Modifiers::default());
        assert_part(t, to + point(px(-60.0), px(40.0)), wanted);

        for (x, y) in [(1.0, 1.0), (-1.0, -1.0), (1.0, -1.0)] {
            for _ in 0..3 {
                let by = point(px(x * 90000.0), px(y * 90000.0));
                scroll(t, ScrollDelta::Pixels(by), Modifiers::default());
            }
            // Its corner, right at the edge of the window.
            let corner = point(
                if x > 0.0 { px(34.0) } else { px(1406.0) },
                if y > 0.0 { px(66.0) } else { px(866.0) },
            );
            let (along, down) = part(t, corner);
            let at_end = |part: f32, side: f32| if side > 0.0 { part < 0.03 } else { part > 0.97 };
            assert!(at_end(along, x) && at_end(down, y), "{along} {down} at {corner:?}");
        }
    });
}

#[test]
fn only_a_click_beside_the_picture_closes_it() {
    e2e(drawing(LONG), |t| {
        t.until("the drawing", |t| !t.all("diag-body-").is_empty());
        let body = t.all("diag-body-").remove(0);
        t.hover(&body);
        // Above where it will be: the second click of the two would close it again.
        let place = t.bounds(&body);
        t.move_to(point(place.center().x, place.top() + px(4.0)), None);
        t.press(MouseButton::Left, 1);
        t.release(MouseButton::Left, 1);
        t.bounds("viewer-picture");
        t.press(MouseButton::Left, 2);
        t.release(MouseButton::Left, 2);
        t.run(500);
        let picture = t.bounds("viewer-picture");
        assert!(picture.size.width > px(1300.0), "it isn't on the whole window: {picture:?}");
        let beside = point(px(400.0), picture.bottom() + px(120.0));
        for (from, to) in [(picture.center(), beside), (beside, beside + point(px(200.0), px(0.0)))] {
            t.drag(from, to);
            t.run(300);
            assert_eq!(t.bounds("viewer-picture"), picture);
        }
        t.click_at(picture.center());
        t.run(300);
        assert!(t.sees("viewer"));
        t.click_at(beside);
        t.until("the viewer to go", |t| !t.sees("viewer"));
    });
}

#[test]
fn the_keys_work_the_picture_and_then_the_composer_again() {
    e2e(a_photo, |t| {
        t.until("the photo", |t| !t.all("md-img-").is_empty());
        t.click("composer-input");
        t.type_text("draft");
        open(t);
        let size_of_text = t.app(|app, _| app.cfg.chat.font_size);
        let fitted = across(t);
        t.keys("+ cmd-=");
        t.run(300);
        let closer = across(t);
        assert!(closer < fitted * 0.6, "{closer} of {fitted}");
        let middle = point(px(720.0), px(466.0));
        let (x, y) = part(t, middle);
        t.keys("right down");
        t.run(300);
        let (right, down) = part(t, middle);
        assert!(right > x + 0.02 && down > y + 0.02, "{x} {y} became {right} {down}");
        t.keys("-");
        t.run(300);
        assert!(across(t) > closer * 1.2);
        t.keys("0");
        t.run(300);
        assert!((across(t) - fitted).abs() < 0.01);
        assert_eq!(t.app(|app, _| app.cfg.chat.font_size), size_of_text);
        t.keys("a escape");
        t.until("the viewer to go", |t| !t.sees("viewer"));
        t.type_text("ed");
        assert_eq!(t.app(|app, cx| app.composer_input.read(cx).text().to_string()), "drafted");
    });
}

/// Lines one point wide, and a mark to find a place by.
const FINE: &str = "```svg\n<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 600 300\"><defs><pattern id=\"p\" width=\"2\" height=\"2\" patternUnits=\"userSpaceOnUse\"><rect width=\"2\" height=\"2\" fill=\"#fff\"/><rect width=\"1\" height=\"2\" fill=\"#000\"/></pattern></defs><rect width=\"600\" height=\"300\" fill=\"url(#p)\"/><rect x=\"400\" y=\"140\" width=\"20\" height=\"20\" fill=\"#e00000\"/></svg>\n```\n";

/// The red mark, in pixels.
fn mark(picture: &image::RgbaImage) -> [u32; 4] {
    let red = picture.enumerate_pixels().filter(|(_, _, p)| p[0] > 170 && p[1] < 60 && p[2] < 60);
    red.fold([u32::MAX, u32::MAX, 0, 0], |[l, t, r, b], (x, y, _)| {
        [l.min(x), t.min(y), r.max(x), b.max(y)]
    })
}

#[test]
fn a_drawing_is_sharp_at_the_size_it_is_shown() {
    e2e(drawing(FINE), |t| {
        open(t);
        let at = t.bounds("viewer-picture");
        let at = point(at.left() + at.size.width * (410.0 / 600.0), at.center().y);
        for _ in 0..8 {
            pinch(t, at, 0.2);
        }
        let stretched = t.picture();
        t.run(700);
        let drawn = t.picture();
        t.shot("closer");
        let blurred = |picture: &image::RgbaImage| {
            let some = image::imageops::crop_imm(picture, 300, 800, 700, 100).to_image();
            some.pixels().filter(|p| (40..215).contains(&p[1])).count() as f32 / 70000.0
        };
        let (was, is) = (blurred(&stretched), blurred(&drawn));
        assert!(is < 0.12 && is < was * 0.5, "{is} is blurred, and {was} before");
        // At the same place as before, and also where it was drawn for another view.
        let [a, b] = [mark(&stretched), mark(&drawn)];
        assert!(a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 4), "{a:?} became {b:?}");
        scroll(t, ScrollDelta::Pixels(point(px(-150.0), px(50.0))), Modifiers::default());
        t.run(700);
        let moved = mark(&t.picture());
        let wanted = [b[0] - 300, b[1] + 100, b[2] - 300, b[3] + 100];
        assert!(moved.iter().zip(wanted).all(|(a, b)| a.abs_diff(b) <= 2), "{moved:?} {wanted:?}");
    });
}

const THEMED: &str = "```svg\n<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 400 200\"><rect width=\"400\" height=\"200\" fill=\"var(--fg)\"/></svg>\n```\n";

#[test]
fn an_open_picture_follows_the_theme_and_the_window() {
    e2e(drawing(THEMED), |t| {
        open(t);
        let middle = t.bounds("viewer-picture").center();
        assert!(colour(t, middle)[0] > 200);
        std::fs::create_dir_all(t.home.join("config")).unwrap();
        let light = r#"{ "appearance": "light", "theme": "paper" }"#;
        std::fs::write(t.home.join("config/settings.jsonc"), light).unwrap();
        t.until("the light theme", |t| t.app(|app, _| !app.theme.dark));
        t.run(600);
        assert!(colour(t, middle)[0] < 90);
        t.shot("light");

        let resize = |t: &mut E2e, width: f32, height: f32| {
            t.window(|window, _| window.resize(size(px(width), px(height))));
            t.cx.simulate_window_scale_factor_change(t.window.into(), 2.0);
            t.run(500);
            t.bounds("viewer-picture")
        };
        let small = resize(t, 500.0, 500.0);
        assert!(small.left() > px(8.0) && small.right() < px(492.0), "{small:?}");
        assert!((small.center().x - px(250.0)).abs() < px(1.0), "{small:?}");
        // What was looked at closely stays in the middle.
        for _ in 0..6 {
            pinch(t, small.center(), 0.3);
        }
        assert_eq!(t.bounds("viewer-picture").size.width, px(500.0));
        let large = resize(t, 1440.0, 900.0);
        assert!((large.center().x - px(720.0)).abs() < px(2.0), "{large:?}");
        assert!(large.size.width > px(600.0), "it was fitted again: {large:?}");
    });
}

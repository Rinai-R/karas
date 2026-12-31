//! Notes on a picture in the viewer, and where they go.

use super::viewer::{a_photo, assert_part, drawing, open, part, pinch, scroll};
use super::*;

const PICKED: [u8; 3] = [0x3e, 0x7b, 0xfa];
const DRAWN: [u8; 3] = [0xe5, 0x48, 0x4d];

/// What of a picture has the colour of a mark, in its pixels: left, top, right and bottom.
fn marked<P: image::Pixel<Subpixel = u8>>(
    picture: &image::ImageBuffer<P, Vec<u8>>,
    colour: [u8; 3],
    from: u32,
) -> Option<[u32; 4]> {
    let is_it = |p: &P| p.channels()[..3].iter().zip(colour).all(|(a, b)| a.abs_diff(b) < 8);
    let those = picture.enumerate_pixels().filter(|(_, y, p)| *y >= from && is_it(p));
    those.fold(None, |all, (x, y, _)| {
        let [l, t, r, b] = all.unwrap_or([x, y, x, y]);
        Some([l.min(x), t.min(y), r.max(x), b.max(y)])
    })
}

/// As [`marked`], of what is on the screen, without the bar and the numbers at the right.
fn on_picture(t: &mut E2e, colour: [u8; 3]) -> Option<[u32; 4]> {
    let mut seen = t.picture();
    let numbers = t.find("viewer-strip").or(t.find("viewer-list"));
    let right = numbers.map_or(u32::MAX, |at| 2 * f32::from(at.left()) as u32);
    seen.enumerate_pixels_mut().filter(|(x, ..)| *x >= right).for_each(|(.., p)| p.0 = [0; 4]);
    marked(&seen, colour, 120)
}

/// The tip of the only mark that was clicked.
#[track_caller]
fn tip(t: &mut E2e) -> Point<Pixels> {
    let [l, _, r, b] = on_picture(t, PICKED).expect("a mark");
    point(px((l + r) as f32 / 4.0), px(b as f32 / 2.0))
}

/// Right below its tip is what was clicked.
#[track_caller]
fn assert_points_at(t: &mut E2e, wanted: (f32, f32)) {
    let below = tip(t) + point(px(0.0), px(6.0));
    assert_part(t, below, wanted);
}

fn note(t: &mut E2e, text: &str) {
    t.bounds("viewer-note");
    t.type_text(text);
    t.keys("enter");
    t.until("the field to go", |t| !t.sees("viewer-note"));
}

fn copied(t: &mut E2e) -> String {
    t.until("the notes", |t| t.clipboard().contains("Notes on"));
    t.clipboard()
}

fn text_of_composer(t: &mut E2e) -> String {
    t.app(|app, cx| app.composer_input.read(cx).text().to_string())
}

fn chips(t: &E2e) -> usize {
    t.all("att-chip-").len()
}

#[test]
fn marks_stay_on_their_spot_and_go_out_there() {
    e2e(a_photo, |t| {
        t.window(|_, cx| cx.write_to_clipboard(gpui::ClipboardItem::new_string("before".into())));
        open(t);
        t.click("viewer-notes");
        let at = point(px(500.0), px(330.0));
        let wanted = part(t, at);
        t.click_at(at);
        t.shot("field");
        note(t, "Too dark");
        assert_points_at(t, wanted);

        // The drag draws and doesn't pan.
        let place = t.bounds("viewer-picture");
        let (from, to) = (point(px(700.0), px(600.0)), point(px(900.0), px(640.0)));
        let ends = [part(t, from), part(t, to)];
        t.drag(from, to);
        assert_eq!(t.bounds("viewer-picture"), place);
        t.bounds("viewer-note");
        t.keys("enter");

        for _ in 0..4 {
            pinch(t, point(px(640.0), px(420.0)), 0.12);
        }
        t.run(400);
        assert_points_at(t, wanted);
        let before = tip(t);
        scroll(t, ScrollDelta::Pixels(point(px(60.0), px(40.0))), Modifiers::default());
        t.run(300);
        let by = tip(t) - before;
        assert!((by.x - px(60.0)).abs() < px(1.5) && (by.y - px(40.0)).abs() < px(1.5), "{by:?}");
        assert_points_at(t, wanted);
        t.shot("closer");

        assert_eq!(t.clipboard(), "before");
        t.click("viewer-copy-notes");
        let text = copied(t);
        let photo = t.home.join("work/photo.png").display().to_string();
        let (words, saved) = text.split_once("\nThe picture with the marks: ").unwrap();
        assert_eq!(words, format!("Notes on {photo}:\n1. Too dark\n2. see the picture"));
        let out = image::open(saved).unwrap().to_rgb8();
        assert_eq!(out.dimensions(), (1800, 1200));
        let near = |a: u32, b: f32| (a as f32 - b).abs() < 14.0;
        let [l, _, r, b] = marked(&out, PICKED, 0).unwrap();
        assert!(near((l + r) / 2, wanted.0 * 1800.0) && near(b, wanted.1 * 1200.0), "{l} {r} {b} {wanted:?}");
        // Its number is where the line starts.
        let [l, _, r, b] = marked(&out, DRAWN, 0).unwrap();
        assert!(near(l + 16, ends[0].0 * 1800.0) && near(r, ends[1].0 * 1800.0), "{l} {r} {ends:?}");
        assert!(near(b, ends[1].1 * 1200.0), "{b} {ends:?}");

        t.keys("escape escape");
        t.until("the viewer to go", |t| !t.sees("viewer"));
        t.click("composer-input");
        t.keys("cmd-v");
        t.until("the picture", |t| chips(t) == 1);
        assert_eq!(text_of_composer(t), words);
        // Where only text goes, it says where the picture is.
        t.keys("cmd-a");
        t.app(|app, _| app.composer_input.clone()).update(&mut t.cx, |input, _| input.takes_files = false);
        t.keys("cmd-v");
        assert_eq!(text_of_composer(t), text);
    });
}

#[test]
fn no_escape_or_stray_click_loses_a_note() {
    e2e(a_photo, |t| {
        open(t);
        t.click("viewer-notes");
        let at = point(px(500.0), px(330.0));
        t.click_at(at);
        t.type_text("Half a 0-");
        t.keys("escape");
        assert!(t.sees("viewer-undo") && !t.sees("viewer-note"));
        let place = t.bounds("viewer-picture");
        t.click_at(at - point(px(0.0), px(20.0)));
        t.type_text("note");
        assert_eq!(t.bounds("viewer-picture"), place);
        // It only ends the note, and beside the picture it does nothing.
        t.click_at(point(px(900.0), px(500.0)));
        assert!(!t.sees("viewer-note"));
        t.click_at(point(px(20.0), px(500.0)));
        t.run(300);
        assert!(t.sees("viewer-undo") && !t.sees("viewer-note"));
        t.keys("escape");
        t.until("the mode to end", |t| !t.sees("viewer-undo"));
        assert!(on_picture(t, PICKED).is_none());
        t.keys("escape");
        t.until("the viewer to go", |t| !t.sees("viewer"));

        open(t);
        t.click("viewer-notes");
        tip(t);
        t.click("viewer-copy-notes");
        assert!(copied(t).contains("\n1. Half a 0-note\n"));

        // First what was typed, then the mark, and back.
        t.click_at(point(px(900.0), px(500.0)));
        let marks = |t: &mut E2e| t.app(|app, _| app.picture_notes.borrow().values().next().map_or(0, Vec::len));
        t.type_text("x");
        t.keys("cmd-z");
        assert!(t.sees("viewer-note") && marks(t) == 2);
        t.keys("cmd-z");
        assert!(!t.sees("viewer-note") && marks(t) == 1);
        t.keys("shift-cmd-z");
        assert_eq!(marks(t), 2);
        t.click_at(point(px(900.0), px(480.0)));
        t.click("viewer-remove-note");
        assert_eq!(marks(t), 1);
        t.click("viewer-undo");
        assert_eq!(marks(t), 2);
    });
}

const LONG: &str = "This is a note that has a lot to say about what is there and goes on for more lines than \
                    the field shows, so that it gets as high as it can and then begins to scroll its words, \
                    which it does from the fifth line on, wherever it is in the window.";

/// How far a point is from what is there, along and down, whichever is more.
fn away(of: Bounds<Pixels>, at: Point<Pixels>) -> f32 {
    let along = |at: Pixels, from: Pixels, to: Pixels| f32::from((from - at).max(at - to));
    along(at.x, of.left(), of.right()).max(along(at.y, of.top(), of.bottom()))
}

#[test]
fn the_field_never_lies_on_what_is_marked_and_stays_while_one_types() {
    e2e(a_photo, |t| {
        open(t);
        t.click("viewer-notes");
        t.run(300);
        let window = Bounds::new(Point::default(), size(px(1440.0), px(900.0)));
        let check = |t: &mut E2e, away: &dyn Fn(Bounds<Pixels>) -> f32, least: f32| {
            let short = t.bounds("viewer-note");
            assert!(away(short) >= least, "{short:?} is only {} away", away(short));
            t.type_text(LONG);
            let long = t.bounds("viewer-note");
            assert!(away(long) >= least, "{long:?} is only {} away", away(long));
            assert!(window.contains(&long.origin) && window.contains(&long.bottom_right()), "{long:?}");
            assert!(long.size.height > short.size.height * 2.0);
            assert!((long.left(), long.top()) == (short.left(), short.top()) || long.bottom() == short.bottom());
            t.click("viewer-remove-note");
            assert!(!t.sees("viewer-note"));
        };
        for (x, y) in [(500.0, 330.0), (1325.0, 868.0), (110.0, 868.0), (720.0, 770.0), (1330.0, 62.0), (110.0, 62.0)] {
            let at = point(px(x), px(y));
            t.click_at(at);
            check(t, &|field| away(field, at), 27.0);
        }
        for ([x, y], [to_x, to_y]) in [([300.0, 200.0], [600.0, 400.0]), ([300.0, 600.0], [900.0, 868.0]), ([200.0, 70.0], [420.0, 868.0]), ([800.0, 70.0], [1330.0, 868.0])] {
            t.drag(point(px(x), px(y)), point(px(to_x), px(to_y)));
            let stroke = Bounds::from_corners(point(px(x), px(y)), point(px(to_x), px(to_y)));
            let apart = |field: Bounds<Pixels>| {
                let along = (field.left() - stroke.right()).max(stroke.left() - field.right());
                f32::from(along.max(field.top() - stroke.bottom()).max(stroke.top() - field.bottom()))
            };
            check(t, &apart, 5.0);
        }

        // Around all of it there is no room, so it is written in the list, which is beside the picture.
        t.drag(point(px(120.0), px(66.0)), point(px(1320.0), px(868.0)));
        t.run(500);
        assert!(!t.sees("viewer-note"));
        let list = t.bounds("viewer-list");
        assert!(t.bounds("viewer-picture").right() <= list.left());
        t.type_text("All of it");
        t.keys("enter");
        t.run(500);
        assert!(!t.sees("viewer-list") && t.bounds("viewer-picture").right() > list.left());
        assert_eq!(kept(t), ["All of it"]);
    });
}

#[test]
fn the_words_of_a_note_show_at_its_number_and_a_click_changes_them() {
    e2e(a_photo, |t| {
        open(t);
        t.click("viewer-notes");
        let (one, two) = (point(px(500.0), px(330.0)), point(px(1300.0), px(120.0)));
        for (at, words) in [(one, "The first"), (two, "The second")] {
            t.click_at(at);
            note(t, words);
        }
        let nowhere = point(px(800.0), px(700.0));
        t.move_to(nowhere, None);
        assert!(t.all("viewer-words-").is_empty());
        t.move_to(one - point(px(0.0), px(23.0)), None);
        let words = t.bounds("viewer-words-0");
        assert!(away(words, one) >= 27.0, "{words:?}");
        // At the right, too, and not on the mark that is right there.
        t.hover("viewer-number-1");
        let words = t.bounds("viewer-words-1");
        assert!(away(words, two) >= 27.0, "{words:?}");
        // Nor on another one.
        t.hover("viewer-number-0");
        let words = t.bounds("viewer-words-0");
        assert!(away(words, two) >= 27.0 && away(words, one) >= 27.0, "{words:?}");
        t.shot("words");
        t.move_to(nowhere, None);
        assert!(t.all("viewer-words-").is_empty());

        // A click goes on from one to the other.
        t.click("viewer-number-0");
        t.type_text("!");
        t.click_at(two - point(px(0.0), px(23.0)));
        t.bounds("viewer-note");
        t.type_text("?");
        t.keys("enter");
        assert_eq!(kept(t), ["The first!", "The second?"]);
        t.click("viewer-number-0");
        t.click("viewer-remove-note");
        assert_eq!(kept(t), ["The second?"]);

        // One that is out of sight comes back into it.
        for _ in 0..8 {
            pinch(t, point(px(200.0), px(860.0)), 0.3);
        }
        t.run(400);
        assert!(on_picture(t, PICKED).is_none());
        t.move_to(nowhere, None);
        t.click("viewer-number-0");
        t.run(500);
        let field = t.bounds("viewer-note");
        let [l, _, r, b] = on_picture(t, PICKED).expect("the mark");
        assert!(away(field, point(px((l + r) as f32 / 4.0), px(b as f32 / 2.0))) >= 20.0);
    });
}

#[test]
fn the_list_of_notes_stays_unfolded() {
    let first = |t: &mut E2e| {
        open(t);
        t.click("viewer-notes");
        assert!(!t.sees("viewer-list") && !t.sees("viewer-strip"));
        let at = point(px(500.0), px(330.0));
        let wanted = part(t, at);
        t.click_at(at);
        note(t, "The first");
        assert!(!t.sees("viewer-list"));
        t.click("viewer-fold");
        t.run(400);
        let list = t.bounds("viewer-list");
        assert!(t.bounds("viewer-picture").right() <= list.left());
        t.move_to(point(px(700.0), px(890.0)), None);
        assert!(t.sees("viewer-row-0") && !t.sees("viewer-strip"));
        assert_points_at(t, wanted);
        // It is still written at the mark.
        t.click("viewer-row-0");
        assert!(t.bounds("viewer-note").right() <= list.left());
        t.type_text(" one");
        t.keys("enter");
        assert_eq!(kept(t), ["The first one"]);
        t.shot("list");
    };
    e2e_and_again(a_photo, first, |t| {
        open(t);
        assert!(!t.sees("viewer-list"));
        t.click("viewer-notes");
        t.bounds("viewer-list");
        t.click("viewer-fold");
        t.run(400);
        assert!(!t.sees("viewer-list"));
    });
}

fn two_sessions(core: &FakeCore) {
    a_photo(core);
    let other = core.add_session("omp", "other");
    core.reply(&other, "Nothing to see.");
}

#[test]
fn notes_go_to_the_session_the_picture_is_from() {
    e2e(two_sessions, |t| {
        t.open_session("t1");
        t.click("composer-input");
        t.type_text("Please");
        let mark = |t: &mut E2e, text: &str| {
            open(t);
            t.click("viewer-notes");
            t.click_at(point(px(500.0), px(330.0)));
            note(t, text);
        };
        mark(t, "Larger");
        t.click("viewer-put-notes");
        t.until("the viewer to go", |t| !t.sees("viewer"));
        t.until("the picture", |t| chips(t) == 1);
        t.shot("put");
        let photo = t.home.join("work/photo.png").display().to_string();
        let first = format!("Please\n\nNotes on {photo}:\n1. Larger");
        assert_eq!(text_of_composer(t), first);
        assert!(t.core.calls("terminal.send").is_empty() && t.clipboard().is_empty());
        t.type_text("!");
        assert_eq!(text_of_composer(t), format!("{first}!"));

        // They are in the message now, and not on the picture anymore.
        open(t);
        t.click("viewer-notes");
        assert!(on_picture(t, PICKED).is_none());
        t.click_at(point(px(600.0), px(330.0)));
        note(t, "Smaller");
        // Another session is shown below it meanwhile.
        t.app(|app, cx| app.select_pane("hc:t2".into(), cx));
        t.run(100);
        t.click("viewer-put-notes");
        t.until("the viewer to go", |t| !t.sees("viewer"));
        t.run(300);
        assert_eq!((text_of_composer(t).as_str(), chips(t)), ("", 0));
        t.open_session("t1");
        t.until("both pictures", |t| chips(t) == 2);
        assert_eq!(text_of_composer(t), format!("{first}!\n\nNotes on {photo}:\n1. Smaller"));
        t.click("composer-input");
        t.keys("enter");
        t.until("the message", |t| t.core.calls("terminal.send").len() == 1);
        assert!(t.core.pasted("t1").matches("notes-photo-").count() == 2);
    });
}

/// As `E2e::input`, but nothing that was begun in the background gets on.
fn while_it_draws(t: &mut E2e, event: PlatformInput) {
    t.window(|window, cx| {
        window.dispatch_event(event, cx);
        window.refresh();
        window.draw(cx).clear(cx);
    });
}

fn click_while_it_draws(t: &mut E2e, position: Point<Pixels>) {
    let (button, modifiers) = (MouseButton::Left, Modifiers::default());
    while_it_draws(t, PlatformInput::MouseMove(MouseMoveEvent { position, pressed_button: None, modifiers }));
    let down = MouseDownEvent { button, position, modifiers, click_count: 1, first_mouse: false };
    while_it_draws(t, PlatformInput::MouseDown(down));
    while_it_draws(t, PlatformInput::MouseUp(MouseUpEvent { button, position, modifiers, click_count: 1 }));
}

fn press_while_it_draws(t: &mut E2e, keys: &'static str) {
    for key in keys.split(' ') {
        let key = Keystroke::parse(key).unwrap();
        t.window(|window, cx| {
            window.dispatch_keystroke(key, cx);
            window.refresh();
            window.draw(cx).clear(cx);
        });
    }
}

fn kept(t: &mut E2e) -> Vec<String> {
    t.app(|app, _| {
        let notes = app.picture_notes.borrow();
        notes.values().flatten().map(|mark| mark.note.clone()).collect()
    })
}

#[test]
fn no_note_is_lost_while_others_go_into_the_message() {
    e2e(a_photo, |t| {
        open(t);
        t.click("viewer-notes");
        let at = point(px(500.0), px(330.0));
        t.click_at(at);
        note(t, "Larger");
        let put = t.bounds("viewer-put-notes").center();

        // Closed before they are in the message, they stay with the picture.
        click_while_it_draws(t, put);
        press_while_it_draws(t, "escape escape");
        t.until("the viewer to go", |t| !t.sees("viewer"));
        t.run(300);
        assert_eq!((text_of_composer(t).as_str(), chips(t)), ("", 0));
        assert_eq!(kept(t), ["Larger"]);

        open(t);
        t.click("viewer-notes");
        click_while_it_draws(t, put);
        click_while_it_draws(t, point(px(900.0), px(500.0)));
        press_while_it_draws(t, "x");
        assert_eq!(kept(t), ["Larger"], "a mark that would be forgotten");
        // On the mark itself.
        click_while_it_draws(t, at - point(px(0.0), px(20.0)));
        press_while_it_draws(t, "x backspace cmd-z shift-cmd-z");
        assert_eq!(kept(t), ["Larger"], "a change that would be forgotten");
        let undo = t.find("viewer-undo").unwrap().center();
        click_while_it_draws(t, undo);
        assert_eq!(kept(t), ["Larger"], "an undo that would be forgotten");
        // It moves all the same.
        let before = t.find("viewer-picture").unwrap();
        let pinch = gpui::PinchEvent { position: at, delta: 0.3, ..Default::default() };
        while_it_draws(t, PlatformInput::Pinch(pinch));
        assert!(t.find("viewer-picture").unwrap().size.width > before.size.width);
        assert!(text_of_composer(t).is_empty(), "it was done before all that");

        t.until("the viewer to go", |t| !t.sees("viewer"));
        t.until("the picture", |t| chips(t) == 1);
        assert!(text_of_composer(t).ends_with(":\n1. Larger"));
        assert!(kept(t).is_empty());
    });
}

#[test]
fn notes_from_the_side_chat_go_there_with_the_path() {
    let photo_of = |core: &FakeCore| {
        a_photo(core);
        core.reply("t1", "No picture here.");
    };
    e2e(photo_of, |t| {
        t.keys("cmd-alt-s");
        t.click("side-input");
        t.type_text("Show me");
        t.keys("enter");
        t.until("the side chat", |t| t.core.calls("terminal.run").len() == 1);
        t.core.reply("t2", "Look: ![photo](photo.png)");
        let side = t.bounds("side-input").left();
        t.until("its picture", |t| t.all("md-img-").iter().any(|id| t.find(id).is_some_and(|at| at.left() > side - px(40.0))));
        t.run(300);
        let of_side = |t: &E2e, id: &String| t.find(id).is_some_and(|at| at.left() > side - px(40.0));
        let picture = t.all("md-img-").into_iter().find(|id| of_side(t, id)).unwrap();
        t.click(&picture);
        t.run(500);
        t.click("viewer-notes");
        t.click_at(point(px(500.0), px(330.0)));
        note(t, "Larger");
        t.click("viewer-put-notes");
        t.until("the viewer to go", |t| !t.sees("viewer"));
        t.type_text("!");
        let text = t.app(|app, cx| app.side_input.read(cx).text().to_string());
        assert!(text.contains("\n1. Larger\nThe picture with the marks: /"), "{text}");
        assert!(text.ends_with(".png!"), "{text}");
        assert_eq!((text_of_composer(t).as_str(), chips(t)), ("", 0));
    });
}

const CLEAR: &str = "```svg\n<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 400 200\"><rect x=\"150\" y=\"50\" width=\"100\" height=\"100\" fill=\"#10a040\"/><text x=\"160\" y=\"40\" fill=\"#10a040\">Orders</text></svg>\n```\n";

#[test]
fn a_diagram_goes_out_on_the_ground_it_was_drawn_for() {
    e2e(drawing(CLEAR), |t| {
        let look = |t: &mut E2e| {
            open(t);
            t.click("viewer-notes");
            let middle = t.bounds("viewer-picture").center();
            // The marks of the last time are still there.
            if on_picture(t, PICKED).is_none() {
                t.click_at(middle);
                note(t, "Rename");
            }
            t.window(|_, cx| cx.write_to_clipboard(gpui::ClipboardItem::new_string(String::new())));
            t.click("viewer-copy-notes");
            let text = copied(t);
            assert!(text.starts_with("Notes on the svg diagram “Orders”:\n1. Rename\n"), "{text}");
            t.keys("escape escape");
            t.until("the viewer to go", |t| !t.sees("viewer"));
            image::open(text.rsplit(": ").next().unwrap()).unwrap().to_rgb8()
        };
        let dark = look(t);
        assert_eq!(dark.dimensions(), (800, 400));
        assert!(dark.get_pixel(5, 5).0.iter().all(|part| *part < 60));
        let [l, _, r, b] = marked(&dark, PICKED, 0).unwrap();
        assert!((l + r) / 2 > 396 && (l + r) / 2 < 404 && b > 194 && b < 204, "{l} {r} {b}");
        std::fs::create_dir_all(t.home.join("config")).unwrap();
        let light = r#"{ "appearance": "light", "theme": "paper" }"#;
        std::fs::write(t.home.join("config/settings.jsonc"), light).unwrap();
        t.until("the light theme", |t| t.app(|app, _| !app.theme.dark));
        t.run(600);
        assert!(look(t).get_pixel(5, 5).0.iter().all(|part| *part > 220));
    });
}

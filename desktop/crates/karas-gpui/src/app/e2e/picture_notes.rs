//! Notes on a picture in the viewer, and where they go.

use karas_core::system::i18n::Lang;

use super::viewer::{a_photo, assert_part, drawing, open, part, pinch, scroll};
use super::*;
use crate::picture::noting::shortened;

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

/// As [`marked`], of what is on the screen, without the words, the bar and the numbers at the right.
fn on_picture(t: &mut E2e, colour: [u8; 3]) -> Option<[u32; 4]> {
    let mut seen = t.picture();
    let cards = t.all("viewer-words-").into_iter().chain(["viewer-note".into()]);
    for card in cards.filter_map(|id| t.find(&id)).collect::<Vec<_>>() {
        let pixels = card.map(|along| (2.0 * f32::from(along)) as u32);
        // Their edge has the colour of the mark too.
        let (right, bottom) = (pixels.right() + 4, pixels.bottom() + 4);
        for y in pixels.top().saturating_sub(4)..bottom.min(seen.height()) {
            for x in pixels.left().saturating_sub(4)..right.min(seen.width()) {
                seen.get_pixel_mut(x, y).0 = [0; 4];
            }
        }
    }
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
        let marks = |t: &mut E2e| kept(t).len();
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
            assert!(long.top() == short.top() || long.bottom() == short.bottom());
            // It makes room for more words only at the edge.
            assert!(long.left() == short.left() || long.right() > px(1376.0), "{long:?} {short:?}");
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

/// Where the words of a mark are, which has to be next to it and not on it.
#[track_caller]
fn words_near(t: &mut E2e, mark: usize, at: Point<Pixels>) -> Bounds<Pixels> {
    let words = t.bounds(&format!("viewer-words-{mark}"));
    let far = away(words, at);
    assert!((27.0..80.0).contains(&far), "{words:?} is {far} away from {at:?}");
    words
}

fn close_to(a: Bounds<Pixels>, b: Bounds<Pixels>) -> bool {
    (a.left() - b.left()).abs() < px(1.0) && (a.top() - b.top()).abs() < px(1.0)
}

#[test]
fn the_words_of_a_note_stay_beside_its_mark() {
    e2e(a_photo, |t| {
        open(t);
        t.click("viewer-notes");
        let (one, two) = (point(px(500.0), px(330.0)), point(px(1300.0), px(120.0)));
        let nowhere = point(px(800.0), px(700.0));
        t.click_at(one);
        t.type_text("The first");
        t.move_to(nowhere, None);
        // The field becomes the words, and not a letter moves. The caret is behind these.
        let field = t.bounds("viewer-note");
        let letters = Bounds::new(field.origin + point(px(26.0), px(4.0)), size(px(46.0), px(22.0)));
        let written = t.picture_of(letters);
        t.keys("enter");
        t.run(100);
        let first = words_near(t, 0, one);
        assert!(close_to(first, field) && !t.sees("viewer-note"), "{first:?} {field:?}");
        let moved = difference(&t.picture_of(letters), &written);
        assert!(moved < 12, "{moved} pixels of the words changed");
        t.click_at(two);
        t.type_text("The second");
        assert_eq!(t.bounds("viewer-words-0"), first);
        let field = t.bounds("viewer-note");
        t.keys("escape");
        t.move_to(nowhere, None);
        assert_eq!(t.bounds("viewer-words-0"), first);
        assert!(close_to(words_near(t, 1, two), field));
        t.shot("words");

        // They light up at the right and the other way round.
        t.hover("viewer-words-0");
        assert!(t.app(|app, cx| app.viewer.as_ref().unwrap().read(cx).lit()) == [true, false]);
        t.hover("viewer-number-1");
        assert!(t.app(|app, cx| app.viewer.as_ref().unwrap().read(cx).lit()) == [false, true]);
        assert!(!t.sees("viewer-remove-words") && t.all("viewer-hidden-words-").is_empty());

        // A click on them goes on right there, from one to the other.
        t.click("viewer-words-0");
        assert!(close_to(t.bounds("viewer-note"), first) && !t.sees("viewer-words-0"));
        t.type_text("!");
        t.click("viewer-words-1");
        t.type_text("?");
        t.keys("enter");
        assert_eq!(kept(t), ["The first!", "The second?"]);
        // Nothing can be drawn from there, but from elsewhere across them.
        let words = t.bounds("viewer-words-0");
        t.drag(words.center(), nowhere);
        t.run(60);
        assert!(!t.sees("viewer-note") && kept(t).len() == 2);
        t.drag(point(words.left() - px(60.0), words.center().y), point(words.right() + px(60.0), words.center().y));
        assert!(t.sees("viewer-note") && kept(t).len() == 3);
        // They make way for it, and are where they were or elsewhere once it is undone.
        t.keys("escape");
        t.move_to(nowhere, None);
        let away = t.bounds("viewer-words-0");
        assert!(away.bottom() < words.center().y - px(3.0) || away.top() > words.center().y + px(3.0), "{away:?}");
        t.keys("cmd-z");
        t.run(60);
        assert!(!t.sees("viewer-words-2") && t.sees("viewer-words-0") && kept(t).len() == 2);

        // They go when they are removed there.
        t.hover("viewer-words-0");
        t.click("viewer-remove-words");
        assert_eq!(kept(t), ["The second?"]);
        t.move_to(nowhere, None);
        assert!(!t.sees("viewer-words-1") && !t.sees("viewer-note"));
        words_near(t, 0, two);

        // Without words they ask for some.
        t.click_at(one);
        t.keys("escape");
        t.click("viewer-words-1");
        t.type_text("Later");
        t.keys("enter");
        assert_eq!(kept(t), ["The second?", "Later"]);

        // They are there at once when it is opened again.
        t.keys("escape escape");
        t.until("the viewer to go", |t| !t.sees("viewer"));
        open(t);
        t.click("viewer-notes");
        t.run(300);
        words_near(t, 0, two);
        words_near(t, 1, one);
    });
}

#[test]
fn words_go_along_with_the_picture() {
    e2e(a_photo, |t| {
        open(t);
        t.click("viewer-notes");
        let one = point(px(500.0), px(330.0));
        t.click_at(one);
        note(t, "The first");
        let size_before = t.bounds("viewer-words-0").size;
        for _ in 0..4 {
            pinch(t, point(px(640.0), px(420.0)), 0.12);
        }
        t.run(400);
        let (at, words) = (tip(t), t.bounds("viewer-words-0"));
        assert_eq!(words.size, size_before);
        words_near(t, 0, at);
        // Also with the pointer on them.
        t.move_to(words.center(), None);
        scroll(t, ScrollDelta::Pixels(point(px(60.0), px(40.0))), Modifiers::default());
        t.run(300);
        let now = t.bounds("viewer-words-0");
        assert!(close_to(now, words + point(px(60.0), px(40.0))), "{now:?} {words:?}");
        // Out of sight they don't stay at the edge.
        t.move_to(point(px(200.0), px(800.0)), None);
        for _ in 0..8 {
            pinch(t, point(px(200.0), px(860.0)), 0.3);
        }
        t.run(400);
        assert!(!t.sees("viewer-words-0") && on_picture(t, PICKED).is_none());
        // Its number shows them, and brings it back.
        t.hover("viewer-number-0");
        t.bounds("viewer-hidden-words-0");
        t.click("viewer-number-0");
        t.run(500);
        let field = t.bounds("viewer-note");
        let at = tip(t);
        assert!(away(field, at) >= 20.0, "{field:?} {at:?}");
    });
}

#[test]
fn many_words_hide_no_mark_and_not_each_other() {
    e2e(a_photo, |t| {
        open(t);
        t.click("viewer-notes");
        let mut tips = Vec::new();
        for at in 0..24 {
            let tip = point(px(420.0 + (at % 6) as f32 * 62.0), px(250.0 + (at / 6) as f32 * 66.0));
            // Below words nothing can be begun.
            if t.all("viewer-words-").iter().any(|id| t.find(id).is_some_and(|words| words.dilate(px(2.0)).contains(&tip))) {
                continue;
            }
            t.drag(tip, tip + point(px(14.0), px(6.0)));
            tips.push(tip);
            assert_eq!(kept(t).len(), tips.len(), "nothing was drawn at {tip:?}: {:?}", t.all("viewer-"));
            t.type_text(&format!("Note {at}"));
            t.keys("enter");
        }
        t.move_to(point(px(1000.0), px(840.0)), None);
        t.run(100);
        let words: Vec<_> = t.all("viewer-words-").iter().filter_map(|id| t.find(id)).collect();
        assert!(words.len() >= 6 && words.len() < tips.len(), "{} of {}", words.len(), tips.len());
        for (at, card) in words.iter().enumerate() {
            assert!(words[..at].iter().all(|other| !other.intersects(card)), "{words:?}");
            assert!(tips.iter().all(|tip| !card.contains(tip)), "{card:?}");
        }
        t.shot("many");
        // One without room says it when asked.
        let all = t.all("viewer-words-");
        let hidden = (0..tips.len()).find(|mark| !all.contains(&format!("viewer-words-{mark}"))).unwrap();
        t.move_to(tips[hidden], None);
        t.run(60);
        t.bounds(&format!("viewer-hidden-words-{hidden}"));
        t.move_to(point(px(1000.0), px(840.0)), None);
        // All have room once one is near enough.
        for _ in 0..8 {
            pinch(t, tips[0], 0.3);
        }
        t.run(400);
        let near: Vec<_> = t.all("viewer-words-").iter().filter_map(|id| t.find(id)).collect();
        assert!(!near.is_empty());
        for (at, card) in near.iter().enumerate() {
            assert!(near[..at].iter().all(|other| !other.intersects(card)), "{near:?}");
        }
    });
}

#[test]
fn a_long_note_shows_two_lines_until_it_is_read() {
    e2e(a_photo, |t| {
        open(t);
        t.click("viewer-notes");
        let at = point(px(500.0), px(330.0));
        t.click_at(at);
        note(t, LONG);
        t.move_to(point(px(900.0), px(700.0)), None);
        let short = t.bounds("viewer-words-0");
        assert!(short.size.width <= px(300.0) && short.size.height < px(54.0), "{short:?}");
        t.shot("short");
        for text in [LONG, "这条线看不出是哪一天晚到的，能不能把超过两小时的那几天标出来，并在旁边写上原因？如果是下雨，就用另一种颜色。"] {
            let short = t.window(|window, _| shortened(text, 2, window)).expect("more than two lines");
            assert!(short.ends_with('…') && text.starts_with(short.trim_end_matches('…')), "{short}");
            assert!(t.window(|window, _| shortened(&short, 2, window)).is_none(), "{short} takes more than two lines");
        }
        t.hover("viewer-words-0");
        let long = t.bounds("viewer-words-0");
        assert!(close_to(long, short) && long.size.height > px(100.0), "{long:?}");
        t.shot("long");
        // Near the edge it is above, and no larger than there is room for.
        t.click_at(point(px(700.0), px(860.0)));
        note(t, LONG);
        t.hover("viewer-words-1");
        let long = t.bounds("viewer-words-1");
        assert!(long.bottom() <= px(860.0 - 27.0) && long.size.height > px(100.0), "{long:?}");
        t.shot("edge");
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
        // Another session is shown below it meanwhile.
        t.app(|app, cx| app.select_pane("hc:t2".into(), cx));
        t.run(100);
        t.click_at(point(px(600.0), px(330.0)));
        note(t, "Smaller");
        t.click("viewer-put-notes");
        t.until("the viewer to go", |t| !t.sees("viewer"));
        assert!(text_of_composer(t).is_empty() && kept(t).is_empty() && !t.sees("composer-notes"));
        t.open_session("t1");
        t.bounds("composer-notes-0");
        assert_eq!((text_of_composer(t).as_str(), kept(t)), ("Please", vec!["Larger".into(), "Smaller".into()]));
        assert!(t.core.calls("terminal.send").is_empty() && t.clipboard().is_empty());

        // They are still on the picture, until none is left.
        open(t);
        t.click("viewer-notes");
        t.click("viewer-number-0");
        t.click("viewer-remove-note");
        t.click("viewer-number-0");
        t.click("viewer-remove-note");
        assert!(kept(t).is_empty());
        t.click("viewer-undo");
        assert_eq!(kept(t), ["Smaller"]);
    });
}

/// Where each mark is in the window.
fn lines(t: &mut E2e) -> Vec<Vec<Point<f32>>> {
    let place = t.bounds("viewer-picture").map(f32::from);
    let at = |&[x, y]: &[f32; 2]| place.origin + point(x * place.size.width, y * place.size.height);
    t.app(|app, _| {
        let marks = app.notes.here.iter().flat_map(|picture| &picture.marks);
        marks.map(|mark| mark.line.iter().map(at).collect()).collect()
    })
}

/// The left, top, right and bottom of a mark.
#[track_caller]
fn assert_around(t: &mut E2e, mark: usize, wanted: [f32; 4]) {
    let line = lines(t).remove(mark);
    let of = |along: fn(&Point<f32>) -> f32, pick: fn(f32, f32) -> f32| line.iter().map(along).reduce(pick).unwrap();
    let is = [of(|at| at.x, f32::min), of(|at| at.y, f32::min), of(|at| at.x, f32::max), of(|at| at.y, f32::max)];
    assert!(is.iter().zip(wanted).all(|(is, wanted)| (is - wanted).abs() < 1.5), "{is:?} and not {wanted:?}");
}

#[test]
fn a_mark_is_dragged_and_a_click_on_it_still_writes() {
    e2e(a_photo, |t| {
        open(t);
        t.click("viewer-notes");
        let at = point(px(500.0), px(330.0));
        t.click_at(at);
        note(t, "Too dark");
        let number = |at: Point<Pixels>| at - point(px(0.0), px(23.0));
        let to = at + point(px(140.0), px(100.0));
        let wanted = part(t, to + point(px(0.0), px(6.0)));
        t.drag(number(at), number(to));
        assert!(!t.sees("viewer-note") && lines(t).len() == 1, "it drew something or asks for words");
        assert_around(t, 0, [640.0, 430.0, 640.0, 430.0]);
        t.move_to(point(px(900.0), px(800.0)), None);
        assert_points_at(t, wanted);
        words_near(t, 0, to);
        t.keys("cmd-z");
        assert_around(t, 0, [500.0, 330.0, 500.0, 330.0]);
        t.keys("shift-cmd-z");
        assert_around(t, 0, [640.0, 430.0, 640.0, 430.0]);

        // A hand that isn't quite still clicks.
        t.drag(number(to), number(to) + point(px(2.0), px(1.0)));
        t.bounds("viewer-note");
        t.type_text("!");
        t.keys("enter");
        assert_around(t, 0, [640.0, 430.0, 640.0, 430.0]);
        assert_eq!(kept(t), ["Too dark!"]);

        // It never leaves the picture, and the pointer may.
        let place = t.bounds("viewer-picture").map(f32::from);
        t.drag(number(to), point(px(5.0), px(899.0)));
        assert_around(t, 0, [place.left(), place.bottom(), place.left(), place.bottom()]);
        t.click("viewer-undo");

        // Given up half way, it is where it was, and one still takes notes.
        t.move_to(number(to), None);
        t.press(MouseButton::Left, 1);
        t.move_to(at, Some(MouseButton::Left));
        t.keys("escape");
        t.release(MouseButton::Left, 1);
        assert!(t.sees("viewer-undo") && !t.sees("viewer-note"));
        assert_around(t, 0, [640.0, 430.0, 640.0, 430.0]);
        // Let go where the window doesn't hear of it, it stays.
        t.move_to(number(to), None);
        t.press(MouseButton::Left, 1);
        t.move_to(number(at), Some(MouseButton::Left));
        t.move_to(point(px(900.0), px(800.0)), None);
        assert_around(t, 0, [500.0, 330.0, 500.0, 330.0]);
        t.keys("cmd-z");
        assert_around(t, 0, [640.0, 430.0, 640.0, 430.0]);

        // Closer, it goes as far as the pointer there too.
        for _ in 0..4 {
            pinch(t, point(px(640.0), px(430.0)), 0.12);
        }
        t.run(400);
        let (at, by) = (tip(t), point(px(50.0), px(-40.0)));
        t.drag(number(at), number(at) + by);
        assert!(!t.sees("viewer-note"), "it drew");
        t.move_to(point(px(300.0), px(800.0)), None);
        let off = tip(t) - at - by;
        assert!(off.x.abs() < px(1.5) && off.y.abs() < px(1.5), "{off:?}");
    });
}

#[test]
fn what_was_drawn_is_moved_by_its_line_and_resized_by_its_corners() {
    e2e(a_photo, |t| {
        open(t);
        t.click("viewer-notes");
        t.drag(point(px(700.0), px(500.0)), point(px(900.0), px(640.0)));
        t.type_text("abc");
        // While it is written it goes on being written.
        t.drag(point(px(800.0), px(570.0)), point(px(760.0), px(550.0)));
        assert_around(t, 0, [660.0, 480.0, 860.0, 620.0]);
        t.type_text("d");
        assert_eq!(kept(t), ["abcd"]);
        // Undone in the order it was done.
        t.keys("cmd-z");
        assert_eq!(kept(t), ["abc"]);
        assert_around(t, 0, [660.0, 480.0, 860.0, 620.0]);
        t.keys("cmd-z");
        assert_eq!(kept(t), ["abc"]);
        assert_around(t, 0, [700.0, 500.0, 900.0, 640.0]);

        // The corners are there once the pointer is on the line, and on the way to them.
        let away = point(px(1000.0), px(800.0));
        t.move_to(away, None);
        let corner = Bounds::centered_at(point(px(900.0), px(500.0)), size(px(12.0), px(12.0)));
        let plain = t.picture_of(corner);
        t.move_to(point(px(800.0), px(570.0)), None);
        assert!(difference(&t.picture_of(corner), &plain) > 60);
        t.move_to(point(px(850.0), px(535.0)), None);
        t.shot("corners");
        t.move_to(point(px(900.0), px(500.0)), None);
        t.press(MouseButton::Left, 1);
        t.move_to(point(px(1000.0), px(450.0)), Some(MouseButton::Left));
        t.release(MouseButton::Left, 1);
        assert!(!t.sees("viewer-note") && lines(t).len() == 1);
        assert_around(t, 0, [700.0, 450.0, 1000.0, 640.0]);
        // Right after it once more. It gets small, and doesn't turn over.
        t.drag(point(px(1000.0), px(450.0)), point(px(400.0), px(800.0)));
        assert_around(t, 0, [700.0, 624.0, 716.0, 640.0]);
        t.keys("cmd-z cmd-z");
        assert_around(t, 0, [700.0, 500.0, 900.0, 640.0]);

        // Without the pointer on the mark there is no corner, and one draws there.
        t.move_to(away, None);
        t.drag(point(px(700.0), px(640.0)), point(px(640.0), px(700.0)));
        assert!(t.sees("viewer-note") && lines(t).len() == 2);
        t.keys("cmd-z");
        assert_eq!(lines(t).len(), 1);

        // A straight line gets longer, and stays one.
        t.drag(point(px(200.0), px(300.0)), point(px(400.0), px(300.0)));
        t.keys("enter");
        t.move_to(point(px(300.0), px(300.0)), None);
        t.drag(point(px(400.0), px(300.0)), point(px(500.0), px(380.0)));
        assert_around(t, 1, [200.0, 300.0, 500.0, 300.0]);
    });
}

/// The words there are in the colour of what goes.
#[track_caller]
fn assert_red(t: &mut E2e, id: &str, is_red: bool) {
    let at = t.bounds(id);
    let danger = t.app(|app, _| app.theme.danger.to_rgb());
    let danger = [danger.r, danger.g, danger.b].map(|part| (part * 255.0).round() as u8);
    assert_eq!(marked(&t.picture_of(at), danger, 0).is_some(), is_red, "{id}");
}

#[test]
fn backspace_on_a_new_mark_asks_to_remove_what_is_there() {
    e2e(a_photo, |t| {
        open(t);
        t.click("viewer-notes");
        let (one, two, three) = (point(px(300.0), px(330.0)), point(px(700.0), px(330.0)), point(px(1000.0), px(330.0)));
        t.click_at(one);
        assert_red(t, "viewer-note", false);
        // Held for a while it says no more than that.
        t.keys("backspace backspace backspace");
        assert_eq!(kept(t), ["Remove this."]);
        assert_red(t, "viewer-note", true);
        t.shot("field");
        t.keys("enter");
        t.move_to(point(px(900.0), px(800.0)), None);
        assert_red(t, "viewer-words-0", true);
        t.shot("words");

        // What is typed takes its place, and it can be had again.
        t.click("viewer-words-0");
        assert_red(t, "viewer-note", true);
        t.keys("backspace");
        assert_eq!(kept(t), ["Remove this."]);
        t.type_text("Larger");
        assert_eq!(kept(t), ["Larger"]);
        assert_red(t, "viewer-note", false);
        t.keys("enter");
        t.keys("cmd-z");
        assert_eq!(kept(t), ["Remove this."]);
        // Undone, the mark is there without words, and then it isn't.
        t.keys("cmd-z");
        assert_eq!(kept(t), [""]);
        t.keys("shift-cmd-z");
        assert_eq!(kept(t), ["Remove this."]);

        // Where something was written, one press too many does nothing.
        t.click_at(two);
        t.type_text("ab");
        t.keys("backspace backspace backspace backspace");
        assert_eq!(kept(t), ["Remove this.", ""]);
        t.type_text("Darker");
        t.keys("enter");
        t.click("viewer-words-1");
        t.keys("cmd-a backspace backspace");
        assert_eq!(kept(t), ["Remove this.", ""]);
        t.keys("enter");
        // Without words it still can be asked for, in the language of the window.
        t.app(|app, _| app.lang = Lang::Zh);
        t.click("viewer-words-1");
        t.keys("backspace");
        assert_eq!(kept(t), ["Remove this.", "去掉这个。"]);
        t.keys("enter");
        // Enter alone leaves a mark without words, as it always did.
        t.click_at(three);
        t.keys("enter");
        assert_eq!(kept(t), ["Remove this.", "去掉这个。", ""]);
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
        let here = app.notes.here.iter().flat_map(|picture| &picture.marks);
        let marks = app.picture_marks.values().flatten().map(|mark| mark.note.clone());
        here.map(|mark| mark.text.clone()).chain(marks).collect()
    })
}

/// Has a picture in the side chat, and opens it for notes.
fn open_in_side(t: &mut E2e) {
    t.keys("cmd-alt-s");
    t.click("side-input");
    t.type_text("Show me");
    t.keys("enter");
    t.until("the side chat", |t| t.core.calls("terminal.run").len() == 1);
    t.core.reply("t2", "Look: ![photo](photo.png)");
    reopen_in_side(t);
}

fn reopen_in_side(t: &mut E2e) {
    // Measured anew each time: the side chat may still be sliding in, and its picture with it.
    let picture = |t: &E2e| {
        let side = t.find("side-input")?.left();
        let is_there = |id: &String| t.find(id).is_some_and(|at| at.left() > side - px(40.0));
        t.all("md-img-").into_iter().find(is_there)
    };
    t.until("its picture", |t| picture(t).is_some());
    t.run(300);
    let picture = picture(t).unwrap();
    t.click(&picture);
    t.run(500);
    t.click("viewer-notes");
}

fn text_of_side(t: &mut E2e) -> String {
    t.app(|app, cx| app.side_input.read(cx).text().to_string())
}

fn nothing_shown(core: &FakeCore) {
    a_photo(core);
    core.reply("t1", "No picture here.");
}

#[test]
fn no_note_is_lost_while_others_go_into_the_message() {
    e2e(nothing_shown, |t| {
        open_in_side(t);
        let at = point(px(500.0), px(330.0));
        t.click_at(at);
        note(t, "Larger");
        let put = t.bounds("viewer-put-notes").center();

        // Closed before they are in the message, they stay with the picture.
        click_while_it_draws(t, put);
        press_while_it_draws(t, "escape escape");
        t.until("the viewer to go", |t| !t.sees("viewer"));
        t.run(300);
        assert_eq!(text_of_side(t), "");
        assert_eq!(kept(t), ["Larger"]);

        reopen_in_side(t);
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
        assert!(text_of_side(t).is_empty(), "it was done before all that");

        t.until("the viewer to go", |t| !t.sees("viewer"));
        assert!(text_of_side(t).contains(":\n1. Larger\n"));
        assert!(kept(t).is_empty());
    });
}

#[test]
fn notes_from_the_side_chat_go_there_with_the_path() {
    e2e(nothing_shown, |t| {
        open_in_side(t);
        t.click_at(point(px(500.0), px(330.0)));
        note(t, "Larger");
        t.click("viewer-put-notes");
        t.until("the viewer to go", |t| !t.sees("viewer"));
        t.type_text("!");
        let text = text_of_side(t);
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

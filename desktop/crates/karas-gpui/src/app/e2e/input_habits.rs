//! What one is used to from other fields of macOS.

use gpui::EntityInputHandler;

use super::long_text::{MESSAGE, hold, press_at, selected, text, with_message};
use super::sessions::two_sessions;
use super::*;

/// The middle of the character at `offset` of the message, which has to be on screen.
fn place(t: &mut E2e, offset: usize) -> Point<Pixels> {
    let field = t.bounds("composer-input");
    let field = Bounds::from_corners(field.origin + point(px(14.0), px(0.0)), field.bottom_right());
    let before = text(t, MESSAGE)[..offset].encode_utf16().count();
    let at = t.window.update(&mut t.cx, |app, window, cx| {
        let input = app.composer_input.clone();
        input.update(cx, |input, cx| input.bounds_for_range(before..before + 1, field, window, cx))
    });
    at.unwrap().unwrap().center()
}

#[track_caller]
fn is_at(t: &mut E2e, offset: usize) {
    assert_eq!(selected(t, MESSAGE), offset..offset);
}

const ALL: [&str; 5] = ["a", "👨\u{200d}👩\u{200d}👧", "🇨🇳", "👍🏽", "❤\u{fe0f}"];

#[test]
fn an_emoji_of_several_parts_is_deleted_at_once() {
    e2e(two_sessions, |t| {
        with_message(t, &ALL.concat());
        for n in (0..ALL.len()).rev() {
            t.keys("backspace");
            assert_eq!(text(t, MESSAGE), ALL[..n].concat());
        }
    });
}

#[test]
fn the_caret_does_not_get_into_an_emoji_of_several_parts() {
    e2e(two_sessions, |t| {
        with_message(t, &ALL.concat());
        let ends: Vec<usize> = (0..=ALL.len()).map(|n| ALL[..n].concat().len()).collect();
        for end in ends.iter().rev() {
            is_at(t, *end);
            t.keys("left");
        }
        for end in &ends {
            is_at(t, *end);
            t.keys("right");
        }
        t.keys("cmd-up right shift-right");
        assert_eq!(selected(t, MESSAGE), ends[1]..ends[2]);
        t.keys("left delete");
        assert_eq!(text(t, MESSAGE), [&ALL[..1], &ALL[2..]].concat().concat());
    });
}

#[test]
fn up_and_down_keep_to_the_column_past_shorter_lines() {
    e2e(two_sessions, |t| {
        let lines = "bread and butter\n\nmilk\nbread and butter";
        with_message(t, lines);
        // Behind "bread and", in the first line and the last.
        let (first, last) = (9, lines.len() - 7);
        t.keys("cmd-up alt-right alt-right down down");
        is_at(t, 22);
        t.keys("down");
        is_at(t, last);
        t.keys("up up up");
        is_at(t, first);
        t.keys("shift-down shift-down shift-down");
        assert_eq!(selected(t, MESSAGE), first..last);
        t.keys("shift-up shift-up shift-up");
        is_at(t, first);

        // Until the caret goes elsewhere, or something is written.
        let is_near = |t: &mut E2e, start: usize| {
            let at = selected(t, MESSAGE).start;
            assert!((start + 1..start + 7).contains(&at), "{at}");
        };
        t.keys("down down left down");
        is_near(t, 23);
        t.keys("up");
        t.type_text("s");
        t.keys("backspace up up");
        is_near(t, 0);
    });
}

#[test]
fn a_drag_after_two_clicks_selects_words_and_after_three_lines() {
    e2e(two_sessions, |t| {
        let lines = "bread and butter\nmilk and honey\n\ntea";
        with_message(t, lines);
        let clicks = |t: &mut E2e, offset: usize, count: usize| {
            let at = place(t, offset);
            press_at(t, at);
            for n in 2..=count {
                t.release(MouseButton::Left, n - 1);
                t.press(MouseButton::Left, n);
            }
        };
        let over = |t: &mut E2e, offset: usize| {
            let at = place(t, offset);
            hold(t, at);
            selected(t, MESSAGE)
        };
        // Also on the right half of its last letter.
        let last = place(t, 8) + point(px(2.0), px(0.0));
        t.move_to(last, None);
        t.press(MouseButton::Left, 2);
        assert_eq!(selected(t, MESSAGE), 6..9);
        t.release(MouseButton::Left, 2);

        clicks(t, 7, 2);
        assert_eq!(selected(t, MESSAGE), 6..9);
        assert_eq!(over(t, 8), 6..9);
        assert_eq!(over(t, 12), 6..16);
        assert_eq!(over(t, 18), 6..21);
        // Back past where it began, which stays selected.
        assert_eq!(over(t, 2), 0..9);
        assert_eq!(over(t, 7), 6..9);
        t.release(MouseButton::Left, 2);
        t.keys("shift-right");
        assert_eq!(selected(t, MESSAGE), 6..10);

        clicks(t, 20, 3);
        assert_eq!(selected(t, MESSAGE), 17..32);
        assert_eq!(over(t, 2), 0..32);
        assert_eq!(over(t, 34), 17..36);
        assert_eq!(over(t, 25), 17..32);
        t.release(MouseButton::Left, 3);
        // A single click ends it.
        clicks(t, 2, 1);
        assert_eq!(over(t, 12), 2..12);
        t.release(MouseButton::Left, 1);
    });
}

#[test]
fn an_empty_line_shows_that_it_is_selected() {
    e2e(two_sessions, |t| {
        with_message(t, "one\n\nthree\n");
        let (empty, end) = (place(t, 4), place(t, 11));
        let strip = |at: Point<Pixels>| Bounds::new(at - point(px(1.0), px(6.0)), size(px(40.0), px(12.0)));
        let look = |t: &mut E2e, at| t.picture_of(strip(at));
        t.keys("cmd-up");
        let bare = look(t, empty);
        t.keys("cmd-a");
        let count = difference(&bare, &look(t, empty));
        let all = bare.pixels().count();
        assert!(count > all / 20 && count < all / 3, "{count} of {all}");
        // Nothing of the last line is selected, as there is nothing behind it.
        let selected = look(t, end);
        t.keys("cmd-up");
        assert_same(&selected, &look(t, end), "the last line");
        // Up to it isn't all of it.
        t.keys("shift-down");
        assert_same(&bare, &look(t, empty), "the line not reached");
    });
}

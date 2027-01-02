//! Long text in the fields one writes in: selecting what is out of sight, and deleting line by line.

use std::ops::Range;

use gpui::Entity;

use super::sessions::two_sessions;
use super::topics::{one_session, start_topic};
use super::*;
use crate::settings::settings_modal::SettingsPage;
use crate::ui::components::KarasTextInput;

pub(super) type Field = fn(&KarasApp) -> &Entity<KarasTextInput>;

pub(super) const MESSAGE: Field = |app| &app.composer_input;
const SEARCH: Field = |app| &app.search_input;
const CONFIG: Field = |app| &app.jsonc_input;

fn lines(count: usize) -> String {
    (1..=count).map(|n| format!("// line {n:04}")).collect::<Vec<_>>().join("\n")
}

fn write(t: &mut E2e, field: Field, text: &str) {
    t.app(|app, cx| field(app).clone().update(cx, |input, cx| input.set_text(text, cx)));
    t.run(60);
}

pub(super) fn text(t: &mut E2e, field: Field) -> String {
    t.app(|app, cx| field(app).read(cx).text().to_string())
}

pub(super) fn selected(t: &mut E2e, field: Field) -> Range<usize> {
    t.app(|app, cx| field(app).read(cx).selection())
}

pub(super) fn hold(t: &mut E2e, at: Point<Pixels>) {
    t.move_to(at, Some(MouseButton::Left));
}

pub(super) fn press_at(t: &mut E2e, at: Point<Pixels>) {
    t.move_to(at, None);
    t.press(MouseButton::Left, 1);
}

/// Whether anything goes on being drawn.
fn is_busy(t: &mut E2e) -> bool {
    t.run(300);
    t.window(|window, cx| window.simulate_next_frame(cx)) > 0
}

/// Opens a session, with this in its message.
pub(super) fn with_message(t: &mut E2e, text: &str) -> Bounds<Pixels> {
    t.open_session("t1");
    t.click("composer-input");
    write(t, MESSAGE, text);
    t.run(300);
    t.bounds("composer-input")
}

/// Selects all of `field`, whose end shows, by dragging up from there and then down.
#[track_caller]
fn selects_all_by_dragging(t: &mut E2e, field: Field, id: &str) {
    write(t, field, &lines(120));
    t.run(300);
    let (shown, len) = (t.bounds(id), text(t, field).len());
    t.keys("cmd-down");
    press_at(t, shown.bottom_right() - point(px(20.0), px(24.0)));
    let from = selected(t, field).start;
    assert!(from > len - 60, "{id}: {from} of {len}");
    hold(t, shown.origin + point(px(1.0), px(-60.0)));
    t.until(id, |t| selected(t, field) == (0..from));
    t.release(MouseButton::Left, 1);
    assert!(!is_busy(t), "{id}");

    t.keys("cmd-up");
    press_at(t, shown.origin + point(px(15.0), px(14.0)));
    let from = selected(t, field).start;
    assert!(from < 15, "{id}: {from}");
    hold(t, shown.bottom_right() + point(px(-15.0), px(60.0)));
    t.until(id, |t| selected(t, field) == (from..len));
    t.release(MouseButton::Left, 1);
    assert!(!is_busy(t), "{id}");
}

/// Reported: dragging past the edge of a long message selects nothing that doesn't show.
#[test]
fn a_drag_past_the_edge_of_a_message_goes_on_while_the_mouse_rests() {
    e2e(two_sessions, |t| {
        let input = with_message(t, &lines(2000));
        assert!(!is_busy(t));
        press_at(t, input.center());
        let pressed = selected(t, MESSAGE).start;
        let grown = |t: &mut E2e, ms| {
            let before = selected(t, MESSAGE);
            t.run(ms);
            let after = selected(t, MESSAGE);
            assert_eq!(after.end, pressed);
            before.start - after.start
        };
        let above = |by: f32| point(input.center().x, input.top() - px(by));
        hold(t, above(8.0));
        let near = grown(t, 600);
        hold(t, above(80.0));
        let far = grown(t, 600);
        assert!(near > 0 && far > near * 3, "{near} near the edge, {far} far from it");
        t.shot("past-the-edge");

        hold(t, input.center());
        t.run(60);
        assert_eq!(grown(t, 400), 0, "it goes on with the mouse inside");
        assert!(!is_busy(t));
        hold(t, above(80.0));
        assert!(grown(t, 300) > 0, "it doesn't begin again");
        t.release(MouseButton::Left, 1);
        t.run(60);
        assert_eq!(grown(t, 400), 0, "it goes on without the button");
        assert!(!is_busy(t));
    });
}

#[test]
fn a_drag_ends_with_the_button_the_focus_or_the_window() {
    e2e(two_sessions, |t| {
        let input = with_message(t, &lines(4000));
        let ends = |t: &mut E2e, what: &str, end: &mut dyn FnMut(&mut E2e)| {
            t.click("composer-input");
            t.keys("cmd-down");
            press_at(t, input.center());
            let above = point(input.center().x, input.top() - px(60.0));
            hold(t, above);
            let begun = selected(t, MESSAGE);
            t.run(200);
            assert!(selected(t, MESSAGE).start < begun.start, "{what}: it doesn't scroll");
            end(t);
            t.run(60);
            let at_end = selected(t, MESSAGE);
            t.run(300);
            assert_eq!(selected(t, MESSAGE), at_end, "{what}: it goes on");
            assert!(!is_busy(t), "{what}: it goes on being drawn");
            // Nor does the mouse select any more.
            t.move_to(input.center(), None);
            assert_eq!(selected(t, MESSAGE), at_end, "{what}");
        };
        // Let go where the window doesn't hear of it.
        ends(t, "button", &mut |t| {
            let at = t.mouse + point(px(1.0), px(0.0));
            t.move_to(at, None);
        });
        ends(t, "focus", &mut |t| t.keys("cmd-k"));
        ends(t, "another text", &mut |t| {
            let text = lines(3000);
            t.app(|app, cx| app.composer_input.update(cx, |input, cx| input.set_text(text, cx)));
        });
        ends(t, "window", &mut |t| {
            let size = size(px(200.0), px(200.0));
            let other = t.cx.open_window(size, |_, cx| cx.new(|_| gpui::Empty)).unwrap();
            t.cx.update_window(other.into(), |_, window, _| window.activate_window()).unwrap();
            t.cx.run_until_parked();
        });
    });
}

#[test]
fn the_wheel_selects_on_during_a_drag() {
    e2e(two_sessions, |t| {
        let input = with_message(t, &lines(300));
        press_at(t, input.center());
        hold(t, input.center() - point(px(0.0), px(30.0)));
        let before = selected(t, MESSAGE);
        t.wheel(400.0);
        let after = selected(t, MESSAGE);
        assert_eq!(after.end, before.end);
        assert!(before.start - after.start > 150, "{before:?}, then {after:?}");
        // With the mouse over the conversation it is still the message that scrolls.
        hold(t, input.origin + point(px(200.0), px(-4.0)));
        let before = selected(t, MESSAGE);
        t.wheel(400.0);
        assert!(before.start - selected(t, MESSAGE).start > 150);
        t.release(MouseButton::Left, 1);
    });
}

#[test]
fn a_drag_past_the_side_of_a_field_of_one_line_scrolls_it() {
    e2e(two_sessions, |t| {
        t.click("sb-search-btn");
        let field = t.bounds("sb-search-bar");
        let words = "bread and butter ".repeat(20);
        write(t, SEARCH, &words);
        let (left, right) = (field.left() - px(6.0), field.right() + px(60.0));
        let y = field.center().y;
        press_at(t, point(field.right() - px(40.0), y));
        let from = selected(t, SEARCH).start;
        assert!(from > words.len() / 2);
        hold(t, point(left, y));
        t.until("the start", |t| selected(t, SEARCH) == (0..from));
        t.release(MouseButton::Left, 1);
        assert!(!is_busy(t));

        press_at(t, point(field.left() + px(60.0), y));
        let from = selected(t, SEARCH).start;
        assert!(from < words.len() / 2);
        hold(t, point(right, y));
        t.until("the end", |t| selected(t, SEARCH) == (from..words.len()));
        t.release(MouseButton::Left, 1);
        assert!(!is_busy(t));
    });
}

#[test]
fn a_drag_selects_all_of_each_field_of_several_lines() {
    e2e(one_session, |t| {
        t.open_session("t1");
        t.click("composer-input");
        selects_all_by_dragging(t, MESSAGE, "composer-input");
        write(t, MESSAGE, "");

        start_topic(t, "Release plan", &[]);
        t.click("topic-input");
        selects_all_by_dragging(t, |app| &app.topics.input, "topic-input");

        t.app(|app, cx| app.open_settings(SettingsPage::Config, cx));
        t.run(600);
        t.click("set-jsonc-scroll");
        selects_all_by_dragging(t, CONFIG, "set-jsonc-scroll");
    });
}

#[test]
fn a_drag_to_the_end_of_a_row_takes_all_of_it_though_it_wraps() {
    e2e(two_sessions, |t| {
        let input = with_message(t, &"bread and butter ".repeat(20));
        let start = input.origin + point(px(15.0), px(8.0));
        let second_row = start + point(px(0.0), px(20.0));
        t.drag(start, point(input.right() - px(2.0), start.y));
        let row = selected(t, MESSAGE);
        t.click_at(second_row);
        assert_eq!(row, 0..selected(t, MESSAGE).start);
        assert!(row.end > 20);
    });
}

/// The file of the settings is read from its top.
#[test]
fn the_settings_file_opens_at_its_top() {
    let settings = |t: &mut E2e| {
        t.app(|app, cx| app.open_settings(SettingsPage::Config, cx));
        t.run(600);
        let at = t.bounds("set-jsonc-scroll");
        (at, t.picture_of(at))
    };
    e2e(two_sessions, |t| {
        let file = format!("{}\n{{}}\n", lines(200));
        std::fs::write(t.home.join("config/settings.jsonc"), &file).unwrap();
        t.until("the settings", |t| t.app(|app, _| app.cfg_raw == file));
        let (at, top) = settings(t);
        t.click_at(at.origin + point(px(40.0), px(18.0)));
        assert!(selected(t, CONFIG).start < 15, "{:?}", selected(t, CONFIG));
        // Further than it shows, the caret is followed.
        t.keys("cmd-down");
        let end = t.picture_of(at);
        assert!(difference(&top, &end) > 500);
    });
}

/// Reported: ⌘⌫ does nothing more once a line is empty.
#[test]
fn deleting_to_the_start_of_the_line_goes_on_with_the_line_above() {
    e2e(two_sessions, |t| {
        with_message(t, "one\n\n\r\ntwo\r\n三 words");
        for left in ["one\n\n\r\ntwo\r\n", "one\n\n\r\ntwo", "one\n\n\r\n", "one\n\n", "one\n", "one", "", ""] {
            t.keys("cmd-backspace");
            assert_eq!(text(t, MESSAGE), left);
        }
        for left in ["one", "one\n", "one\n\n", "one\n\n\r\n"] {
            t.keys("cmd-z");
            assert_eq!(text(t, MESSAGE), left);
        }

        // What is before the caret goes, not what is after it.
        write(t, MESSAGE, "above\nbelow");
        t.keys("cmd-left left right cmd-backspace");
        assert_eq!((text(t, MESSAGE).as_str(), selected(t, MESSAGE)), ("abovebelow", 5..5));

        // ⌃K takes as much forwards.
        write(t, MESSAGE, "one\r\n\r\n\ntwo");
        t.keys("cmd-up");
        for left in ["\r\n\r\n\ntwo", "\r\n\ntwo", "\ntwo", "two", "", ""] {
            t.keys("ctrl-k");
            assert_eq!(text(t, MESSAGE), left);
        }

        // No other key gets stuck between the two characters of a line break.
        write(t, MESSAGE, "a\r\nb");
        t.keys("left left");
        assert_eq!(selected(t, MESSAGE), 1..1);
        t.keys("delete");
        assert_eq!(text(t, MESSAGE), "ab");
        write(t, MESSAGE, "a\r\n");
        t.keys("backspace");
        assert_eq!(text(t, MESSAGE), "a");
    });
}

#[test]
fn shift_selects_by_rows_and_the_keys_to_the_ends_show_them() {
    e2e(two_sessions, |t| {
        let input = with_message(t, "one\ntwo\nthree");
        t.keys("left shift-up");
        assert_eq!(selected(t, MESSAGE), 7..12);
        t.keys("shift-up shift-up");
        assert_eq!(selected(t, MESSAGE), 0..12);
        t.keys("shift-down shift-down shift-down shift-down");
        assert_eq!(selected(t, MESSAGE), 12..13);
        t.keys("shift-cmd-up");
        assert_eq!(selected(t, MESSAGE), 0..12);
        t.keys("up cmd-up shift-cmd-down");
        assert_eq!(selected(t, MESSAGE), 0..13);

        // A selection longer than what shows is followed.
        write(t, MESSAGE, &lines(300));
        t.run(300);
        let input = Bounds::new(t.bounds("composer-input").origin, input.size);
        let end = t.picture_of(input);
        t.move_to(input.center(), None);
        // Away from the caret, which stays where it is.
        t.wheel(3000.0);
        assert!(difference(&end, &t.picture_of(input)) > 200);
        t.keys("cmd-down");
        assert_same(&end, &t.picture_of(input), "the end after cmd-down");
    });
}

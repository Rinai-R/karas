//! What is selected in the terminal goes to the composer or a side chat.
use serde_json::json;

use super::selection::{answered, select};
use super::terminal::{cell, print, show_terminal, with_screen};
use super::*;
use crate::content::chat_selection::selected_text;

const QUOTE: &str = "term-sel-quote";
const SIDE_CHAT: &str = "term-sel-side-chat";

fn composer(t: &mut E2e) -> String {
    t.app(|app, cx| app.composer_input.read(cx).text().to_string())
}

fn screen(t: &mut E2e) -> Vec<String> {
    t.app(|app, cx| app.terminal_view.read(cx).screen())
}

fn selected(t: &mut E2e) -> Option<String> {
    t.app(|app, cx| app.terminal_view.read(cx).selected_text())
}

/// Drags from the start of one cell to the end of another, perhaps with shift held.
fn drag_cells(t: &mut E2e, from: (usize, usize), to: (usize, usize), shift: bool) {
    let modifiers = if shift { Modifiers::shift() } else { Modifiers::default() };
    let back = from.1 > to.1 || from.1 == to.1 && from.0 > to.0;
    let inset = point(px(if back { -3.0 } else { 3.0 }), px(0.0));
    let (from, to) = (cell(t, from.0, from.1) - inset, cell(t, to.0, to.1) + inset);
    let (button, click_count) = (MouseButton::Left, 1);
    t.move_to(from, None);
    t.input(PlatformInput::MouseDown(MouseDownEvent {
        button,
        position: from,
        modifiers,
        click_count,
        first_mouse: false,
    }));
    for step in 1..=8 {
        let position = from + (to - from) * (step as f32 / 8.0);
        t.input(PlatformInput::MouseMove(MouseMoveEvent { position, pressed_button: Some(button), modifiers }));
    }
    t.mouse = to;
    t.input(PlatformInput::MouseUp(MouseUpEvent { button, position: to, modifiers, click_count }));
    t.run(300);
}

fn right_click(t: &mut E2e, col: usize, row: usize) {
    let at = cell(t, col, row);
    t.move_to(at, None);
    t.press(MouseButton::Right, 1);
    t.release(MouseButton::Right, 1);
    t.run(300);
}

#[test]
fn what_is_selected_in_the_terminal_is_quoted_and_not_sent() {
    e2e(with_screen, |t| {
        show_terminal(t);
        let cols = t.core.screen_size("t1").0 as usize;
        let long = format!("error: {}end", "p".repeat(cols));
        print(t, &format!("one\r\n\x1b[1;31m{long}\x1b[0m\r\n  \x1b[42mtwo\x1b[0m     \r\n\r\n中文 three\r\nfour"));
        drag_cells(t, (0, 1), (9, 5), false);
        t.bounds("selection-bar");
        t.shot("bar");
        t.click(QUOTE);
        // The composer opens beside what it is about, and has the keyboard.
        t.bounds("composer-input");
        t.bounds("ghostty-terminal-root");
        t.type_text("why?");
        let title = t.app(|app, _| app.active_pane().unwrap().conversation_title());
        let quoted = format!(
            "> From the terminal “{title}” (t1):\n> ```\n> {long}\n>   two\n>\n> 中文 three\n> ```\n\nwhy?"
        );
        assert_eq!(composer(t), quoted);
        assert_eq!((t.core.typed("t1").as_str(), selected(t)), ("", None));
        assert!(t.core.calls("terminal.send").is_empty());
        t.run(600);
        assert!(!t.sees("selection-bar"));
        t.shot("quoted");

        t.keys("enter");
        t.until("the message", |t| t.core.calls("terminal.send").len() == 1);
        assert_eq!(t.core.calls("terminal.send")[0]["text"], json!(quoted));

        // In the split view it goes below what is written there already.
        t.type_text("Look:");
        print(t, "first\r\nsecond");
        drag_cells(t, (0, 1), (5, 1), false);
        t.click(QUOTE);
        assert!(composer(t).starts_with("Look:\n\n> From the terminal"), "{}", composer(t));
        assert!(composer(t).ends_with("> second\n> ```\n\n"));
    });
}

#[test]
fn a_long_selection_is_quoted_from_its_end() {
    e2e(with_screen, |t| {
        show_terminal(t);
        let lines: String = (1..=500).map(|n| format!("line {n}\r\n")).collect();
        print(t, &lines);
        // Also with the keyboard alone.
        t.keys("cmd-a cmd-'");
        t.bounds("composer-input");
        let text = composer(t);
        let header = text.lines().next().unwrap();
        assert!(header.contains(" lines before this left out:"), "{header}");
        assert_eq!(text.lines().nth(2), Some("> line 301"));
        assert!(text.ends_with("> line 500\n> ```\n\n"));
        t.run(400);
        t.shot("long");
    });
}

#[test]
fn shift_selects_in_a_program_that_takes_the_mouse() {
    let program = "\x1b[?1049h\x1b[?1003h\x1b[?1006h";
    e2e(with_screen, |t| {
        show_terminal(t);
        t.core.print("t1", program);
        print(t, "a\r\nb\r\nc\r\nfailed to connect\r\nd");
        let before = t.core.typed("t1");
        drag_cells(t, (0, 3), (16, 3), true);
        assert_eq!(selected(t).as_deref(), Some("failed to connect"));
        // It draws itself anew before the button is pressed, and has moved on.
        print(t, "a\r\nb\r\nfailed to connect\r\nd\r\ne");
        assert_eq!(selected(t).as_deref(), Some("failed to connect"));
        let told = t.core.typed("t1").len();
        let bar = t.bounds("selection-bar");
        // Letting go of shift, and the mouse on the bar, are nothing to the program.
        t.move_to(bar.center(), None);
        t.click(QUOTE);
        assert_eq!(t.core.typed("t1").len(), told);
        assert!(!t.core.typed("t1")[before.len()..].contains("\x1b[<0;"), "it was clicked");
        assert!(composer(t).ends_with("> failed to connect\n> ```\n\n"), "{}", composer(t));
    });
}

#[test]
fn the_bar_in_the_terminal_covers_nothing_that_is_selected() {
    e2e(with_screen, |t| {
        show_terminal(t);
        let rows = t.core.screen_size("t1").1 as usize;
        let lines: Vec<String> = (1..=rows).map(|n| format!("line {n} of the build")).collect();
        print(t, &lines.join("\r\n"));
        let view = t.bounds("ghostty-terminal-root");
        let row_h = cell(t, 0, 1).y - cell(t, 0, 0).y;
        for (what, from, to) in [
            ("down", (2, 8), (9, 12)),
            ("up", (9, 12), (2, 8)),
            ("one_row", (2, 8), (9, 8)),
            ("top", (9, 1), (2, 0)),
            ("bottom", (2, rows - 4), (9, rows - 1)),
            ("all", (0, 0), (9, rows - 1)),
            ("all_up", (9, rows - 1), (0, 0)),
        ] {
            drag_cells(t, from, to, false);
            let bar = t.bounds("selection-bar");
            t.shot(what);
            assert!(view.contains(&bar.origin) && view.contains(&bar.bottom_right()), "{what}: {bar:?}");
            let (first, last) = (from.1.min(to.1), from.1.max(to.1));
            let top = cell(t, 0, first).y - row_h / 2.0;
            let bottom = cell(t, 0, last).y + row_h / 2.0;
            // Where no letters are it covers none.
            let beside = bar.left() > cell(t, 20, 0).x;
            assert!(bar.top() >= bottom || bar.bottom() <= top || beside, "{what}: {bar:?} is on it");
            let at = cell(t, to.0, to.1);
            let near = (bar.center().y - at.y).abs() < px(60.0) || what == "bottom";
            assert!(near, "{what}: {bar:?} is far from {at:?}");
        }
        // Escape puts it away, and doesn't stop the program.
        t.keys("escape");
        t.until("the bar to go", |t| !t.sees("selection-bar"));
        assert_eq!((t.core.typed("t1").as_str(), selected(t)), ("", None));
        t.keys("escape");
        t.until("the key", |t| t.core.typed("t1") == "\x1b");
    });
}

#[test]
fn the_bar_goes_with_its_rows_while_the_program_prints() {
    e2e(with_screen, |t| {
        show_terminal(t);
        let lines: String = (1..=80).map(|n| format!("line {n}\r\n")).collect();
        print(t, &lines);
        let wanted = screen(t)[20].clone();
        drag_cells(t, (0, 20), (6, 20), false);
        let (bar, row_h) = (t.bounds("selection-bar"), cell(t, 0, 1).y - cell(t, 0, 0).y);
        t.core.print("t1", "more\r\nmore\r\nmore\r\n");
        t.until("it to move", |t| {
            let now = t.bounds("selection-bar");
            (now.top() - (bar.top() - row_h * 3.0)).abs() < px(1.0) && now.left() == bar.left()
        });
        // Out of sight it is gone, and what was selected can still be quoted.
        let more = "more\r\n".repeat(40);
        t.core.print("t1", &more);
        t.until("it to go", |t| !t.sees("selection-bar"));
        t.run(300);
        assert_eq!(selected(t).as_deref(), Some(wanted.as_str()));
        // It comes back with its row, also when the wheel turns on top of it.
        let center = t.bounds("ghostty-terminal-root").center();
        t.move_to(center, None);
        t.wheel(f32::from(row_h) * 30.0);
        let back = t.bounds("selection-bar");
        t.move_to(back.center(), None);
        t.wheel(f32::from(row_h) * 2.0);
        assert!(t.bounds("selection-bar").top() > back.top());
        t.shot("back");
        t.click(QUOTE);
        assert!(composer(t).ends_with(&format!("> {wanted}\n> ```\n\n")), "{}", composer(t));
    });
}

#[test]
fn a_quote_is_no_answer_to_what_the_session_asks() {
    const QUESTION: &str = "Do you want to proceed?\n❯ 1. Yes\n  2. No\n\nEsc to cancel";
    e2e(with_screen, |t| {
        show_terminal(t);
        t.core.set("t1", "screen", json!(QUESTION));
        t.core.set("t1", "status", json!({ "state": "blocked", "kind": "question" }));
        print(t, "1. Yes\r\n2. No");
        t.run(1200);
        drag_cells(t, (0, 0), (5, 0), false);
        t.click(QUOTE);
        t.type_text("1");
        t.keys("enter");
        t.until("it to wait", |t| t.all("queued-prompt-").len() == 1);
        t.run(600);
        for call in ["terminal.send", "terminal.keys", "terminal.interrupt"] {
            assert!(t.core.calls(call).is_empty(), "{call}");
        }
        assert_eq!(t.core.typed("t1"), "");
        t.shot("waits");
    });
}

#[test]
fn a_side_chat_is_asked_about_the_terminal() {
    e2e(with_screen, |t| {
        show_terminal(t);
        print(t, "failed to connect");
        drag_cells(t, (0, 0), (16, 0), false);
        t.click(SIDE_CHAT);
        t.bounds("side-quote-rm-0");
        t.click("side-input");
        t.type_text("why?");
        t.run(400);
        t.shot("side");
        t.keys("enter");
        t.until("the side chat", |t| t.core.calls("terminal.run").len() == 1);
        let run = t.core.calls("terminal.run").remove(0);
        let asked = run["argv"].as_array().unwrap().last().unwrap().as_str().unwrap().to_string();
        assert!(asked.contains("(t1):\n> ```\n> failed to connect\n> ```\n\nwhy?"), "{asked}");
        assert_eq!((composer(t).as_str(), t.core.typed("t1").as_str()), ("", ""));
        // The keyboard takes what is selected there as well.
        drag_cells(t, (0, 0), (5, 0), false);
        t.keys("cmd-alt-s");
        t.bounds("side-quote-rm-0");
        assert!(t.sees("side-input"));
    });
}

#[test]
fn a_shell_on_another_machine_has_side_chats_only() {
    let far = |core: &FakeCore| {
        let address = core.add_far_session("zsh", "work");
        core.set(&address, "agent", json!(""));
        core.print(&address, "\x1b[2J\x1b[Hmake: no rule");
    };
    e2e(far, |t| {
        t.open_session("box/t1");
        t.until("its screen", |t| screen(t).first().is_some_and(|row| row.starts_with("make")));
        drag_cells(t, (0, 0), (12, 0), false);
        t.bounds(SIDE_CHAT);
        assert!(!t.sees(QUOTE));
        right_click(t, 3, 0);
        assert!(!t.sees("text-menu-quote"));
        t.click("text-menu-side-chat");
        t.bounds("side-quote-rm-0");
        t.click("side-input");
        t.type_text("why?");
        t.keys("enter");
        t.until("the side chat", |t| t.core.calls("terminal.run").len() == 1);
        let run = t.core.calls("terminal.run").remove(0);
        let asked = run["argv"].as_array().unwrap().last().unwrap().as_str().unwrap().to_string();
        assert!(asked.contains("(box/t1):\n> ```\n> make: no rule\n> ```"), "{asked}");
        assert_eq!(run["on"], "box");
    });
}

#[test]
fn the_menu_of_the_terminal_quotes_and_without_a_selection_all_of_the_screen() {
    e2e(with_screen, |t| {
        show_terminal(t);
        print(t, "first\r\n中文 second");
        drag_cells(t, (0, 0), (4, 0), false);
        right_click(t, 2, 0);
        assert!(!t.sees("selection-bar"), "both are there");
        t.shot("menu");
        t.click("text-menu-quote");
        assert!(composer(t).ends_with("```\n> first\n> ```\n\n"), "{}", composer(t));

        t.app(|app, cx| app.composer_input.update(cx, |input, cx| input.clear(cx)));
        let long = "w".repeat(t.core.screen_size("t1").0 as usize + 9);
        print(t, &format!("first\r\n{long}\r\n中文 second"));
        right_click(t, 2, 0);
        t.shot("menu_screen");
        t.click("text-menu-quote");
        let quoted = format!("```\n> first\n> {long}\n> 中文 second\n> ```\n\n");
        assert!(composer(t).ends_with(&quoted), "{}", composer(t));
        // A blank screen has nothing to quote, and that is said.
        t.app(|app, cx| app.composer_input.update(cx, |input, cx| input.clear(cx)));
        print(t, "");
        t.keys("cmd-'");
        assert_eq!(t.app(|app, _| app.said()).as_deref(), Some("Nothing is selected to quote"));
        assert_eq!(composer(t), "");
    });
}

#[test]
fn beside_the_conversation_one_of_both_has_a_selection() {
    let both = |core: &FakeCore| {
        answered(core);
        core.print("t1", "\x1b[2J\x1b[Hfailed to connect");
    };
    e2e(both, |t| {
        t.open_session("t1");
        t.until_text("The end of it.");
        t.click("hdr-mode-split");
        t.until("the screen", |t| screen(t).first().is_some_and(|row| row.starts_with("failed")));
        t.run(600);
        let feed = t.app(|app, _| app.chat_scroll_handle.bounds());
        t.move_to(feed.center(), None);
        t.wheel(5000.0);
        t.run(300);
        select(t, "The first short", "The first short");
        assert!(t.sees("sel-quote"));
        drag_cells(t, (0, 0), (5, 0), false);
        assert_eq!(selected_text(), None);
        assert!(t.sees(QUOTE) && !t.sees("sel-quote"));
        t.shot("split");
        // The newer one is quoted.
        select(t, "The first short", "The first short");
        t.keys("cmd-'");
        assert_eq!(composer(t), "> The first short line.\n\n");
        t.keys("cmd-'");
        assert!(composer(t).contains("> failed\n> ```"), "{}", composer(t));
    });
}

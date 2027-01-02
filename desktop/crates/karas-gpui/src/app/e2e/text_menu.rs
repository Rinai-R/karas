//! The menu a right click opens on text.

use super::diff::{a_change, code, comment, open_panel, submit, turn};
use super::selection::{answered, select};
use super::telling::notices;
use super::terminal::{cell, print, show_terminal, with_screen};
use super::topics::{member_says, one_session, start_topic};
use super::*;
use crate::content::chat_selection::selected_text;
use crate::platform::macos_chrome::{COPY_SIGNS, CopySigns, RELEASED};
use crate::ui::components::{InputCopy, KarasTextInput};
use crate::ui::copy_button::IS_STUCK;

const MENU: &str = "text-menu";
const COPY: &str = "text-menu-copy";
/// Where a note can be on what is selected.
const IN_REPLY: [&str; 2] = [COPY, "text-menu-note"];
const FIELD: [&str; 4] =
    ["text-menu-copy", "text-menu-cut", "text-menu-paste", "text-menu-select-all"];
/// Those of the terminal with a selection, and without one, where `rows` puts what is dimmed first.
const SELECTED: [&str; 4] = [COPY, "text-menu-paste", "text-menu-quote", "text-menu-side-chat"];
const UNSELECTED: [&str; 4] = [COPY, "text-menu-side-chat", "text-menu-paste", "text-menu-quote"];

/// Everything a selection toolbar does: no key of a keyboard, and no menu in the menu bar.
const TOOL: CopySigns = CopySigns { key_is_posted: None, menu_in_use: false };

pub(super) fn right_click(t: &mut E2e, at: Point<Pixels>) {
    t.move_to(at, None);
    t.press(MouseButton::Right, 1);
    t.release(MouseButton::Right, 1);
    t.run(300);
}

fn set_clipboard(t: &mut E2e, text: &str) {
    let item = gpui::ClipboardItem::new_string(text.into());
    t.window(|_, cx| cx.write_to_clipboard(item));
}

fn said(t: &mut E2e) -> Option<String> {
    t.app(|app, _| app.said())
}

/// The rows of the menu, which has to be whole in the window.
#[track_caller]
fn rows(t: &mut E2e) -> Vec<String> {
    let menu = t.bounds(MENU);
    let whole = menu.left() >= px(0.0) && menu.top() >= px(0.0);
    assert!(whole && menu.right() <= px(1440.0) && menu.bottom() <= px(900.0), "{menu:?}");
    let mut rows = t.all("text-menu-");
    rows.sort_by_key(|id| t.find(id).map(|at| f32::from(at.top()) as i32));
    rows
}

#[track_caller]
fn no_menu(t: &mut E2e) {
    t.run(300);
    assert!(t.all(MENU).is_empty(), "there is a menu");
}

/// Chooses Copy as the user does, a moment after selecting, and tells what that copied.
#[track_caller]
fn copies(t: &mut E2e) -> String {
    set_clipboard(t, "before");
    COPY_SIGNS.set(Some(TOOL));
    RELEASED.set(Some(Instant::now()));
    t.click(COPY);
    // That of a tool right after it is still dropped.
    let copied = t.clipboard();
    set_clipboard(t, "chosen");
    RELEASED.set(Some(Instant::now()));
    t.window(|window, cx| window.dispatch_action(Box::new(InputCopy), cx));
    COPY_SIGNS.set(None);
    t.run(60);
    assert_eq!(t.clipboard(), "chosen", "a tool copied");
    assert_eq!(said(t).as_deref(), Some("Copied"));
    no_menu(t);
    copied
}

/// Right-clicks at `at`, on what is selected in a conversation or beside it, and copies that.
#[track_caller]
fn assert_copies_selection(t: &mut E2e, at: Point<Pixels>, what: &str) {
    let selected = selected_text().expect("something selected");
    // What ⌘C gives.
    set_clipboard(t, "before");
    t.keys("cmd-c");
    assert_eq!(t.clipboard(), selected, "{what}");
    set_clipboard(t, "before");
    right_click(t, at);
    let in_reply = ["code", "text", "end"].contains(&what);
    assert_eq!(rows(t), if in_reply { &IN_REPLY[..] } else { &[COPY] }, "{what}");
    t.shot(what);
    assert!(t.all("selection-bar").is_empty(), "{what}: the bar is still there");
    assert_eq!(selected_text().as_deref(), Some(selected.as_str()), "{what}");
    assert_eq!((t.clipboard().as_str(), said(t)), ("before", None), "{what}: nothing was chosen yet");
    assert_eq!(copies(t), selected, "{what}");
    assert_eq!(selected_text().as_deref(), Some(selected.as_str()), "{what}");
    t.run(1800);
    assert_eq!(said(t), None, "{what}");
}

#[test]
fn a_right_click_on_selected_text_copies_it_as_the_keys_do() {
    let mixed = |core: &FakeCore| {
        let address = core.add_session("omp", "alpha");
        core.reply(&address, "Before it.\n\n$$E = mc^2$$\n\n```sh\ncargo test\n```\n\nAfter it.");
    };
    e2e(mixed, |t| {
        t.open_session("t1");
        t.run(900);
        set_clipboard(t, "before");
        let (from, to) = select(t, "Before it", "After it");
        assert_eq!(t.clipboard(), "before", "selecting alone copied");
        let text = selected_text().unwrap();
        assert!(text.contains("E = mc^2") && text.contains("cargo test"), "{text}");
        assert!(t.sees("selection-bar"));
        let code = t.text_bounds("cargo test").center();
        for (what, at) in [("code", code), ("text", from.center()), ("end", to.center())] {
            assert_copies_selection(t, at, what);
        }
        assert!(t.sees("selection-bar"), "it comes back");
    });
}

#[test]
fn without_a_selection_or_far_from_it_there_is_no_menu() {
    e2e(answered, |t| {
        t.open_session("t1");
        t.until_text("The end of it.");
        let view = t.app(|app, _| app.chat_scroll_handle.bounds());
        t.move_to(view.center(), None);
        t.wheel(5000.0);
        t.run(300);
        let text = t.text_bounds("The first short").center();
        right_click(t, text);
        no_menu(t);
        select(t, "The first short", "The first short");
        let selected = selected_text();
        assert!(selected.is_some());
        right_click(t, point(text.x, view.bottom() - px(60.0)));
        no_menu(t);
        assert_eq!(selected_text(), selected);
        // Beside it is near enough.
        right_click(t, text + point(px(0.0), px(20.0)));
        assert_eq!(rows(t), IN_REPLY);
    });
}

#[test]
fn a_right_click_copies_in_the_side_chat_the_changes_and_a_review() {
    e2e(|core| a_change(core, "omp"), |t| {
        t.until_text("排好了");
        select(t, "排好了", "排好了");
        t.click("sel-side-chat");
        t.click("side-input");
        t.type_text("Why?");
        t.keys("enter");
        t.until("the side chat", |t| t.core.calls("terminal.run").len() == 1);
        t.core.reply("t2", "Because the earliest stop has to come first.");
        t.until_text("the earliest stop");
        t.run(600);
        let (text, _) = select(t, "the earliest stop", "the earliest stop");
        assert_copies_selection(t, text.center(), "side");
        t.click("side-close");
        t.run(600);

        open_panel(t);
        turn(t, "trip.ts");
        let from = code(t, "trip.ts", "const found", 2.0);
        t.drag(from, from + point(px(120.0), px(38.0)));
        t.run(400);
        assert_copies_selection(t, from + point(px(40.0), px(18.0)), "changes");
        // The whole file is one text, and this is far from what is selected of it.
        let far = code(t, "trip.ts", "export type Stop", 4.0);
        right_click(t, far);
        no_menu(t);
        t.keys("escape");

        comment(t, "trip.ts", "分钟", "分钟", "Sent.");
        submit(t);
        t.bounds("review-history");
        t.until("the review", |t| t.app(|app, _| !app.reviews.history.is_empty()));
        t.run(900);
        t.click("review-history");
        let entry = t.all("review-entry-").remove(0);
        t.click(&entry);
        t.bounds("review-page-title");
        t.run(600);
        let panel = t.app(|app, _| app.reviews.scroll.bounds());
        let runs = crate::content::chat_selection::painted();
        let inside = |at: &Bounds<Pixels>| at.left() >= panel.left() && at.top() >= panel.top();
        let (_, at) = runs
            .into_iter()
            .find(|(text, at)| inside(at) && text.contains("分钟"))
            .expect("the code it is about");
        let from = point(at.left() + px(60.0), at.top() + px(9.0));
        t.drag(from, from + point(px(80.0), px(0.0)));
        t.run(400);
        assert_copies_selection(t, from + point(px(20.0), px(0.0)), "review");
    });
}

#[test]
fn a_right_click_copies_in_a_topic() {
    e2e(one_session, |t| {
        start_topic(t, "Release plan", &["Claude"]);
        member_says(t, "Bea", "Only the notes are left.", false);
        let (text, _) = select(t, "Only the notes", "Only the notes");
        assert_copies_selection(t, text.center(), "topic");
    });
}

fn composer(t: &mut E2e) -> String {
    t.app(|app, cx| app.composer_input.read(cx).text().to_string())
}

#[test]
fn a_field_is_edited_from_its_menu() {
    e2e(answered, |t| {
        t.open_session("t1");
        t.until_text("The end of it.");
        // It takes the focus with the click.
        let field = t.bounds("composer-input");
        let at = point(field.left() + px(20.0), field.center().y);
        set_clipboard(t, "a draft");
        right_click(t, at);
        assert_eq!(rows(t), FIELD[2..]);
        t.click("text-menu-paste");
        assert_eq!((composer(t).as_str(), said(t)), ("a draft", None));
        no_menu(t);

        right_click(t, at);
        t.click("text-menu-select-all");
        no_menu(t);
        right_click(t, at);
        assert_eq!(rows(t), FIELD);
        t.shot("field");
        assert_eq!(copies(t), "a draft");
        assert_eq!(composer(t), "a draft");

        // All of it is still selected. A clipboard that takes nothing costs nothing either.
        t.run(1800);
        set_clipboard(t, "before");
        IS_STUCK.set(true);
        for id in [COPY, "text-menu-cut"] {
            right_click(t, at);
            t.click(id);
            assert_eq!((composer(t).as_str(), t.clipboard().as_str()), ("a draft", "before"), "{id}");
            assert_eq!(said(t).as_deref(), Some("Not copied: the clipboard didn't take it"), "{id}");
            t.run(1800);
            assert_eq!(notices(t), ["chat-notice"], "{id}: it went by itself");
            t.click("notice-close");
            t.until("it to go", |t| notices(t).is_empty());
        }
        IS_STUCK.set(false);
        right_click(t, at);
        t.click("text-menu-cut");
        assert_eq!((composer(t), t.clipboard().as_str()), (String::new(), "a draft"));
        t.type_text("more");
        assert_eq!(composer(t), "more");
    });
}

#[test]
fn a_password_is_neither_copied_nor_cut_from_its_menu() {
    e2e(|_| {}, |t| {
        t.keys("cmd-,");
        t.click("set-nav-remote");
        t.bounds("remote-offer");
        t.run(400);
        t.click("remote-change-relay");
        t.run(500);
        let account = t.bounds("remote-account");
        t.click("remote-account");
        t.type_text("me");
        t.keys("cmd-a");
        right_click(t, point(account.left() + px(16.0), account.center().y));
        assert_eq!(rows(t), FIELD);
        assert_eq!(copies(t), "me");
        assert_eq!(notices(t), ["notice-over"]);
        t.shot("dialog");

        t.click("remote-password");
        t.type_text("hunter2");
        t.keys("cmd-a");
        let password = t.bounds("remote-password");
        right_click(t, point(password.left() + px(16.0), password.center().y));
        assert_eq!(rows(t), FIELD[2..]);
        t.shot("password");
        let text = t.app(|app, cx| {
            let field: &KarasTextInput = app.remote.password.read(cx);
            field.text().to_string()
        });
        assert_eq!(text, "hunter2");
    });
}

fn is_mouse_heard(t: &mut E2e, col: usize) -> bool {
    let at = format!(";{};1", col + 1);
    t.run(60);
    t.core.typed("t1").contains(&at)
}

#[test]
fn a_right_click_copies_and_pastes_in_the_terminal() {
    e2e(with_screen, |t| {
        show_terminal(t);
        print(t, "some words");
        let (from, to, away) = (cell(t, 0, 0), cell(t, 10, 0), cell(t, 30, 5));
        right_click(t, away);
        assert_eq!(rows(t), UNSELECTED);
        t.shot("nothing-selected");
        // Nothing is selected, so Copy does nothing.
        set_clipboard(t, "ls");
        let paste = t.bounds("text-menu-paste");
        t.click_at(paste.center() - point(px(0.0), px(31.0)));
        assert_eq!((t.clipboard().as_str(), said(t)), ("ls", None));
        t.click("text-menu-paste");
        t.until("the paste", |t| t.core.typed("t1") == "ls");

        t.drag(from, to);
        t.run(100);
        assert_eq!(t.clipboard(), "ls", "selecting alone copied");
        right_click(t, away);
        assert_eq!(rows(t), SELECTED);
        t.shot("selected");
        assert_eq!(copies(t), "some words");
        assert_eq!(notices(t), ["hdr-notice"]);
        t.shot("copied");
        t.keys("cmd-c");
        assert_eq!(t.clipboard(), "some words", "it isn't selected anymore");

        // A clipboard that takes nothing is said as any other failure, and only once too.
        set_clipboard(t, "before");
        IS_STUCK.set(true);
        right_click(t, away);
        t.click(COPY);
        t.run(3000);
        assert_eq!(said(t).as_deref(), Some("Not copied: the clipboard didn't take it"));
        assert_eq!(notices(t), ["hdr-notice"]);
        t.shot("not-copied");
        IS_STUCK.set(false);
        right_click(t, away);
        assert_eq!(copies(t), "some words");
        t.run(2000);
        assert_eq!(said(t), None, "the failure isn't taken back");

        // Escape is for the menu and not for the program.
        right_click(t, away);
        t.keys("escape");
        no_menu(t);
        assert_eq!(t.core.typed("t1"), "ls");
    });
}

#[test]
fn a_program_that_takes_the_mouse_gets_the_right_click_unless_something_is_selected() {
    e2e(with_screen, |t| {
        show_terminal(t);
        print(t, "\x1b[?1002h\x1b[?1006hsome words");
        let (from, to, away) = (cell(t, 0, 0), cell(t, 10, 0), cell(t, 30, 0));
        right_click(t, away);
        no_menu(t);
        assert!(is_mouse_heard(t, 30), "the program didn't hear of it");

        // With shift the mouse is the terminal's.
        let modifiers = Modifiers::shift();
        let (button, click_count) = (MouseButton::Left, 1);
        t.input(PlatformInput::MouseDown(MouseDownEvent {
            button,
            position: from,
            modifiers,
            click_count,
            first_mouse: false,
        }));
        t.input(PlatformInput::MouseMove(MouseMoveEvent {
            position: to,
            pressed_button: Some(button),
            modifiers,
        }));
        t.input(PlatformInput::MouseUp(MouseUpEvent { button, position: to, modifiers, click_count }));
        let before = t.core.typed("t1");
        let on_it = cell(t, 4, 0);
        right_click(t, on_it);
        assert_eq!(rows(t), SELECTED);
        assert_eq!(copies(t), "some words");
        assert!(!t.core.typed("t1")[before.len()..].contains("\x1b[<2"), "the program heard of it");
    });
}

#[test]
fn the_menu_goes_with_whatever_else_is_done() {
    let two = |core: &FakeCore| {
        answered(core);
        one_session(core);
    };
    e2e(two, |t| {
        t.open_session("t1");
        t.until_text("The end of it.");
        let view = t.app(|app, _| app.chat_scroll_handle.bounds());
        t.move_to(view.center(), None);
        t.wheel(5000.0);
        t.run(300);
        let (text, _) = select(t, "The first short", "The first short");
        let selected = selected_text();
        let open = |t: &mut E2e| {
            right_click(t, text.center());
            assert_eq!(rows(t), IN_REPLY);
        };

        open(t);
        t.keys("escape");
        no_menu(t);
        assert_eq!(selected_text(), selected, "escape only closes the menu");

        // Fingers that rest on the trackpad don't scroll.
        open(t);
        t.wheel(0.0);
        t.run(300);
        assert!(t.sees(MENU));
        t.wheel(-40.0);
        no_menu(t);
        t.wheel(40.0);
        t.run(300);

        // Another right click takes it along, or away.
        open(t);
        let there = text.center() - point(px(80.0), px(4.0));
        right_click(t, there);
        let menu = t.bounds(MENU);
        assert!((menu.left() - there.x).abs() < px(2.0) && (menu.top() - there.y).abs() < px(2.0), "{menu:?} isn't at {there:?}");
        right_click(t, point(text.left(), view.bottom() - px(60.0)));
        no_menu(t);

        // One menu at a time.
        open(t);
        let row = t.row("t2").unwrap();
        let row = t.bounds(&row).center();
        right_click(t, row);
        no_menu(t);
        assert!(t.sees("sb-ctx-popover"));
        open(t);
        assert!(!t.sees("sb-ctx-popover"));

        t.click_at(point(text.left(), view.bottom() - px(60.0)));
        no_menu(t);

        select(t, "The first short", "The first short");
        open(t);
        t.app(|app, cx| app.select_pane("hc:t2".into(), cx));
        t.frame();
        assert!(t.all(MENU).is_empty(), "it is there in another session");
    });
}

#[test]
fn the_menu_is_whole_at_the_edges_of_the_window() {
    e2e(with_screen, |t| {
        show_terminal(t);
        let pane = t.bounds("ghostty-terminal-root");
        for at in [
            pane.bottom_right() - point(px(4.0), px(4.0)),
            point(pane.left() + px(4.0), pane.bottom() - px(4.0)),
            point(pane.right() - px(4.0), pane.top() + px(4.0)),
        ] {
            right_click(t, at);
            assert_eq!(rows(t), UNSELECTED);
            let menu = t.bounds(MENU);
            assert!(menu.dilate(px(2.0)).contains(&at), "{menu:?} isn't at {at:?}");
            t.keys("escape");
            no_menu(t);
        }
    });
}

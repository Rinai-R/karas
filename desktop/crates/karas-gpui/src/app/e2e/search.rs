//! The search of the sidebar takes what is typed, and gives the keyboard back when it closes.

use super::sessions::two_sessions;
use super::terminal::{show_terminal, with_screen};
use super::workspaces::{SETTLES, rows, topic_rows, two_workspaces, unfold};
use super::*;

/// What is in the field of the search, and in the message.
fn written(t: &mut E2e) -> (String, String) {
    t.app(|app, cx| {
        let fields = [&app.search_input, &app.composer_input];
        fields.map(|input| input.read(cx).text().to_string()).into()
    })
}

/// With `toggle`, which opens the search and closes it.
#[track_caller]
fn takes_what_is_typed(t: &mut E2e, toggle: fn(&mut E2e)) {
    t.open_session("t1");
    t.click("composer-input");
    t.type_text("To send");
    toggle(t);
    t.bounds("sb-search-bar");
    // Paths are searched too, and the one of the test has a random hex number.
    t.type_text("gamma");
    assert_eq!(written(t), ("gamma".into(), "To send".into()));
    t.until("nothing that fits", |t| t.row("t1").is_none() && t.row("t2").is_none());
    toggle(t);
    t.until("the search to close", |t| !t.sees("sb-search-bar"));
    t.type_text(" later");
    assert_eq!(written(t).1, "To send later");

    // Not only the message: what had the keyboard has it again, and no other.
    t.keys("cmd-f");
    t.type_text("First");
    toggle(t);
    t.type_text("beta");
    toggle(t);
    t.type_text(" answer");
    let find = t.app(|app, cx| app.chat_find_input.read(cx).text().to_string());
    assert_eq!((find.as_str(), written(t).1.as_str()), ("First answer", "To send later"));

    // Unless that is gone.
    toggle(t);
    t.keys("escape");
    assert!(!t.app(|app, _| app.chat_find_open));
    toggle(t);
    t.type_text("!");
    assert_eq!(written(t).1, "To send later!");
}

#[test]
fn a_click_on_the_search_lets_one_type_in_it() {
    e2e(two_sessions, |t| takes_what_is_typed(t, |t| t.click("sb-search-btn")));
}

#[test]
fn the_shortcut_of_the_search_lets_one_type_in_it() {
    e2e(two_sessions, |t| takes_what_is_typed(t, |t| t.keys("cmd-k")));
}

#[test]
fn the_terminal_has_the_keyboard_again_after_a_search() {
    e2e(with_screen, |t| {
        t.open_session("t1");
        show_terminal(t);
        // Beside the conversation it isn't what gets the keyboard by default.
        t.click("hdr-mode-split");
        t.click("ghostty-terminal-root");
        t.type_text("l");
        t.until("the key", |t| t.core.typed("t1") == "l");
        t.click("sb-search-btn");
        t.type_text("hello");
        t.run(300);
        assert_eq!((t.core.typed("t1").as_str(), written(t)), ("l", ("hello".into(), String::new())));
        t.click("sb-search-btn");
        t.type_text("s");
        t.until("the next key", |t| t.core.typed("t1") == "ls");

        // With the sidebar the search goes out of sight, and doesn't keep the keyboard.
        t.click("sb-search-btn");
        t.keys("cmd-b");
        t.type_text("x");
        t.until("the last key", |t| t.core.typed("t1") == "lsx");
        assert_eq!(written(t), (String::new(), String::new()));
    });
}

#[test]
fn a_search_lists_only_what_fits_below_a_bot_folded_or_not() {
    e2e(two_workspaces, |t| {
        let finds = |t: &mut E2e, text: &'static str| {
            t.keys("cmd-k");
            t.type_text(text);
            t.run(SETTLES);
            let found = (rows(t), topic_rows(t), t.sees("sb-archived-ann"));
            assert!(t.sees("sb-bot-ann"));
            t.keys("cmd-k");
            t.run(SETTLES);
            found
        };
        let only_what_fits = |t: &mut E2e| {
            assert_eq!(finds(t, "结算"), (vec!["t2"], 0, false));
            // In the title of a session and in that of the topic.
            assert_eq!(finds(t, "换"), (vec!["t3"], 1, false));
        };
        t.until("the topic", |t| t.app(|app, _| !app.topics.list.is_empty()));
        only_what_fits(t);
        unfold(t);
        only_what_fits(t);
        // By its name one finds the bot with everything below it.
        assert_eq!(finds(t, "发布助手"), (vec!["t2", "t3"], 1, true));
        assert_eq!((rows(t), topic_rows(t)), (vec!["t2", "t3", "t4", "t5"], 1));
    });
}

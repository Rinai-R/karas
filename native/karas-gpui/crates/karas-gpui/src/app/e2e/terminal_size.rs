use super::terminal::{show_terminal, with_screen};
use super::*;

const NOTE: &str = "term-size-note";

fn two_sessions(core: &FakeCore) {
    with_screen(core);
    let address = core.add_session("omp", "play");
    core.print(&address, "\x1b[2J\x1b[Hplay\r\n");
    core.reply(&address, "Hello.");
}

/// The grid the line about the size names.
fn noted(t: &mut E2e) -> Option<(u16, u16)> {
    let noted = t.app(|app, cx| app.terminal_view.read(cx).size_noted());
    assert_eq!(noted.is_some(), t.sees(NOTE));
    noted
}

/// Looks at every few frames for this long.
#[track_caller]
fn never_noted(t: &mut E2e, ms: u64) {
    let end = Instant::now() + Duration::from_millis(ms);
    while Instant::now() < end {
        t.run(30);
        assert_eq!(noted(t), None);
    }
}

/// The sizes the terminal gets until none has come for this long, without a word of them.
#[track_caller]
fn sizes_of_ours(t: &mut E2e, quiet_ms: u64) -> Vec<(u16, u16)> {
    let mut sizes = vec![t.core.screen_size("t1")];
    let mut since = Instant::now();
    while since.elapsed() < Duration::from_millis(quiet_ms) {
        never_noted(t, 30);
        let size = t.core.screen_size("t1");
        if sizes.last() != Some(&size) {
            sizes.push(size);
            since = Instant::now();
        }
    }
    sizes
}

#[test]
fn another_viewers_size_is_told_and_a_button_takes_it() {
    e2e(with_screen, |t| {
        show_terminal(t);
        t.click("ghostty-terminal-root");
        let ours = t.core.screen_size("t1");
        let claims = t.core.size_claims("t1");
        // As high as ours, so there is no room to spare below the text.
        for size in [(82, 35), (82, ours.1)] {
            t.core.other_window("t1", Some(size));
            t.until("the line", |t| noted(t) == Some(size));
            let last = t.app(|app, cx| {
                let terminal = app.terminal_view.read(cx);
                let row = |n| terminal.cell_center(0, n).y;
                let last = usize::from(size.1) - 1;
                row(last) + (row(last) - row(last - 1)) / 2.0
            });
            assert!(last <= t.bounds(NOTE).top(), "it covers the last row");
            t.shot(&format!("{}-rows", size.1));
        }
        // Neither does the line change the size, nor does Karas take it by itself.
        t.run(1500);
        assert_eq!(t.core.screen_size("t1"), (82, ours.1));
        assert_eq!(t.core.size_claims("t1"), claims);

        t.click("term-size-take");
        t.until("our size", |t| t.core.screen_size("t1") == ours);
        t.until("the line to go", |t| noted(t).is_none());
        assert_eq!(t.core.typed("t1"), "", "the program heard of the click");
        never_noted(t, 1300);

        // The other one comes back to it, and may keep it.
        let claims = t.core.size_claims("t1");
        t.core.other_window("t1", Some((60, 20)));
        t.until("the line again", |t| noted(t) == Some((60, 20)));
        t.run(1300);
        assert_eq!(t.core.size_claims("t1"), claims, "Karas fights for the size");
        t.core.other_window("t1", None);
        t.until("the line to go by itself", |t| noted(t).is_none());
    });
}

#[test]
fn a_viewer_that_keeps_the_size_goes_on_being_told() {
    e2e(with_screen, |t| {
        show_terminal(t);
        t.core.other_window("t1", Some((82, 35)));
        t.core.other_window_keeps("t1");
        t.until("the line", |t| noted(t) == Some((82, 35)));
        let claims = t.core.size_claims("t1");
        t.click("term-size-take");
        t.until("the claim", |t| t.core.size_claims("t1") > claims);
        t.run(1500);
        assert_eq!(noted(t), Some((82, 35)));
        assert_eq!(t.core.size_claims("t1"), claims + 1, "one click asks once");
        // Out of sight there is nothing to tell, nor to draw.
        t.click("hdr-mode-chat");
        t.until("nothing more to tell", |t| noted(t).is_none());
    });
}

#[test]
fn no_word_of_the_size_on_opening_switching_or_our_own_resize() {
    e2e(two_sessions, |t| {
        // Both are open elsewhere as well.
        for address in ["t1", "t2"] {
            t.core.other_window(address, Some((82, 35)));
        }
        t.open_session("t1");
        show_terminal(t);
        never_noted(t, 1300);
        for address in ["t2", "t1"] {
            t.open_session(address);
            never_noted(t, 1300);
        }
        // Another one that is only there for a moment.
        t.core.other_window("t1", Some((60, 20)));
        never_noted(t, 400);
        t.core.other_window("t1", None);
        never_noted(t, 1300);

        let wide = t.core.screen_size("t1").0;
        t.core.resize_takes("t1", Duration::from_millis(1800));
        t.click("hdr-insp-toggle");
        never_noted(t, 1700);
        t.until("a narrower screen", |t| t.core.screen_size("t1").0 < wide);
        never_noted(t, 1300);
        // A slow machine asks for more than one size, and the last would take the other's away.
        sizes_of_ours(t, 2500);
        // It does say so when there is something to say.
        t.core.other_window("t1", Some((60, 20)));
        t.until("the line", |t| noted(t) == Some((60, 20)));
    });
}

/// CI was slow enough for the core to announce one size of ours when the next was already asked for.
#[test]
fn an_older_size_of_ours_is_not_anothers() {
    e2e(with_screen, |t| {
        show_terminal(t);
        t.run(500);
        let heard = t.core.resizes_heard("t1");
        t.core.resize_takes("t1", Duration::from_millis(2500));
        t.click("hdr-insp-toggle");
        t.until("the first request", |t| t.core.resizes_heard("t1") > heard);
        t.click("sb-toggle-btn");
        let sizes = sizes_of_ours(t, 3500);
        assert!(sizes.len() > 2, "only one request: {sizes:?}");
        // The same size is another's once ours has been answered.
        t.core.other_window("t1", Some(sizes[1]));
        t.until("the line", |t| noted(t) == Some(sizes[1]));
    });
}

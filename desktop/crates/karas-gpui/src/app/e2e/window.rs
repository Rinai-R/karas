//! What becomes of Karas when its window is closed.

use gpui::{TestAppContext, VisualTestContext};

use super::*;
use crate::command::Command;

/// The offscreen window of the other tests can't be closed.
fn with_closable_window<S: Fn(&FakeCore, WindowHandle<KarasApp>, &mut VisualTestContext)>(
    scenario: S,
) {
    in_own_process::<S>(true, |home, _| {
        let core = FakeCore::listen(&home.join("s"), &home);
        let mut cx = TestAppContext::single();
        cx.executor().allow_parking();
        let window = cx.open_window(size(px(1440.0), px(900.0)), KarasApp::new);
        scenario(&core, window, &mut VisualTestContext::from_window(window.into(), &cx));
    });
}

#[test]
fn a_closed_window_is_only_hidden_and_everything_goes_on() {
    with_closable_window(|core, window, cx| {
        let until_sessions = |count: usize, cx: &mut VisualTestContext| {
            let start = Instant::now();
            while window.read_with(cx, |app, _| app.sessions.snapshot().panes.len()).unwrap() < count {
                assert!(start.elapsed() < PATIENCE, "it doesn't follow the core");
                std::thread::sleep(Duration::from_millis(20));
                cx.executor().advance_clock(Duration::from_millis(20));
                cx.run_until_parked();
            }
        };
        let draft = |app: &KarasApp, cx: &gpui::App| app.composer_input.read(cx).text().to_string();
        core.add_session("omp", "work");
        until_sessions(1, cx);
        let write = |app: &mut KarasApp, _: &mut Window, cx: &mut Context<KarasApp>| {
            app.composer_input.update(cx, |input, cx| input.set_text("a draft", cx));
        };
        window.update(cx, write).unwrap();

        assert!(!cx.simulate_close());
        assert!(window.read_with(cx, |app, _| app.put_away).unwrap());
        core.add_session("omp", "work");
        until_sessions(2, cx);

        let follow = |app: &mut KarasApp, window: &mut Window, cx: &mut Context<KarasApp>| {
            app.follow_link(Command::Shortcuts, window, cx);
        };
        window.update(cx, follow).unwrap();
        cx.run_until_parked();
        assert!(cx.update(|window, _| window.is_window_active()));
        assert!(!window.read_with(cx, |app, _| app.put_away).unwrap());
        assert_eq!(window.read_with(cx, draft).unwrap(), "a draft");
    });
}

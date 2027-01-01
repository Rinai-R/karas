use super::*;

/// Text long enough to break anew at every width.
fn long_read(core: &FakeCore) {
    core.add_session("omp", "work");
    let more = "It goes on for quite a while. ".repeat(14);
    for n in 0..40 {
        core.say("t1", &format!("Paragraph {n} begins. {more}"));
    }
    core.reply("t1", "The end.");
}

fn edge(t: &mut E2e, id: &str) -> Point<Pixels> {
    t.bounds(id).center()
}

fn width(t: &mut E2e) -> u32 {
    t.app(|app, _| app.cfg.chat.width)
}

#[test]
fn the_conversation_is_widened_by_its_edges_and_stays_so() {
    e2e(long_read, |t| {
        t.until_text("The end.");
        t.run(700);
        let composer = |t: &mut E2e| f32::from(t.bounds("composer-input").size.width);
        let (text, input) = (t.text_bounds("Paragraph 39").size.width, composer(t));
        let right = edge(t, "chat-edge-right");
        t.move_to(right, None);
        t.run(200);
        t.shot("edge");
        t.drag(right, right + point(px(100.0), px(0.0)));
        t.run(200);
        // Both edges move, and with them the text and the composer.
        assert_eq!(width(t), 980);
        assert_eq!(edge(t, "chat-edge-right").x, right.x + px(100.0));
        assert!((t.text_bounds("Paragraph 39").size.width - text - px(200.0)).abs() < px(1.0));
        assert!((composer(t) - input - 200.0).abs() < 1.0);
        assert!(t.below().abs() < 1.0, "the end is {} away", t.below());
        assert!(crate::content::chat_selection::selected_text().is_none());
        let saved = |t: &E2e| std::fs::read_to_string(t.home.join("config/settings.jsonc")).unwrap();
        assert!(saved(t).contains("\"width\": 980"));
        t.shot("wide");

        // The mouse moves on without it, and only a double click puts it back.
        t.move_to(right, None);
        t.run(100);
        let left = edge(t, "chat-edge-left");
        t.click_at(left);
        assert_eq!(width(t), 980);
        t.press(MouseButton::Left, 2);
        t.release(MouseButton::Left, 2);
        t.run(200);
        assert_eq!(edge(t, "chat-edge-right"), right);
        assert!(saved(t).contains("\"width\": 780"));

        let left = edge(t, "chat-edge-left");
        t.drag(left, left + point(px(400.0), px(0.0)));
        assert_eq!(width(t), 480);
        t.shot("slim");
    });
}

#[test]
fn the_text_being_read_stays_in_place_while_the_width_changes() {
    e2e(long_read, |t| {
        t.until_text("The end.");
        t.run(700);
        let feed = t.app(|app, _| app.chat_scroll_handle.bounds());
        t.move_to(feed.center(), None);
        t.wheel(1500.0);
        t.run(300);
        let at_top = |_: &mut E2e| {
            let runs = crate::content::chat_selection::painted().into_iter();
            let mut runs = runs.filter(|(text, _)| text.starts_with("Paragraph"));
            let (text, at) = runs.find(|(_, at)| at.bottom() > feed.top()).unwrap();
            let read = (feed.top() - at.top()) / at.size.height;
            (text.split(" begins").next().unwrap().to_string(), read)
        };
        let (paragraph, read) = at_top(t);
        let right = edge(t, "chat-edge-right");
        t.move_to(right, None);
        t.press(MouseButton::Left, 1);
        for step in (1..=60).chain((-60..60).rev()) {
            t.move_to(right + point(px(step as f32 * 2.0), px(0.0)), Some(MouseButton::Left));
            // The very next frame has it right already.
            t.frame();
            let (now, reads) = at_top(t);
            assert_eq!(now, paragraph, "at step {step}");
            assert!((reads - read).abs() < 0.12, "{read} became {reads} at step {step}");
        }
        t.release(MouseButton::Left, 1);
        assert_eq!(width(t), 540);

        // Also when it is the space for it that changes.
        t.click("hdr-mode-split");
        t.run(900);
        t.click("hdr-mode-chat");
        t.run(900);
        assert_eq!(at_top(t).0, paragraph);
    });
}

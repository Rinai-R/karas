use super::topics::{member_says, one_session, start_topic};
use super::*;

const WORDS: &str = "Bake twelve loaves";

/// How wide the light text in this part of the window is, in pixels of the picture.
#[track_caller]
fn width_of_text(t: &mut E2e, area: Bounds<Pixels>) -> u32 {
    let picture = t.picture_of(area);
    // The caret is blue.
    let light = picture.enumerate_pixels().filter(|(_, _, p)| p[0] > 150).map(|(x, _, _)| x);
    let (from, to) = light.fold((u32::MAX, 0), |(from, to), x| (from.min(x), to.max(x)));
    assert!(from < to, "no text in {area:?}");
    to - from
}

/// Expects the words typed into `input` to be as large as those said above it, and returns how wide.
#[track_caller]
fn same_size(t: &mut E2e, input: &str, said: Bounds<Pixels>) -> u32 {
    let field = t.bounds(input);
    let (typed, said) = (width_of_text(t, field), width_of_text(t, said));
    assert!(typed.abs_diff(said) <= 3, "{typed} typed, {said} said");
    typed
}

/// Where the words were said last, which is the lowest place.
#[track_caller]
fn said(t: &mut E2e) -> Bounds<Pixels> {
    t.until_text(WORDS);
    let runs = crate::content::chat_selection::painted().into_iter().filter(|(run, _)| run == WORDS);
    runs.map(|(_, at)| at).max_by(|a, b| a.left().partial_cmp(&b.left()).unwrap()).unwrap()
}

fn follows_the_conversation(t: &mut E2e, input: &'static str) {
    t.click(input);
    t.type_text(WORDS);
    let measure = |t: &mut E2e| {
        t.run(300);
        let said = said(t);
        same_size(t, input, said)
    };
    let usual = measure(t);
    t.keys("cmd-= cmd-+ cmd-=");
    let larger = measure(t);
    assert!(larger as f32 > usual as f32 * 1.15, "{larger} after {usual}");
    t.keys("cmd-- cmd-- cmd-- cmd-- cmd--");
    let smaller = measure(t);
    assert!((smaller as f32) < usual as f32 * 0.9, "{smaller} after {usual}");
    t.keys("cmd-0");
    assert_eq!(measure(t), usual);
}

fn says_it(core: &FakeCore) {
    let address = core.add_session("omp", "work");
    core.reply(&address, WORDS);
}

fn composed(t: &mut E2e) -> String {
    t.app(|app, cx| app.composer_input.read(cx).text().to_string())
}

#[test]
fn what_is_typed_is_as_large_as_the_conversation() {
    e2e(says_it, |t| {
        follows_the_conversation(t, "composer-input");
        // Also from the settings, with the draft still there.
        t.keys("cmd-,");
        t.click("set-nav-chat");
        t.run(400);
        t.click("set-chat-size-inc");
        t.click("set-chat-size-inc");
        t.keys("escape");
        t.until("the settings to go", |t| !t.sees("settings-modal-card"));
        t.run(400);
        assert_eq!((t.app(|app, _| app.cfg.chat.font_size), composed(t).as_str()), (15, WORDS));
        let said = said(t);
        same_size(t, "composer-input", said);
    });
}

#[test]
fn what_is_typed_in_the_side_chat_is_as_large_as_its_messages() {
    e2e(says_it, |t| {
        let words = t.text_bounds(WORDS);
        t.drag(point(words.left() + px(1.0), words.center().y), point(words.left() + px(200.0), words.center().y));
        t.click("sel-side-chat");
        t.click("side-input");
        t.type_text("explain");
        t.keys("enter");
        t.until("the side chat", |t| t.core.calls("terminal.run").len() == 1);
        t.core.reply("t2", WORDS);
        let main = words.left();
        t.until("its answer", |t| said(t).left() > main + px(100.0));
        t.run(400);
        follows_the_conversation(t, "side-input");
    });
}

#[test]
fn what_is_typed_in_a_topic_is_as_large_as_its_posts() {
    e2e(one_session, |t| {
        start_topic(t, "Bread", &[]);
        member_says(t, "Bea", WORDS, false);
        follows_the_conversation(t, "topic-input");
    });
}

#[test]
fn the_field_grows_by_lines_and_the_row_below_it_stays() {
    e2e(says_it, |t| {
        t.click("composer-input");
        t.type_text("one");
        t.keys("shift-enter");
        t.type_text("two");
        t.keys("shift-enter");
        t.type_text("three");
        t.run(300);
        let below = |t: &mut E2e| {
            ["cmp-attach-btn", "cmp-model-btn", "cmp-effort-btn", "cmp-send-btn"].map(|id| t.bounds(id))
        };
        let usual = below(t);
        let set = |t: &mut E2e, size: u32| {
            t.app(|app, _| app.cfg.chat.font_size = size);
            t.window(|window, cx| {
                let app = window.root::<KarasApp>().flatten().unwrap();
                app.update(cx, |app, cx| app.mutate_config(window, cx, |_| {}));
            });
            t.run(300);
        };
        for size in [24, 10] {
            set(t, size);
            let tall = f32::from(t.bounds("composer-input").size.height);
            assert!((tall - 3.0 * 1.45 * size as f32).abs() < 1.0, "{tall} at {size}");
            assert_eq!(below(t), usual, "at {size}");
            t.shot(&format!("at-{size}"));

            // A press goes to the letter under it, and what is selected is what was dragged over.
            let field = t.bounds("composer-input");
            let line = 1.45 * size as f32;
            let second = field.origin + point(px(14.0), px(line * 1.5));
            t.drag(second, second + point(px(200.0), px(0.0)));
            t.keys("cmd-c");
            assert_eq!(t.clipboard(), "two", "at {size}");
        }

        // With more lines than it shows, the caret stays in sight when they grow.
        t.keys("cmd-down");
        for _ in 0..9 {
            t.keys("shift-enter");
        }
        t.run(200);
        set(t, 24);
        let field = t.bounds("composer-input");
        assert!((f32::from(field.size.height) - 348.0).abs() < 1.0, "{field:?}");
        let caret = t.app(|app, _| gpui::Rgba::from(app.theme.cursor));
        let caret = [caret.r, caret.g, caret.b].map(|part| (part * 255.0) as u8);
        let picture = t.picture_of(field);
        let shown = picture.pixels().filter(|p| p.0.iter().zip(caret).all(|(a, b)| a.abs_diff(b) < 30));
        assert!(shown.count() > 60, "the caret is out of sight");
        assert_eq!(below(t), usual);
        t.shot("full");
    });
}

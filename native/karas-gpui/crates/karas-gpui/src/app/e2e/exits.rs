//! What closes goes the way it came: it is seen for a moment longer, as it was, and is in nobody's
//! way meanwhile.

use serde_json::json;

use super::agent_messages::{a_busy_session, cards};
use super::diff::{a_change, code, comment, finish, open_panel, turn};
use super::sessions::{two_sessions, working_bot};
use super::terminal::{print, show_terminal, with_screen};
use super::topics::{one_session, start_topic};
use super::triggers::{Clock, add_bot, add_trigger, close_editor, edit_bot};
use super::*;
use crate::app::ActiveModal;

/// Steps of the app's own clock, so that a slow machine sees the same frames.
const STEP: u64 = 10;
const STEPS: usize = 45;

pub(super) fn step(t: &mut E2e, ms: u64) {
    t.cx.advance_clock(Duration::from_millis(ms));
    t.frame();
}

/// Presses a key without any time going by.
fn tap(t: &mut E2e, key: &'static str) {
    let key = Keystroke::parse(key).unwrap();
    t.window(|window, cx| window.dispatch_keystroke(key, cx));
    t.frame();
}

/// Clicks without any time going by.
fn poke(t: &mut E2e, at: Point<Pixels>) {
    t.move_to(at, None);
    t.press(MouseButton::Left, 1);
    t.release(MouseButton::Left, 1);
}

fn poke_on(t: &mut E2e, id: &str) {
    let at = t.bounds(id).center();
    poke(t, at);
}

/// How much the two pictures differ in all.
fn distance(a: &image::RgbaImage, b: &image::RgbaImage) -> f64 {
    assert_eq!(a.dimensions(), b.dimensions());
    a.as_raw().iter().zip(b.as_raw()).map(|(a, b)| f64::from(a.abs_diff(*b))).sum()
}

/// `values` go from the first to the last through at least three others, and never back.
#[track_caller]
pub(super) fn assert_glides(values: &[f64], what: &str) {
    let (from, to) = (values[0], values[values.len() - 1]);
    let whole = (from - to).abs();
    assert!(whole > 0.0, "{what} doesn't change: {values:?}");
    let left: Vec<f64> = values.iter().map(|v| (v - to).abs() / whole).collect();
    let between = left.iter().filter(|v| (0.02..0.98).contains(*v)).count();
    assert!(between >= 3, "{what} jumps: {left:.2?}");
    assert!(left.windows(2).all(|w| w[1] <= w[0] + 0.03), "{what} goes back: {left:.2?}");
}

/// Closes what is at `id` with `close`, which takes no time, and sees it off.
#[track_caller]
fn assert_fades(t: &mut E2e, id: &str, close: impl FnOnce(&mut E2e)) {
    let area = t.bounds(id);
    t.run(500);
    let open = t.picture_of(area);
    close(t);
    let mut frames = vec![t.picture_of(area)];
    let changed = difference(&open, &frames[0]);
    assert!(changed < 900, "{id} isn't as it was at first: {changed}");
    // A picture of the window is slow to take, so none are taken once it is gone.
    for _ in 0..STEPS {
        step(t, STEP);
        if !t.all(id).is_empty() {
            frames.push(t.picture_of(area));
        }
    }
    assert!(t.all(id).is_empty(), "{id} is still drawn");
    let end = t.picture_of(area);
    frames.push(end.clone());
    assert!(difference(&open, &end) > 300, "{id} can't be seen");
    let left: Vec<f64> = frames.iter().map(|frame| distance(frame, &end)).collect();
    assert_glides(&left, id);
}

/// What `measure` gives changes step by step once `close` was done.
#[track_caller]
fn assert_moves(
    t: &mut E2e,
    what: &str,
    measure: impl Fn(&mut E2e) -> f32,
    close: impl FnOnce(&mut E2e),
) {
    t.run(700);
    let mut values = vec![f64::from(measure(t))];
    close(t);
    values.push(f64::from(measure(t)));
    for _ in 0..STEPS {
        step(t, STEP);
        values.push(f64::from(measure(t)));
    }
    assert_glides(&values, what);
}

fn top(id: &'static str) -> impl Fn(&mut E2e) -> f32 {
    move |t| f32::from(t.bounds(id).top())
}

fn height(id: &'static str) -> impl Fn(&mut E2e) -> f32 {
    move |t| f32::from(t.bounds(id).size.height)
}

fn composer(t: &mut E2e) -> String {
    t.app(|app, cx| app.composer_input.read(cx).text().to_string())
}

fn a_long_session_and_a_picture(core: &FakeCore) {
    let address = core.add_session("omp", "alpha");
    for n in 0..40 {
        core.say(&address, &format!("Line number {n}."));
    }
    let cwd = core.terminal(&address)["cwd"].as_str().unwrap().to_string();
    let red = image::RgbaImage::from_pixel(300, 200, image::Rgba([230, 30, 30, 255]));
    red.save(format!("{cwd}/red.png")).unwrap();
    core.reply(&address, "Look: ![red](red.png)");
    let other = core.add_session("omp", "beta");
    core.reply(&other, "Second answer.");
}

fn open_menu_of(t: &mut E2e, address: &str) {
    let row = t.row(address).unwrap();
    t.hover(&row);
    t.press(MouseButton::Right, 1);
    t.release(MouseButton::Right, 1);
    t.bounds("sb-ctx-popover");
    // The row's tooltip would come up over it.
    t.move_to(point(px(700.0), px(300.0)), None);
}

fn open_picture(t: &mut E2e) {
    t.until("the picture", |t| t.all("md-img-").iter().any(|id| t.sees(id)));
    let picture = t.all("md-img-").into_iter().find(|id| t.sees(id)).unwrap();
    t.click(&picture);
    t.bounds("viewer");
}

#[test]
fn the_menus_of_the_composer_go_as_they_were() {
    e2e(two_sessions, |t| {
        t.open_session("t1");
        t.click("cmp-model-btn");
        assert_fades(t, "composer-model-popover", |t| tap(t, "escape"));
        t.click("cmp-model-btn");
        assert_fades(t, "composer-model-popover", |t| poke_on(t, "cmp-model-btn"));
        // The mark of the one in use doesn't move to the one that is picked.
        t.click("cmp-model-btn");
        t.hover("mdl-opt-1");
        assert_fades(t, "composer-model-popover", |t| poke_on(t, "mdl-opt-1"));
        t.click("cmp-effort-btn");
        assert_fades(t, "composer-effort-popover", |t| poke_on(t, "cmp-effort-btn"));
    });
}

#[test]
fn the_menu_of_a_session_goes_as_it_was() {
    e2e(two_sessions, |t| {
        t.open_session("t1");
        open_menu_of(t, "t1");
        assert_fades(t, "sb-ctx-popover", |t| tap(t, "escape"));
        open_menu_of(t, "t1");
        assert_fades(t, "sb-ctx-popover", |t| poke(t, point(px(700.0), px(300.0))));
        // Nor does its text change to what the next click would do.
        open_menu_of(t, "t1");
        t.hover("sb-ctx-pin");
        assert_fades(t, "sb-ctx-popover", |t| poke_on(t, "sb-ctx-pin"));
    });
}

#[test]
fn what_is_offered_while_typing_folds_away() {
    e2e(two_sessions, |t| {
        t.open_session("t1");
        // These take room below the composer.
        let above = top("composer-input");
        t.click("composer-input");
        t.type_text("/");
        assert_moves(t, "the composer", &above, |t| tap(t, "backspace"));
        std::fs::write(t.home.join("alpha/notes.md"), "").unwrap();
        t.type_text("@no");
        t.bounds("file-mention-0");
        assert_moves(t, "the composer", &above, |t| tap(t, "space"));
    });
}

#[test]
fn what_lies_over_a_conversation_fades_out() {
    e2e(a_long_session_and_a_picture, |t| {
        t.open_session("t1");
        open_picture(t);
        assert_fades(t, "viewer-picture", |t| tap(t, "escape"));
        open_picture(t);
        assert_fades(t, "viewer-picture", |t| poke_on(t, "viewer-close"));

        t.keys("cmd-f");
        t.type_text("number 3");
        assert_fades(t, "chat-find-bar", |t| tap(t, "escape"));
        t.move_to(point(px(700.0), px(300.0)), None);
        t.wheel(600.0);
        t.bounds("chat-jump-latest-btn");
        t.run(400);
        poke_on(t, "chat-jump-latest-btn");
        assert!(!t.all("chat-jump-latest-btn").is_empty(), "it is gone at once");
        assert!(!t.sees("chat-jump-latest-btn"), "it can still be clicked");
        for _ in 0..STEPS {
            step(t, STEP);
        }
        assert!(t.all("chat-jump-latest-btn").is_empty());
    });
}

#[test]
fn the_search_folds_with_the_list_below_it() {
    e2e(two_sessions, |t| {
        t.open_session("t1");
        let below = top("sb-bots-toggle");
        assert_moves(t, "the list", &below, |t| tap(t, "cmd-k"));
        // Paths are searched too, and the one of the test has a random hex number.
        t.type_text("beta");
        t.until("only what fits", |t| t.row("t1").is_none());
        assert_moves(t, "the list", &below, |t| {
            tap(t, "cmd-k");
            // The list is whole again at once, and typing goes to the message.
            assert!(t.row("t1").is_some());
            tap(t, "x");
            assert_eq!(composer(t), "x");
            let said = t.app(|app, cx| app.search_input.read(cx).text().to_string());
            assert_eq!(said, "beta", "it is emptied before it is gone");
        });
        // It is empty when it comes back.
        t.keys("cmd-k");
        assert_eq!(t.app(|app, cx| app.search_input.read(cx).text().to_string()), "");
        assert_moves(t, "the list", &below, |t| poke_on(t, "sb-search-btn"));
    });
}

#[test]
fn banners_and_questions_give_their_room_back_step_by_step() {
    e2e(two_sessions, |t| {
        t.open_session("t1");
        t.until_text("First answer.");
        let feed = height("chat-feed-scroll");
        let banner = |text: Option<&str>| {
            let text = text.map(str::to_string);
            move |t: &mut E2e| {
                t.app(|app, cx| {
                    app.told = Default::default();
                    if let Some(text) = text {
                        app.say(text, cx);
                    }
                    cx.notify();
                });
                t.frame();
            }
        };
        assert_moves(t, "the room for a banner", &feed, banner(Some("Something was copied")));
        assert_moves(t, "the room of a banner", &feed, banner(None));

        t.core.set("t1", "screen", json!("Do you want to proceed?\n❯ 1. Yes\n  2. No\n\nEsc to cancel"));
        t.core.set("t1", "status", json!({ "state": "blocked", "kind": "question" }));
        t.bounds("prompt-opt-1");
        assert_moves(t, "the room of a question", &feed, |t| {
            t.core.set("t1", "screen", json!(""));
            t.core.set("t1", "status", json!({ "state": "idle" }));
            while t.app(|app, _| app.asked().is_some()) {
                std::thread::sleep(Duration::from_millis(5));
                step(t, 1);
            }
        });
    });
}

#[test]
fn a_closed_menu_takes_no_clicks() {
    e2e(two_sessions, |t| {
        t.open_session("t1");
        t.click("cmp-model-btn");
        let small = t.bounds("mdl-opt-1").center();
        tap(t, "escape");
        step(t, 20);
        poke(t, small);
        t.run(600);
        assert!(t.core.calls("terminal.send").is_empty(), "a model was picked from a closed menu");

        open_menu_of(t, "t2");
        let close = t.bounds("sb-ctx-close").center();
        tap(t, "escape");
        step(t, 20);
        poke(t, close);
        t.run(600);
        assert!(t.app(|app, _| app.active_modal == ActiveModal::None), "a closed menu was used");
    });
}

#[test]
fn what_is_under_a_closing_picture_or_dialog_can_be_clicked() {
    e2e(a_long_session_and_a_picture, |t| {
        t.open_session("t1");
        open_picture(t);
        tap(t, "escape");
        step(t, 20);
        let other = t.row("t2").unwrap();
        poke_on(t, &other);
        t.until("the other session", |t| t.is_open("t2"));
        t.run(600);
        t.keys("cmd-,");
        t.bounds("settings-modal-card");
        t.run(500);
        tap(t, "escape");
        step(t, 20);
        let first = t.row("t1").expect("the sidebar is under a dialog that closes");
        poke_on(t, &first);
        assert!(t.is_open("t1") || { t.run(60); t.is_open("t1") });
        // The keys are the composer's right away.
        t.keys("cmd-f");
        tap(t, "escape");
        tap(t, "y");
        assert_eq!(composer(t), "y");
    });
}

#[test]
fn opened_again_on_its_way_out_it_goes_on_from_there() {
    e2e(two_sessions, |t| {
        t.open_session("t1");
        t.click("cmp-model-btn");
        t.run(500);
        let area = t.bounds("composer-model-popover");
        let open = t.picture_of(area);
        poke_on(t, "cmp-model-btn");
        step(t, 30);
        let going = distance(&open, &t.picture_of(area));
        assert!(going > 0.0);
        poke_on(t, "cmp-model-btn");
        let mut left = vec![going];
        for _ in 0..STEPS {
            left.push(distance(&open, &t.picture_of(area)));
            step(t, STEP);
        }
        assert!(t.sees("composer-model-popover"));
        tap(t, "escape");
        t.run(500);
        // It slows down before it turns around, but gets nowhere near gone.
        let gone = distance(&open, &t.picture_of(area));
        let left: Vec<f64> = left.iter().map(|v| v / gone).collect();
        assert_eq!(left[STEPS], 0.0);
        assert!(left.iter().all(|v| *v < 0.7), "it starts over: {left:.2?}");
        assert!(left.windows(2).all(|w| (w[1] - w[0]).abs() < 0.2), "it jumps: {left:.2?}");

        let below = top("sb-bots-toggle");
        t.keys("cmd-k");
        t.run(700);
        let full = below(t);
        tap(t, "cmd-k");
        step(t, 40);
        let part = below(t);
        assert!(part < full, "it doesn't fold");
        tap(t, "cmd-k");
        let mut tops = vec![part];
        for _ in 0..STEPS {
            step(t, STEP);
            tops.push(below(t));
        }
        assert!(tops[1] > part - 6.0, "it starts over: {tops:.1?}");
        assert_eq!(tops[STEPS], full);
    });
}

#[test]
fn quick_changes_leave_nothing_behind() {
    e2e(two_sessions, |t| {
        t.open_session("t1");
        t.move_to(point(px(700.0), px(300.0)), None);
        t.run(700);
        let things: [(&str, &[&str]); 3] = [
            ("cmp-model-btn", &["composer-model-popover"]),
            ("cmp-effort-btn", &["composer-effort-popover"]),
            ("sb-search-btn", &["sb-search-bar"]),
        ];
        let calm = |t: &mut E2e| {
            let sidebar = t.bounds("sb-main-scroll");
            let feed = t.bounds("chat-feed-scroll");
            (t.picture_of(sidebar), t.picture_of(feed))
        };
        let before = calm(t);
        for (button, shown) in things {
            for presses in [8, 9] {
                for n in 0..presses {
                    poke_on(t, button);
                    step(t, 7 * (n % 4) as u64);
                }
                t.run(700);
                for id in shown {
                    let there = presses == 9;
                    assert_eq!(t.sees(id), there, "{id} after {presses} presses");
                    assert_eq!(t.all(id).is_empty(), !there, "{id} after {presses} presses");
                }
            }
            t.click(button);
            t.move_to(point(px(700.0), px(300.0)), None);
            t.run(700);
            let after = calm(t);
            assert_same(&before.0, &after.0, button);
            assert_same(&before.1, &after.1, button);
        }
    });
}

#[test]
fn another_session_is_there_at_once() {
    e2e(two_sessions, |t| {
        t.open_session("t1");
        t.click("cmp-model-btn");
        t.bounds("composer-model-popover");
        t.app(|app, cx| app.say("Something was copied".to_string(), cx));
        t.run(600);
        let feed = height("chat-feed-scroll");
        let less = feed(t);
        t.app(|app, cx| {
            app.told = Default::default();
            app.select_pane("hc:t2".to_string(), cx);
        });
        t.frame();
        assert!(t.is_open("t2"));
        let all = feed(t);
        assert!(all > less, "the banner of the last session is there");
        t.run(600);
        assert_eq!(feed(t), all);
        assert!(t.all("composer-model-popover").is_empty(), "the menu of the last session is there");
    });
}

#[test]
fn what_is_told_or_offered_for_a_moment_fades_out() {
    e2e(two_sessions, |t| {
        t.open_session("t1");
        let words = t.text_bounds("First answer.");
        t.drag(
            point(words.left() + px(1.0), words.center().y),
            point(words.right() + px(30.0), words.center().y),
        );
        assert_fades(t, "selection-bar", |t| tap(t, "escape"));
        t.app(|app, cx| {
            app.external_cfg_error = Some("line 3: a comma is missing".to_string());
            cx.notify();
        });
        assert_fades(t, "ext-cfg-error-banner", |t| {
            t.app(|app, cx| {
                app.external_cfg_error = None;
                cx.notify();
            });
            t.frame();
        });
    });
}

#[test]
fn what_is_offered_for_changes_fades_out() {
    e2e(|core| a_change(core, "omp"), |t| {
        t.until_text("排好了");
        open_panel(t);
        turn(t, "trip.ts");
        comment(t, "trip.ts", "分钟", "分钟", "In English, please.");
        let from = code(t, "trip.ts", "const found", 2.0);
        t.drag(from, from + point(px(60.0), px(0.0)));
        t.bounds("diff-sel-comment");
        assert_fades(t, "selection-bar", |t| tap(t, "escape"));
        finish(t);
        t.type_text("Nearly there.");
        assert_fades(t, "review-form", |t| tap(t, "escape"));
    });
}

#[test]
fn a_message_from_another_session_folds_back_into_its_line() {
    e2e(a_busy_session, |t| {
        t.open_session("t1");
        t.until("four cards", |t| cards(t).len() == 4);
        let card = cards(t)[0].0.clone();
        let [row, more] = ["hc-row-", "more-hc-"].map(|id| card.replace("hc-card-", id));
        let tall = |t: &mut E2e| f32::from(t.bounds(&card).size.height);
        let line = tall(t);
        assert_moves(t, "a message that unfolds", tall, |t| poke_on(t, &row));
        // How long what was folded is kept goes by the real time, which a slow machine runs out of.
        let key = card.replace("hc-card-", "hc-");
        let long = Duration::from_secs(60);
        assert_moves(t, "a message that folds", tall, |t| {
            poke_on(t, &row);
            t.app(|app, _| app.open_state.get_mut(&key).unwrap().1 += long);
        });
        t.app(|app, _| app.open_state.get_mut(&key).unwrap().1 -= long);
        t.run(700);
        assert!(t.all("hc-ground-").is_empty() && tall(t) == line);

        // On its way it takes no clicks.
        poke_on(t, &row);
        t.run(800);
        let at = t.bounds(&more).center();
        poke_on(t, &row);
        step(t, STEP);
        poke(t, at);
        let all = format!("{key}:all");
        assert!(!t.app(|app, _| app.open_state[&all].0), "it was asked for more");
        t.run(800);
        assert_eq!(tall(t), line);
    });
}

#[test]
fn a_message_the_search_unfolded_folds_when_that_is_over() {
    e2e(a_busy_session, |t| {
        t.open_session("t1");
        t.until("four cards", |t| cards(t).len() == 4);
        let card = cards(t)[0].0.clone();
        let tall = |t: &mut E2e| f32::from(t.bounds(&card).size.height);
        let line = tall(t);
        let find = |t: &mut E2e| {
            t.keys("cmd-f");
            t.type_text("trip.json");
            t.until("all of it", |t| cards(t)[0].1.size.height > px(line * 2.0));
        };
        find(t);
        assert_moves(t, "what was found", tall, |t| tap(t, "escape"));
        t.run(300);
        assert!(t.all("hc-ground-").is_empty() && tall(t) == line);

        // The same when it is no longer what is searched for.
        find(t);
        assert_moves(t, "what is not found any more", tall, |t| tap(t, "x"));
        t.run(300);
        assert!(t.all("hc-ground-").is_empty() && tall(t) == line);
    });
}

#[test]
fn earlier_settings_fold_away() {
    e2e(two_sessions, |t| {
        // A change, so that there is a version before it.
        t.keys("cmd-=");
        t.app(|app, cx| app.open_settings(crate::settings_modal::SettingsPage::Config, cx));
        t.click("set-cfg-hist");
        t.until("a version", |t| t.sees("set-ver-restore-0"));
        t.run(600);
        poke_on(t, "set-cfg-hist");
        assert!(!t.all("set-ver-restore-0").is_empty(), "it is gone at once");
        assert!(!t.sees("set-ver-restore-0"), "it can still be clicked");
        for _ in 0..STEPS {
            step(t, STEP);
        }
        assert!(t.all("set-ver-restore-0").is_empty());
    });
}

#[test]
fn a_dialog_that_makes_room_for_another_fades_out_below_it() {
    e2e(two_sessions, |t| {
        t.keys("cmd-shift-p");
        t.bounds("command-palette-card");
        t.type_text("Settings");
        assert_fades(t, "command-palette-card", |t| {
            t.app(|app, cx| {
                app.active_modal = ActiveModal::None;
                cx.notify();
            });
            t.frame();
        });
        t.keys("cmd-shift-p");
        t.bounds("command-palette-card");
        t.run(500);
        t.app(|app, cx| app.open_settings(crate::settings_modal::SettingsPage::Home, cx));
        t.frame();
        assert!(!t.all("command-palette-card").is_empty(), "it is gone at once");
        t.run(600);
        assert!(t.all("command-palette-card").is_empty());
        assert!(t.sees("settings-modal-card"));
    });
}

/// The form of the saved trigger, over the settings of its bot.
fn open_form(t: &mut E2e, trigger: &str) {
    t.click(&format!("trigger-{trigger}"));
    t.bounds("trigger-card");
    t.move_to(point(px(700.0), px(20.0)), None);
    t.run(500);
}

#[test]
fn the_form_of_a_trigger_fades_out_over_the_settings_of_its_bot() {
    e2e(two_sessions, |t| {
        Clock::start(t);
        let bot = add_bot(t, "Ann", "Answer in rhymes.");
        let id = add_trigger(t, &bot, |t| t.type_text("Morning"));
        open_form(t, &id);
        let area = t.bounds("trigger-card");
        let open = t.picture_of(area);
        tap(t, "escape");
        let first = t.picture_of(area);
        assert!(difference(&open, &first) < 900, "it isn't as it was at first");
        let mut frames = Vec::new();
        for _ in 0..5 {
            step(t, 20);
            assert!(!t.all("trigger-card").is_empty(), "it is gone at once");
            frames.push(t.picture_of(area));
        }
        t.run(600);
        assert!(t.all("trigger-card").is_empty() && t.sees("bot-modal-card"));
        // The settings come up while it goes, so what is between isn't on a line from one to the
        // other.
        let end = t.picture_of(area);
        let differs = |a, b| difference(a, b) > 300;
        let between = frames.iter().filter(|frame| differs(&open, frame) && differs(&end, frame));
        assert!(between.count() >= 3, "it jumps");

        for by in ["trigger-close", "trigger-cancel", "trigger-save"] {
            open_form(t, &id);
            poke_on(t, by);
            step(t, 20);
            assert!(!t.all("trigger-card").is_empty(), "{by}: it is gone at once");
            assert!(!t.sees("trigger-card") && t.sees("bot-modal-card"), "{by} doesn't lead back");
            t.run(600);
            assert!(t.all("trigger-card").is_empty(), "{by}: it is still drawn");
        }
    });
}

#[test]
fn the_settings_of_a_bot_take_clicks_while_the_form_of_a_trigger_goes() {
    e2e(two_sessions, |t| {
        Clock::start(t);
        let bot = add_bot(t, "Ann", "Answer in rhymes.");
        let id = add_trigger(t, &bot, |t| t.type_text("Morning"));
        // What is clicked meanwhile is what lies below: here the switch of the trigger.
        let switch = format!("trigger-on-{id}");
        let at = t.bounds(&switch).center();
        let is_on = |t: &mut E2e| t.app(|app, _| app.triggers.list[0].setup.on);
        assert!(is_on(t));
        open_form(t, &id);
        assert!(t.bounds("trigger-card").contains(&at), "the form doesn't cover the switch");
        tap(t, "escape");
        step(t, 20);
        assert!(!t.all("trigger-card").is_empty(), "it is gone at once");
        poke(t, at);
        t.until("the switch to be turned", |t| !is_on(t));
        t.run(600);
        assert!(t.all("trigger-card").is_empty() && t.sees("bot-modal-card"));

        // Opened and closed in quick succession, one of the two is left.
        for n in 0..7 {
            if t.app(|app, _| app.active_modal == ActiveModal::Trigger) {
                tap(t, "escape");
            } else {
                let id = id.clone();
                t.app(|app, cx| app.act_on_trigger(crate::trigger_form::TriggerAct::Open(id), cx));
            }
            step(t, 9 * (n % 4));
        }
        t.run(700);
        assert!(t.sees("trigger-card") && t.all("bot-modal-card").is_empty());
        t.keys("escape");
        t.run(700);
        assert!(t.sees("bot-modal-card") && t.all("trigger-card").is_empty());
    });
}

#[test]
fn what_is_deleted_goes_with_its_dialog_as_it_was() {
    e2e(two_sessions, |t| {
        Clock::start(t);
        let bot = add_bot(t, "Ann", "Answer in rhymes.");
        let id = add_trigger(t, &bot, |t| t.type_text("Morning"));
        close_editor(t);
        add_trigger(t, &bot, |t| t.type_text("Evening"));
        open_form(t, &id);
        t.click("trigger-run");
        t.bounds("trigger-run-0");
        t.run(500);
        poke_on(t, "trigger-delete");
        for _ in 0..3 {
            assert!(t.all("trigger-run-0").len() == 1, "its history is gone before it");
            step(t, 20);
        }
        assert_eq!(t.app(|app, _| app.triggers.list.len()), 1);
        assert!(!t.all("trigger-card").is_empty() && t.all(&format!("trigger-{id}")).is_empty());
        t.run(600);
        assert!(t.all("trigger-card").is_empty());

        close_editor(t);
        edit_bot(t, &bot);
        let left = t.app(|app, _| format!("trigger-on-{}", app.triggers.list[0].id));
        t.bounds(&left);
        poke_on(t, "bot-del-btn");
        assert!(t.app(|app, _| app.triggers.list.is_empty()), "it wasn't deleted");
        assert!(!t.all(&left).is_empty(), "its triggers are gone before it");
        t.run(600);
        assert!(t.all("bot-modal-card").is_empty());
    });
}

#[test]
fn the_sessions_of_a_bot_fade_out_while_the_rest_closes_up() {
    e2e(two_sessions, |t| {
        let bot = working_bot(t);
        let worker = t.core.add_child("t3", "claude", "gamma");
        t.until("the worker", |t| t.row(&worker).is_some());
        let row = t.row(&worker).unwrap();
        let fold = format!("sb-bot-exp-{bot}");
        for by in [fold, "sb-bots-toggle".to_string()] {
            t.run(700);
            let area = t.bounds(&row);
            let open = t.picture_of(area);
            poke_on(t, &by);
            // It moves by the real clock, so only that it is there can be told.
            assert!(!t.all(&row).is_empty(), "it is gone at once");
            assert!(!t.sees(&row), "it can still be clicked");
            t.run(700);
            assert!(t.all(&row).is_empty());
            assert!(difference(&open, &t.picture_of(area)) > 100);
            t.click(&by);
            t.until("it to come back", |t| t.sees(&row));
        }
    });
}

#[test]
fn the_find_bar_of_the_terminal_fades_out() {
    e2e(with_screen, |t| {
        show_terminal(t);
        print(t, "one two\r\n");
        t.click("ghostty-terminal-root");
        t.keys("cmd-f");
        t.type_text("one");
        t.run(500);
        assert_fades(t, "term-find-bar", |t| tap(t, "escape"));
        t.keys("cmd-f");
        assert_fades(t, "term-find-bar", |t| poke_on(t, "term-find-close"));
        t.keys("z");
        t.until("it in the program", |t| t.core.typed("t1").ends_with('z'));
    });
}

#[test]
fn the_side_chat_keeps_what_it_shows_until_it_is_shut() {
    e2e(two_sessions, |t| {
        t.open_session("t1");
        t.keys("cmd-alt-s");
        t.click("side-input");
        t.type_text("why");
        t.run(700);
        tap(t, "cmd-alt-s");
        step(t, 60);
        assert!(!t.all("side-input").is_empty(), "it is empty while it closes");
        tap(t, "x");
        assert_eq!(composer(t), "x");
        t.run(900);
        assert!(t.all("side-input").is_empty());
    });
}

#[test]
fn the_members_of_a_topic_fold_away_and_come_back() {
    e2e(one_session, |t| {
        start_topic(t, "Release plan", &["Claude"]);
        let width = |t: &mut E2e| f32::from(t.bounds("topic-send").left());
        assert_moves(t, "the topic", width, |t| poke_on(t, "topic-panel"));
        assert!(t.all("topic-delete").is_empty() || !t.sees("topic-delete"));
        assert_moves(t, "the topic", width, |t| poke_on(t, "topic-panel"));
        t.click("topic-input");
        t.type_text("@");
        assert_fades(t, "topic-mentions", |t| tap(t, "backspace"));
    });
}

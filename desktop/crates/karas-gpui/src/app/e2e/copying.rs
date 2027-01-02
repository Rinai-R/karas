use std::io::{BufRead, BufReader, Read, Write};

use karas_core::review::{Comment, Line, LineKind, Review};
use serde_json::{Value, json};

use super::topics::{member_says, one_session, start_topic};
use super::*;
use crate::ui::copy_button::{Copied, IS_STUCK};

const SHELL: &str = "pnpm bake --loaves 12";
const FORMULA: &str = "e^{i\\pi} + 1 = 0";
const DIFF: &str = "-const rise = 30;\n+const rise = 45;";
const SVG: &str = "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 200 40\"><rect width=\"200\" height=\"40\" fill=\"#3060c0\"/></svg>";

fn code(lang: &str, text: &str) -> String {
    format!("```{lang}\n{text}\n```\n\n")
}

fn says(text: String) -> impl Fn(&FakeCore) {
    move |core| {
        let address = core.add_session("omp", "work");
        core.reply(&address, &text);
    }
}

/// The buttons with this prefix, from the top.
fn buttons(t: &mut E2e, prefix: &str, count: usize) -> Vec<String> {
    t.until(prefix, |t| t.all(prefix).iter().filter(|id| t.sees(id)).count() == count);
    let mut all = t.all(prefix);
    all.sort_by_key(|id| t.find(id).map(|at| (f32::from(at.top()) * 10.0) as i32));
    all
}

/// Presses it without letting time pass.
#[track_caller]
fn press(t: &mut E2e, id: &str) {
    t.hover(id);
    t.press(MouseButton::Left, 1);
    t.release(MouseButton::Left, 1);
}

fn pass(t: &mut E2e, ms: u64) {
    t.cx.advance_clock(Duration::from_millis(ms));
    t.frame();
}

/// What can be read on the button, by its colour.
#[track_caller]
fn answer(t: &mut E2e, id: &str) -> Option<Copied> {
    let at = t.bounds(id);
    let picture = t.picture_of(at);
    let (yes, no) = t.app(|app, _| (app.theme.success, app.theme.danger));
    let shows = |color: gpui::Hsla| {
        let color = gpui::Rgba::from(color);
        let wanted = [color.r, color.g, color.b].map(|part| (part * 255.0) as u8);
        let near = |p: &&image::Rgba<u8>| p.0.iter().zip(wanted).all(|(a, b)| a.abs_diff(b) < 40);
        picture.pixels().filter(near).count() > 8
    };
    match (shows(yes), shows(no)) {
        (true, false) => Some(Copied::Yes),
        (false, true) => Some(Copied::No),
        (false, false) => None,
        both => panic!("{id} says {both:?}"),
    }
}

/// Presses it, and expects it to copy `text`, to say so without moving, and to go back.
#[track_caller]
fn copies(t: &mut E2e, id: &str, text: &str) {
    t.hover(id);
    let at = t.bounds(id);
    assert_eq!(answer(t, id), None, "{id} before");
    press(t, id);
    assert_eq!(t.clipboard(), text, "{id}");
    assert_eq!(answer(t, id), Some(Copied::Yes), "{id}");
    assert_eq!(t.bounds(id), at, "{id} moved");
    pass(t, 1500);
    assert_eq!(answer(t, id), Some(Copied::Yes), "{id} after 1.5 s");
    pass(t, 200);
    assert_eq!(answer(t, id), None, "{id} after 1.7 s");
    assert_eq!(t.bounds(id), at, "{id} moved back");
}

#[test]
fn each_kind_of_block_says_that_it_was_copied() {
    let blocks = [code("sh", SHELL), format!("$$\n{FORMULA}\n$$\n\n"), code("diff", DIFF), code("svg", SVG)];
    e2e(says(blocks.concat()), |t| {
        // A drawing is copied with the end of its last line.
        let svg = format!("{SVG}\n");
        for (prefix, text) in [("md", SHELL), ("math", FORMULA), ("diff", DIFF), ("diag", &svg)] {
            let id = buttons(t, &format!("{prefix}-copy-"), 1).remove(0);
            let zoom = (prefix == "diag").then(|| t.all("diag-zoom-").remove(0));
            let beside = zoom.as_ref().map(|zoom| t.bounds(zoom));
            press(t, &id);
            assert_eq!(zoom.map(|zoom| t.bounds(&zoom)), beside);
            pass(t, 1700);
            copies(t, &id, text);
        }
    });
}

#[test]
fn of_two_equal_blocks_only_the_pressed_one_answers_and_a_second_press_starts_anew() {
    e2e(says(code("sh", SHELL) + "And again:\n\n" + &code("sh", SHELL)), |t| {
        let [first, second] = &buttons(t, "md-copy-", 2)[..] else { unreachable!() };
        press(t, second);
        assert_eq!((answer(t, first), answer(t, second)), (None, Some(Copied::Yes)));
        pass(t, 1200);
        press(t, second);
        pass(t, 1200);
        assert_eq!(answer(t, second), Some(Copied::Yes), "the time didn't start anew");
        // What the clipboard has now is of the other.
        press(t, first);
        assert_eq!((answer(t, first), answer(t, second)), (Some(Copied::Yes), None));
        pass(t, 1200);
        assert_eq!(answer(t, first), Some(Copied::Yes), "the time of the other ended it");
        pass(t, 500);
        assert_eq!((answer(t, first), answer(t, second)), (None, None));
    });
}

#[test]
fn the_answer_outlasts_scrolling_and_what_is_still_being_said() {
    e2e(says(code("sh", SHELL) + &"A line.\n\n".repeat(60)), |t| {
        t.core.set("t1", "status", json!({ "state": "working" }));
        t.bounds("cmp-stop-btn");
        let feed = t.bounds("chat-feed-scroll").center();
        t.move_to(feed, None);
        for _ in 0..3 {
            t.wheel(4000.0);
        }
        let id = buttons(t, "md-copy-", 1).remove(0);
        press(t, &id);
        t.move_to(feed, None);
        t.wheel(-900.0);
        assert!(!t.sees(&id));
        t.wheel(900.0);
        assert_eq!(answer(t, &id), Some(Copied::Yes), "after scrolling");

        // The transcript is read when it is, which may be too late under load.
        for round in 0.. {
            pass(t, 1700);
            press(t, &id);
            let since = Instant::now();
            t.core.say("t1", &format!("Round {round}."));
            t.until("more", |t| {
                t.app(|app, _| format!("{:?}", app.feed.snapshot.items).contains(&format!("Round {round}.")))
            });
            if since.elapsed() < Duration::from_millis(1500) {
                assert_eq!(answer(t, &id), Some(Copied::Yes), "after more was said");
                break;
            }
            assert!(round < 5, "it takes too long to be read");
        }
    });
}

#[test]
fn a_message_says_that_it_was_copied_without_moving_its_other_actions() {
    e2e(says("Ready.".into()), |t| {
        let words = t.text_bounds("Ready.");
        t.move_to(words.center(), None);
        let id = buttons(t, "msg-copy-", 1).remove(0);
        let quote = id.replace("copy", "quote");
        t.hover(&id);
        let beside = t.bounds(&quote);
        let time = id.replace("copy", "time");
        let (at, when) = (t.bounds(&id), t.bounds(&time));
        press(t, &id);
        assert_eq!([&quote, &id, &time].map(|id| t.bounds(id)), [beside, at, when]);
        let word = id.replace("copy", "copied");
        assert!(t.bounds(&word).left() >= when.right(), "the word isn't last");
        t.shot("message");
        pass(t, 1700);
        assert!(!t.sees(&word));
        copies(t, &id, "Ready.");
    });
}

#[test]
fn nothing_is_said_to_be_copied_that_the_clipboard_did_not_take() {
    e2e(says(code("sh", SHELL)), |t| {
        let id = buttons(t, "md-copy-", 1).remove(0);
        t.window(|_, cx| cx.write_to_clipboard(gpui::ClipboardItem::new_string("before".into())));
        IS_STUCK.set(true);
        let at = t.bounds(&id);
        press(t, &id);
        assert_eq!((answer(t, &id), t.clipboard().as_str()), (Some(Copied::No), "before"));
        assert_eq!(t.bounds(&id), at);
        t.shot("failed");
        pass(t, 1700);
        assert_eq!(answer(t, &id), None);
        IS_STUCK.set(false);
        copies(t, &id, SHELL);
    });
}

#[test]
fn the_side_chat_answers_for_itself() {
    e2e(says("Something to ask about.\n\n".to_string() + &code("sh", SHELL)), |t| {
        let words = t.text_bounds("Something");
        t.drag(point(words.left() + px(1.0), words.center().y), point(words.right(), words.center().y));
        t.click("sel-side-chat");
        t.click("side-input");
        t.type_text("explain");
        t.keys("enter");
        t.until("the side chat", |t| t.core.calls("terminal.run").len() == 1);
        let main = buttons(t, "md-copy-", 1).remove(0);
        t.core.reply("t2", &code("sh", SHELL));
        t.until("its answer", |t| t.all("md-copy-").len() == 2);
        t.run(400);
        let side = t.all("md-copy-").into_iter().find(|id| *id != main).unwrap();
        press(t, &side);
        assert_eq!((answer(t, &main), answer(t, &side)), (None, Some(Copied::Yes)));
        pass(t, 1700);
        copies(t, &side, SHELL);
    });
}

#[test]
fn code_in_a_review_says_that_it_was_copied() {
    e2e(says("Done.".into()), |t| {
        t.until_text("Done.");
        let line = Line { kind: LineKind::Added, number: Some(3), text: "const rise = 45;".into() };
        let comment = Comment {
            hole: None,
            file: "oven.ts".into(),
            lines: vec![line],
            is_outdated: false,
            text: code("ts", "const rise = 60;"),
        };
        let opinion = code("sh", SHELL);
        let review = Review { id: "a1".into(), opinion, comments: vec![comment], ..Review::default() };
        let content = json!([{ "type": "text", "text": review.message() }]);
        t.core.record("t1", json!({ "role": "user", "content": content }));
        t.bounds("review-card-a1");
        t.run(400);
        if t.all("md-copy-").len() < 2 {
            t.click("review-card-a1");
        }
        let ids = buttons(t, "md-copy-", 2);
        copies(t, &ids[0], SHELL);
        copies(t, &ids[1], "const rise = 60;");
    });
}

#[test]
fn code_in_a_topic_says_that_it_was_copied() {
    e2e(one_session, |t| {
        start_topic(t, "Bread", &[]);
        member_says(t, "Bea", &(code("sh", SHELL) + &format!("$$\n{FORMULA}\n$$")), false);
        let id = buttons(t, "md-copy-", 1).remove(0);
        copies(t, &id, SHELL);
        let id = buttons(t, "math-copy-", 1).remove(0);
        copies(t, &id, FORMULA);
    });
}

#[test]
fn what_was_not_sent_says_that_it_was_copied() {
    e2e(says("Ready.".into()), |t| {
        t.until_text("Ready.");
        t.click("composer-input");
        t.type_text("And the rye?");
        t.core.exit("t1", 1);
        t.bounds("ended-copy-unsent");
        t.run(700);
        copies(t, "ended-copy-unsent", "And the rye?");
    });
}

/// A relay on this computer that offers to pair, and no more. Returns its address.
fn relay() -> String {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut asked = BufReader::new(stream.try_clone().unwrap());
            let head: Vec<_> = asked.by_ref().lines().map_while(Result::ok).take_while(|l| !l.is_empty()).collect();
            let length = head.iter().find_map(|line| {
                line.to_ascii_lowercase().strip_prefix("content-length:")?.trim().parse().ok()
            });
            let mut body = vec![0; length.unwrap_or(0)];
            asked.read_exact(&mut body).unwrap();
            let is_offer = head[0].contains("/device-pairing/sessions ");
            let answer = if is_offer {
                let mut host = serde_json::from_slice::<Value>(&body).unwrap()["device"].take();
                host["role"] = json!("host");
                let expires = chrono::Utc::now().timestamp_millis() + 200_000;
                let key = "A".repeat(43);
                json!({ "v": 1, "sessionId": uuid::Uuid::nil(), "host": host, "scanSecret": key, "serverPublicKey": key, "expiresAt": expires })
            } else {
                json!({})
            };
            let (status, answer) = (if is_offer { "200 OK" } else { "404 Not Found" }, answer.to_string());
            let length = answer.len();
            write!(stream, "HTTP/1.1 {status}\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n{answer}").unwrap();
        }
    });
    address
}

#[test]
fn the_code_for_a_phone_says_that_it_was_copied() {
    e2e(|_| {}, |t| {
        t.keys("cmd-,");
        t.click("set-nav-remote");
        t.bounds("remote-offer");
        t.run(400);
        t.click("remote-change-relay");
        t.click("remote-relay");
        t.keys("cmd-a");
        t.type_text(&relay());
        t.click("remote-relay-save");
        t.run(400);
        t.click("remote-offer");
        t.bounds("remote-copy-code");
        t.run(400);
        let code = t.app(|app, _| match &app.remote.pairing {
            crate::app::remote::Pairing::Offered(offered) => offered.code(),
            _ => panic!("no offer"),
        });
        let cancel = t.bounds("remote-cancel");
        press(t, "remote-copy-code");
        assert_eq!(t.bounds("remote-cancel"), cancel);
        t.shot("copied");
        pass(t, 1700);
        copies(t, "remote-copy-code", &code);
    });
}

use karas_core::review::Review;
use serde_json::json;

use super::*;

const SVG: &str = "Here:\n\n```svg\n<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 200 80\"><rect width=\"200\" height=\"80\" fill=\"#e02020\"/><circle cx=\"60\" cy=\"40\" r=\"30\" fill=\"#20c040\"/></svg>\n```\n";
const MERMAID: &str = "```mermaid\nflowchart LR\n  A[Start] --> B[End]\n```\n";

/// Starts with one session in which the agent said this.
fn saying(text: &'static str) -> impl Fn(&FakeCore) {
    move |core| {
        let address = core.add_session("omp", "work");
        core.reply(&address, text);
    }
}

fn only(t: &mut E2e, prefix: &str) -> String {
    t.until(prefix, |t| !t.all(prefix).is_empty());
    t.all(prefix).remove(0)
}

#[test]
fn drawings_show_and_leave_nothing_behind_when_closed() {
    e2e(
        |core| {
            let address = core.add_session("omp", "work");
            core.reply(&address, &format!("{SVG}\n{MERMAID}"));
            core.long_ago(&address);
        },
        |t| {
            t.until("both drawings", |t| t.all("diag-body-").len() == 2);
            // The composer has the keyboard until something else is clicked.
            let words = t.text_bounds("Here:");
            t.click_at(words.center());
            t.move_to(point(px(700.0), px(5.0)), None);
            t.run(500);
            for body in t.all("diag-body-") {
                let bounds = t.bounds(&body);
                assert!(colours(&t.picture_of(bounds)) > 4, "{body} is empty");
                let before = t.picture();
                t.click(&body);
                t.bounds("viewer");
                t.run(400);
                assert!(difference(&before, &t.picture()) > 100_000);
                t.shot(&format!("open-{}", body.trim_start_matches("diag-body-")));
                t.click("viewer-close");
                t.until("the viewer to go", |t| !t.sees("viewer"));
                t.move_to(point(px(700.0), px(5.0)), None);
                t.run(500);
                // No frame, shade or ring stays.
                let after = t.picture();
                t.shot("closed");
                assert_same(&before, &after, &body);
            }
        },
    );
}

#[test]
fn a_diagram_shows_its_source_until_it_is_whole_and_when_it_is_wrong() {
    e2e(saying("```mermaid\nflowchart LR\n  A[Start] --> B[Mid"), |t| {
        t.until_text("B[Mid");
        t.run(1000);
        assert!(t.all("diag-body-").is_empty());
        t.core.reply("t1", "```mermaid\nflowchart LR\n  A[Start] --> B[Middle]\n```\n");
        t.until("the drawing", |t| t.all("diag-body-").len() == 1);
        t.core.reply("t1", "```mermaid\nflowchart LR\n  C[Not closed --> D\n```\n");
        t.until_text("C[Not closed --> D");
        t.run(1500);
        assert_eq!(t.all("diag-body-").len(), 1);
    });
}

#[test]
fn a_picture_opens_and_closes_with_escape_or_a_click_beside_it() {
    e2e(
        |core| {
            let address = core.add_session("omp", "work");
            let cwd = core.terminal(&address)["cwd"].as_str().unwrap().to_string();
            let red = image::RgbaImage::from_pixel(300, 200, image::Rgba([230, 30, 30, 255]));
            red.save(format!("{cwd}/red.png")).unwrap();
            core.reply(&address, "Look: ![red](red.png)");
        },
        |t| {
            let picture = only(t, "md-img-");
            t.run(300);
            let bounds = t.bounds(&picture);
            let inside = Bounds::centered_at(bounds.center(), size(px(20.0), px(20.0)));
            let red = t.picture_of(inside);
            assert!(red.pixels().all(|p| p[0] > 180 && p[1] < 90), "{:?}", red.get_pixel(5, 5));
            t.click(&picture);
            t.bounds("viewer");
            t.keys("escape");
            t.until("the viewer to go", |t| !t.sees("viewer"));
            t.click(&picture);
            t.bounds("viewer");
            t.click_at(point(px(30.0), px(870.0)));
            t.until("the viewer to go", |t| !t.sees("viewer"));
        },
    );
}

#[test]
fn formulas_are_drawn_and_a_broken_one_shows_its_source() {
    e2e(
        saying("Energy is $E = mc^2$ here.\n\n$$\\int_0^1 x^2 \\, dx = \\frac{1}{3}$$\n\nAnd $\\frac{1}{$ is broken.\n\n$$\\undefined{x$$\n\nAfter."),
        |t| {
            t.until_text("After.");
            let bounds = t.text_bounds("\\int_0");
            assert!(colours(&t.picture_of(bounds)) > 3);
            assert!(t.text().contains("is broken."));
        },
    );
}

#[test]
fn messages_from_the_terminal_come_without_their_wrapping() {
    e2e(
        |core| {
            let address = core.add_session("omp", "work");
            let said = |text: &str| {
                let content = json!([{ "type": "text", "text": text }]);
                core.record(&address, json!({ "role": "user", "content": content }));
            };
            said("<system-reminder>\nToday: 2026-12-28\n</system-reminder>你好，继续");
            said("<hc from=\"t9\">Please review my change.</hc>");
            core.reply(&address, "好的。");
        },
        |t| {
            t.until_text("好的。");
            let text = t.text();
            assert!(text.contains("你好，继续") && text.contains("Please review my change."));
            for noise in ["system-reminder", "2026-12-28", "<hc", "</hc>", "\u{fffd}"] {
                assert!(!text.contains(noise), "{noise} in {text}");
            }
        },
    );
}

#[test]
fn a_selection_spans_paragraphs_and_can_be_copied_quoted_and_asked_about() {
    e2e(saying("The first paragraph.\n\nThe second one.\n\n- a point\n- another point\n"), |t| {
        let (first, last) = (t.text_bounds("The first"), t.text_bounds("another point"));
        let select = |t: &mut E2e| {
            t.drag(
                point(first.left() + px(1.0), first.center().y),
                point(last.right() + px(30.0), last.center().y),
            );
            t.bounds("selection-bar");
            t.run(300);
        };
        select(t);
        t.keys("cmd-c");
        let copied = t.clipboard();
        for part in ["The first paragraph.", "The second one.", "a point", "another point"] {
            assert!(copied.contains(part), "{copied}");
        }

        t.click("sel-quote");
        t.type_text("why?");
        let written = t.app(|app, cx| app.composer_input.read(cx).text().to_string());
        assert!(written.starts_with("> The first paragraph.") && written.ends_with("why?"), "{written}");

        select(t);
        t.click("sel-side-chat");
        t.click("side-input");
        t.type_text("explain");
        t.keys("enter");
        t.until("the side chat", |t| t.core.calls("terminal.run").len() == 1);
        let run = t.core.calls("terminal.run").remove(0);
        assert_eq!(run["labels"]["karas.side_of"], "t1");
        let asked = run["argv"].as_array().unwrap().last().unwrap().as_str().unwrap().to_string();
        assert!(asked.contains("> The second one.") && asked.ends_with("explain"), "{asked}");
        t.core.reply("t2", "Since it is so.");
        t.until_text("Since it is so.");
        // It stays beside its session, not in the list.
        assert!(t.row("t2").is_none() && t.is_open("t1"));
    });
}

#[test]
fn messages_and_code_can_be_copied() {
    e2e(saying("Run this:\n\n```sh\ncargo test\n```\n"), |t| {
        let copy = only(t, "md-copy-");
        t.click(&copy);
        assert_eq!(t.clipboard().trim(), "cargo test");
        let text = t.text_bounds("Run this:");
        t.move_to(text.center(), None);
        let copy = only(t, "msg-copy-");
        t.click(&copy);
        assert!(t.clipboard().starts_with("Run this:\n\n```sh"));
    });
}

#[test]
fn the_actions_of_an_answer_are_not_covered_by_what_was_sent_after_it() {
    const ANSWER: &str = "It rises for forty-five minutes at twenty-seven degrees, and in a cold kitchen for about twice as long as that, so look at it now and then.";
    let step = |core: &FakeCore, id: &str| {
        let call = json!({ "type": "toolCall", "id": id, "name": "bash", "arguments": { "command": "bake" } });
        core.record("t1", json!({ "role": "assistant", "content": [call] }));
        let content = json!([{ "type": "text", "text": "ok" }]);
        core.record("t1", json!({ "role": "toolResult", "toolCallId": id, "content": content }));
    };
    let sent = |core: &FakeCore, text: &str| {
        core.record("t1", json!({ "role": "user", "content": [{ "type": "text", "text": text }] }));
    };
    let review = Review { id: "a1".into(), opinion: "Too long.".into(), ..Review::default() };
    let before = |core: &FakeCore| {
        core.add_session("omp", "work");
        core.say("t1", ANSWER);
        sent(core, "Yes");
        step(core, "a");
        core.say("t1", "First.");
        sent(core, &review.message());
        step(core, "b");
        core.say("t1", "Second.");
        step(core, "c");
        core.reply("t1", "The end.");
    };
    e2e(before, |t| {
        t.until_text("The end.");
        for size in [13, 24] {
            if size == 24 {
                t.keys("cmd-= cmd-= cmd-= cmd-= cmd-= cmd-= cmd-= cmd-= cmd-= cmd-= cmd-=");
            }
            t.run(600);
            // The bubble is this much larger than its text.
            let bubble = t.text_bounds("Yes").top() - px(10.0);
            let card = t.bounds("review-card-a1").top();
            for (answer, next) in [(ANSWER, bubble), ("First.", card)] {
                let said = t.text_bounds(answer);
                t.move_to(said.center(), None);
                t.run(200);
                let bars = t.all("msg-bar-").into_iter().filter_map(|id| t.find(&id));
                let bar = bars.filter(|bar| bar.top() > said.center().y);
                let bar = bar.min_by(|a, b| a.top().partial_cmp(&b.top()).unwrap()).unwrap();
                assert!(bar.top() >= said.bottom() && bar.bottom() <= next, "{size}: {bar:?}, {next:?} is next");
            }
            t.shot(&format!("at-{size}"));
            // Steps stay close to the answer they belong to.
            let said = t.text_bounds("Second.").bottom();
            let rows = t.all("").into_iter().filter(|id| id.contains("-row-"));
            let tops = rows.filter_map(|id| t.find(&id)).map(|row| row.top() - said);
            let gap = tops.filter(|gap| *gap > px(0.0)).min_by(|a, b| a.partial_cmp(b).unwrap()).unwrap();
            assert!(gap < px(20.0), "{size}: {gap:?}");
        }
    });
}

/// Where the parts of the actions of the message with this number are, with the pointer on `text`.
#[track_caller]
fn actions<const N: usize>(t: &mut E2e, n: usize, text: &str, kinds: [&str; N]) -> [Bounds<Pixels>; N] {
    let said = t.text_bounds(text);
    t.move_to(point(said.left() + px(8.0), said.center().y), None);
    t.run(200);
    kinds.map(|kind| t.bounds(&format!("msg-{kind}-r{n}")))
}

fn shows(t: &mut E2e, area: Bounds<Pixels>) -> bool {
    colours(&t.picture_of(area)) > 2
}

#[test]
fn the_actions_of_an_answer_are_below_where_its_text_begins_and_those_of_the_user_at_the_right() {
    let review = Review { id: "a1".into(), opinion: "Too long.".into(), ..Review::default() };
    let before = |core: &FakeCore| {
        core.add_session("omp", "work");
        let sent = |text: &str| {
            core.record("t1", json!({ "role": "user", "content": [{ "type": "text", "text": text }] }));
        };
        sent("Yes please");
        core.say("t1", "A plain answer.");
        sent(&review.message());
        core.say("t1", "With a table:\n\n| a | b |\n|---|---|\n| one | two |");
        sent(r#"OpenUI {"type":"openui.submit","messageId":"m","blockLine":0,"form":"f","label":"Order","values":{"loaves":"12"}}"#);
        core.reply("t1", "With code:\n\n```sh\nbake\n```");
    };
    e2e(before, |t| {
        t.until_text("With code:");
        t.run(400);
        for width in [1680.0, 900.0] {
            t.resize(width, 1000.0);
            let column = t.bounds("composer-card");
            for (n, answer, last) in [(2, "A plain answer.", "A plain answer."), (4, "With a table:", "two"), (6, "With code:", "bake")] {
                let (text, end) = (t.text_bounds(answer), t.text_bounds(last).bottom());
                let [quote, copy, time] = actions(t, n, answer, ["quote", "copy", "time"]);
                // The button has a ground around its icon.
                assert_eq!(quote.left() + px(4.0), text.left(), "at {width}: {answer}");
                assert!(quote.right() < copy.left() && copy.right() < time.left(), "at {width}: {quote:?} {copy:?} {time:?}");
                assert!(time.right() < column.right() && quote.top() >= end, "at {width}: {answer}: {quote:?}, {time:?}");
                // They stay on the way there, also right between the two.
                let from = point(text.left() + px(8.0), text.center().y);
                let between = point(copy.center().x, quote.top() - px(1.0));
                t.move_to(from, None);
                for at in [between, copy.center()] {
                    t.move_to(at, None);
                    assert!(shows(t, time), "{answer} at {width}: no time with the pointer at {at:?}");
                }
            }
            let right = column.right();
            // What a form sent can't be selected, so its text isn't found.
            let bars = t.all("msg-bar-").into_iter().filter_map(|id| t.find(&id));
            let at_right = bars.filter(|bar| (bar.right() - right).abs() <= px(4.0) && bar.left() > column.center().x);
            assert_eq!(at_right.count(), 3, "{width}: the message, the review and the form");
            for n in [1, 3, 5] {
                let parts = ["time", "quote", "copy"].map(|kind| t.bounds(&format!("msg-{kind}-r{n}")));
                assert!(parts.is_sorted_by(|a, b| a.right() < b.left()), "at {width}: {parts:?}");
            }
            t.shot(&format!("at-{width}"));
        }
    });
}

#[test]
fn the_actions_of_an_answer_are_above_what_the_agent_is_at() {
    e2e(saying("It rises."), |t| {
        for bigger in [false, true] {
            if bigger {
                t.keys("cmd-= cmd-= cmd-= cmd-= cmd-= cmd-= cmd-= cmd-=");
            }
            t.core.set("t1", "status", json!({ "state": "working" }));
            t.bounds("chat-working-line");
            t.run(300);
            let [bar] = actions(t, 1, "It rises.", ["bar"]);
            let (text, line) = (t.text_bounds("It rises."), t.bounds("chat-working-line"));
            assert!(bar.top() >= text.bottom() && bar.bottom() <= line.top(), "{bar:?}, {line:?}");
            t.shot(if bigger { "large" } else { "small" });
        }
    });
}

#[test]
fn attachments_are_uploaded_removed_and_sent() {
    e2e(saying("Ready."), |t| {
        t.click("cmp-attach-btn");
        t.run(200);
        let files = ["notes.txt", "plan.txt"].map(|name| t.home.join(name));
        for file in &files {
            std::fs::write(file, "text").unwrap();
        }
        t.app(|app, cx| app.attach_files(files.to_vec(), cx));
        t.until("both files", |t| t.all("att-chip-").len() == 2);
        t.click("att-rm-0");
        t.until("one file", |t| t.all("att-chip-").len() == 1);
        t.send("Read it.");
        t.until("the message", |t| t.core.calls("terminal.send").len() == 1);
        let sent = t.core.calls("terminal.send")[0]["text"].as_str().unwrap().to_string();
        assert!(sent.contains("Read it.") && sent.contains("/uploads/plan.txt"), "{sent}");
        assert!(!sent.contains("notes.txt") && t.all("att-chip-").is_empty());
    });
}

fn long(core: &FakeCore) {
    let address = core.add_session("omp", "work");
    for n in 0..40 {
        core.say(&address, &format!("Line number {n}."));
    }
    core.reply(&address, "The end.");
}

/// Draws frame after frame, in each of which the text has to be where it was.
#[track_caller]
fn stays(t: &mut E2e, text: &str, at: Bounds<Pixels>) {
    for frame in 0..40 {
        t.run(16);
        assert_eq!(t.text_bounds(text), at, "it moves in frame {frame}");
    }
}

/// Between the text and what is below the feed, all of the line shows.
#[track_caller]
fn line_is_below(t: &mut E2e, text: &str) {
    let (line, text) = (t.bounds("chat-working-line"), t.text_bounds(text));
    let feed = t.app(|app, _| app.chat_scroll_handle.bounds());
    assert!(line.top() >= text.bottom(), "{line:?} covers {text:?}");
    assert!(line.size.height > px(20.0) && line.bottom() < feed.bottom(), "{line:?} in {feed:?}");
    assert!(t.below().abs() < 1.0, "the end is {} away", t.below());
}

#[test]
fn work_shows_below_the_last_message_and_moves_nothing() {
    e2e(long, |t| {
        t.until_text("The end.");
        t.run(400);
        let (input, send) = (t.bounds("composer-input"), t.bounds("cmp-send-btn"));
        let end = t.text_bounds("The end.");

        t.core.set("t1", "status", json!({ "state": "working" }));
        stays(t, "The end.", end);
        line_is_below(t, "The end.");
        assert_eq!(t.bounds("chat-working-line").left(), end.left());
        assert!(t.sees("chat-working-label") && t.sees("chat-working-clock"));
        t.shot("working");
        t.click("composer-input");
        t.type_text("next");
        assert_eq!((t.bounds("composer-input"), t.bounds("cmp-send-btn")), (input, send));
        assert!(t.bounds("cmp-stop-btn").right() <= send.left());

        t.core.set("t1", "status", json!({ "state": "done" }));
        stays(t, "The end.", end);
        assert!(!t.sees("chat-working-line") && !t.sees("cmp-stop-btn"));

        // Whoever reads further up stays there.
        t.move_to(end.center(), None);
        t.wheel(400.0);
        t.bounds("chat-jump-latest-btn");
        t.run(300);
        let read = t.text_bounds("Line number 30.");
        t.core.set("t1", "status", json!({ "state": "working" }));
        stays(t, "Line number 30.", read);
        assert!(t.sees("cmp-stop-btn") && !t.sees("chat-working-line"));
        t.core.set("t1", "status", json!({ "state": "done" }));
        stays(t, "Line number 30.", read);
        t.core.set("t1", "status", json!({ "state": "working" }));
        t.click("chat-jump-latest-btn");
        t.until("the end", |t| t.below().abs() < 1.0);
        t.run(300);
        line_is_below(t, "The end.");

        t.click("hdr-mode-split");
        t.run(900);
        line_is_below(t, "The end.");
        t.shot("split");
    });
}

#[test]
fn work_shows_above_waiting_messages_and_not_beside_a_question() {
    e2e(long, |t| {
        t.until_text("The end.");
        t.core.set("t1", "status", json!({ "state": "working" }));
        t.bounds("chat-working-line");
        for text in ["one", "two"] {
            t.send(text);
        }
        t.until("both to wait", |t| t.all("queued-prompt-").len() == 2);
        t.run(700);
        line_is_below(t, "The end.");
        t.shot("queued");
        t.click("queued-edit-0");
        t.run(300);
        line_is_below(t, "The end.");
        let (line, editing) = (t.bounds("chat-working-line"), t.bounds("queued-editing"));
        assert!(line.bottom() <= t.bounds("composer-prompt-queue-strip").top());
        assert!(editing.bottom() <= t.bounds("composer-input").top());
        t.click("queued-cancel-0");

        t.core.set("t1", "screen", json!("Do you want to proceed?\n❯ 1. Yes\n  2. No\n\nEsc to cancel"));
        t.core.set("t1", "status", json!({ "state": "blocked", "kind": "question" }));
        t.bounds("prompt-opt-1");
        t.run(700);
        assert!(!t.sees("chat-working-line"));
        let feed = t.app(|app, _| app.chat_scroll_handle.bounds());
        assert!(t.text_bounds("The end.").bottom() < feed.bottom() && t.below().abs() < 1.0);
        t.shot("asks");
    });
}

#[test]
fn work_shows_as_soon_as_a_message_is_sent() {
    let new = |core: &FakeCore| {
        core.add_session("omp", "work");
        // It takes the message, but never says that it works on it.
        core.never_reports("t1");
    };
    e2e(new, |t| {
        t.open_session("t1");
        t.run(300);
        assert!(!t.sees("chat-working-line"));
        t.send("Go on.");
        line_is_below(t, "Go on.");
        t.shot("sent");
        t.until("it to be given up", |t| !t.sees("chat-working-line"));
    });
}

#[test]
fn the_model_list_scrolls_alone_and_switches_the_model() {
    let long = |core: &FakeCore| {
        let address = core.add_session("omp", "work");
        for n in 0..40 {
            core.say(&address, &format!("Line number {n}."));
        }
        core.reply(&address, "The end.");
    };
    e2e(long, |t| {
        t.until_text("The end.");
        t.run(400);
        t.click("cmp-model-btn");
        t.bounds("composer-model-popover");
        let end = t.text_bounds("The end.");
        t.hover("composer-model-popover");
        t.wheel(160.0);
        t.wheel(-160.0);
        t.run(300);
        assert_eq!(t.text_bounds("The end."), end);

        t.click("mdl-opt-1");
        t.until("the switch", |t| t.core.calls("terminal.send").len() == 1);
        assert_eq!(t.core.calls("terminal.send")[0]["text"], "/switch fake/small");
        t.until("the list to go", |t| !t.sees("composer-model-popover"));
        // How full the context is.
        assert!(t.sees("cmp-ctx-meta"));
        let shown = t.app(|app, _| app.feed.snapshot.settings.context_window);
        assert_eq!(shown, 200_000);
        // Away from the list, the wheel moves the conversation.
        t.move_to(end.center(), None);
        t.wheel(400.0);
        t.run(300);
        t.until("the conversation to move", |t| t.sees("chat-jump-latest-btn"));
    });
}

#[test]
fn a_form_is_filled_in_and_answered_once() {
    e2e(
        saying("```openui\nname = Input(\"name\", \"Your name\", true)\nkind = Select(\"kind\", \"Kind\", [\"Bug\", \"Idea\"])\nform = Form(\"report\", [name, kind], \"Send it\")\nroot = Card(\"Report\", [form])\n```\n"),
        |t| {
            t.click("oui-field-name");
            t.type_text("Rin");
            let ideas = only(t, "oui-opt-");
            t.click(&format!("{}-1", ideas.strip_suffix("-0").unwrap()));
            let submit = only(t, "oui-btn-");
            t.click(&submit);
            t.until("the answer", |t| t.core.calls("terminal.send").len() == 1);
            let sent = t.core.calls("terminal.send")[0]["text"].as_str().unwrap().to_string();
            let sent: serde_json::Value =
                serde_json::from_str(sent.strip_prefix("OpenUI ").unwrap()).unwrap();
            assert_eq!(sent["values"], json!({ "name": "Rin", "kind": "Idea" }));
            t.run(500);
            if t.sees(&submit) {
                t.click(&submit);
            }
            t.run(300);
            assert_eq!(t.core.calls("terminal.send").len(), 1);
            assert!(!t.text().contains("openui.submit"));
        },
    );
}

#[test]
fn the_tasks_take_a_line_while_there_are_some_and_none_once_they_are_done() {
    e2e(saying("Ready."), |t| {
        t.core.record("t1", json!({ "role": "assistant", "content": [
            { "type": "toolCall", "id": "q", "name": "todo", "arguments": { "op": "init", "items": ["Look", "Write"] } }
        ] }));
        let tasks = |t: &mut E2e, last: &str| {
            t.core.record("t1", json!({ "role": "toolResult", "toolCallId": "q", "content": [],
                "details": { "phases": [{ "name": "Work", "tasks": [
                    { "content": "Look", "status": "completed" }, { "content": "Write", "status": last }
                ] }] } }));
        };
        tasks(t, "in_progress");
        t.click("todo-line");
        t.bounds("todo-list");
        t.run(500);
        t.shot("unfolded");
        t.click("todo-line");
        t.until("the list to fold", |t| !t.sees("todo-list"));
        assert!(!t.sees("todo-mark"));

        tasks(t, "completed");
        t.until("the line to go", |t| !t.sees("todo-line"));
        t.run(300);
        t.shot("done");
        t.click("todo-mark");
        t.bounds("todo-list");
        t.run(500);
        t.click("todo-mark");
        t.until("the list to fold", |t| !t.sees("todo-list"));
    });
}

#[test]
fn a_picture_goes_to_omp_as_a_paste_of_its_own_before_the_message() {
    e2e(saying("Ready."), |t| {
        let files = ["it's a.png", "plan.txt"].map(|name| t.home.join(name));
        for file in &files {
            std::fs::write(file, "data").unwrap();
        }
        t.app(|app, cx| app.attach_files(files.to_vec(), cx));
        t.until("both files", |t| t.all("att-chip-").len() == 2);
        t.send("Look.");
        t.until("the message", |t| t.core.calls("terminal.send").len() == 1);
        // Typed input would count as a draft, which the message then waits for.
        assert_eq!(t.core.typed("t1"), "");
        assert_eq!(t.core.pasted("t1"), "\x1b[200~'/uploads/it'\\''s a.png'\x1b[201~");
        assert_eq!(t.core.calls("terminal.send")[0]["text"], "@/uploads/plan.txt\nLook.");
        // A picture alone is sent too.
        t.app(|app, cx| app.attach_files(vec![files[0].clone()], cx));
        t.until("the picture", |t| t.all("att-chip-").len() == 1);
        t.core.set("t1", "status", json!({ "state": "idle" }));
        t.run(1200);
        t.click("cmp-send-btn");
        t.until("the picture to go", |t| t.core.calls("terminal.send").len() == 2);
        assert_eq!(t.core.calls("terminal.send")[1]["text"], " ");
        assert_eq!(t.core.pasted("t1").matches("s a.png").count(), 2);
    });
}

#[test]
fn a_question_of_the_agent_is_answered_from_the_conversation() {
    e2e(saying("Ready."), |t| {
        t.core.set("t1", "screen", json!("Do you want to proceed?\n❯ 1. Yes\n  2. No\n\nEsc to cancel"));
        t.core.set("t1", "status", json!({ "state": "blocked", "kind": "question" }));
        t.click("prompt-opt-1");
        t.until("the answer", |t| !t.core.calls("terminal.keys").is_empty());
        t.run(400);
        let pressed: Vec<_> = t.core.calls("terminal.keys").iter().map(|c| c["keys"].clone()).collect();
        assert!(json!(pressed).to_string().contains("2") || json!(pressed).to_string().contains("down"));
        t.core.set("t1", "status", json!({ "state": "idle" }));
        t.until("the question to go", |t| !t.sees("prompt-opt-1"));
    });
}

#[test]
fn the_panel_shows_what_changed_and_the_files() {
    let repo = |core: &FakeCore| {
        let address = core.add_session("omp", "work");
        core.reply(&address, "Ready.");
        let cwd = core.terminal(&address)["cwd"].as_str().unwrap().to_string();
        let git = |args: &[&str]| {
            let user = ["-c", "user.name=t", "-c", "user.email=t@t"];
            let done = std::process::Command::new("git").arg("-C").arg(&cwd).args(user).args(args).status();
            assert!(done.unwrap().success());
        };
        std::fs::write(format!("{cwd}/plan.txt"), "one\ntwo\n").unwrap();
        git(&["init", "-q"]);
        git(&["add", "."]);
        git(&["commit", "-q", "-m", "first"]);
        std::fs::write(format!("{cwd}/plan.txt"), "one\nthree\nfour\n").unwrap();
    };
    e2e(repo, |t| {
        t.until_text("Ready.");
        let toggle = t.bounds("hdr-insp-toggle");
        t.click("hdr-insp-toggle");
        t.run(700);
        t.shot("beside");
        // The panel is a card of its own, and the button that folds it stays under the mouse.
        let gap = t.bounds("insp-resize-handle").left() - t.bounds("chat-feed-scroll").right();
        assert!(gap >= px(8.0), "{gap:?}");
        assert_eq!(t.bounds("hdr-insp-toggle"), toggle);
        assert!(t.bounds("hdr-mode-term").right() < t.bounds("insp-tab-changes").left());
        t.click("insp-tab-changes");
        let change = only(t, "chg-");
        assert!(change.ends_with("plan.txt"), "{change}");
        t.run(300);
        let row = t.bounds(&change);
        let under = Bounds::new(point(row.left(), row.bottom()), size(row.size.width, px(70.0)));
        let folded = t.picture_of(under);
        t.click(&change);
        t.run(500);
        assert!(difference(&folded, &t.picture_of(under)) > 500, "nothing unfolds");
        t.shot("diff");

        // Lines are picked by their numbers, and all that is written about them goes at once, in the file's order.
        super::diff::comment(t, "plan.txt", "two", "four", "Why both?");
        super::diff::comment(t, "plan.txt", "one", "one", "Keep it.");
        assert!(t.core.calls("terminal.send").is_empty());
        super::diff::submit(t);
        t.until("the comments", |t| t.core.calls("terminal.send").len() == 1);
        let sent = t.core.calls("terminal.send")[0]["text"].as_str().unwrap().to_string();
        let review = karas_core::review::Review::read(&sent).expect("a review");
        assert!(review.plain().ends_with(
            "\n\nplan.txt:1\n> one\n\nKeep it.\n\nplan.txt:2-3\n> -two\n> +three\n> +four\n\nWhy both?"
        ), "{sent}");
        t.click("insp-tab-files");
        t.until("the file", |t| t.all("ws-").iter().any(|id| id.ends_with("plan.txt") && t.sees(id)));
        t.click("hdr-insp-toggle");
        t.until("the panel to go", |t| !t.sees("insp-tab-files"));
        t.run(700);
        assert!(t.bounds("hdr-mode-term").right() < toggle.left());
    });
}

/// A long piece of code takes longer to colour than a frame may.
#[test]
fn long_code_shows_at_once_and_is_coloured_where_it_stands() {
    let sent = |core: &FakeCore| {
        let line = "export const stop: string = 'harbour' // by bus\n";
        core.reply(&core.add_session("omp", "work"), &format!("```ts\n{}```\n\nDone.", line.repeat(300)));
    };
    e2e(sent, |t| {
        t.open_session("t1");
        t.until("its code", |t| t.text().contains("Done.") && t.below() < 1.0);
        let done = t.text_bounds("Done.");
        let end = Bounds::new(point(done.left(), done.top() - px(150.0)), size(px(400.0), px(120.0)));
        let plain = t.picture_of(end);
        assert!(!has_color(&plain), "it is coloured before it shows");
        t.shot("plain");
        t.until("its colours", |t| has_color(&t.picture_of(end)));
        t.shot("coloured");
        assert_eq!(t.text_bounds("Done."), done);
        // The letters are where they were.
        let ink = |picture: &image::RgbaImage| {
            let ground = *picture.get_pixel(0, 0);
            let is_ink = |p: &image::Rgba<u8>| p.0.iter().zip(ground.0).any(|(a, b)| a.abs_diff(b) > 60);
            picture.pixels().map(is_ink).collect::<Vec<_>>()
        };
        let moved = ink(&plain).iter().zip(ink(&t.picture_of(end))).filter(|(a, b)| **a != *b).count();
        assert!(moved * 50 < plain.pixels().len(), "{moved} pixels are elsewhere");
    });
}

/// Whether many of its pixels are clearly no grey.
fn has_color(picture: &image::RgbaImage) -> bool {
    let vivid = |p: &&image::Rgba<u8>| p.0[..3].iter().max().unwrap() - p.0[..3].iter().min().unwrap() > 60;
    picture.pixels().filter(vivid).count() > 200
}

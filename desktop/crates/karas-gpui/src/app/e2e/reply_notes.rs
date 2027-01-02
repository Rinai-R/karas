//! Notes on what an agent said.
use karas_core::review::passage::PieceKind;
use serde_json::json;

use super::*;
use crate::content::chat_selection::{painted_keys, selected_ends};
use crate::content::markdown::{answer_of, text_number};

/// One of everything an answer can have.
const ANSWER: &str = r#"# The plan

Stop the **old** server with `stop`, then move the data.

![a picture](missing.png) and words, and ![far](https://a.dev/x.png)

- One
  - Two, *nested*

    ```sh
    bake --loaves 12
    ```
- [ ] Three

> Quoted words.
>
> | In | a quote |
> |---|---|
> | x | y |

> [!NOTE]
> Without a title.

> [!WARNING] Hot
> With one.

| Step | Time |
|---|---|
| Move | |
| Start | 1 min |

$$
a^2 + b^2
$$

```mermaid
flowchart LR
  A --> B
```

```openui
root = Card("Hi", [Text("There")])
```

```openui
root = Card(
```

```ts
connect(url, {
  retries: 0,
});
```

---

The end of it."#;

fn answered(core: &FakeCore) {
    let address = core.add_session("omp", "bakery");
    core.reply(&address, ANSWER);
}

fn answer_id(t: &mut E2e) -> String {
    use karas_core::transcript::ChatItemKind;
    t.app(|app, _| {
        let is_it = |item: &&karas_core::transcript::ChatItem| matches!(item.kind, ChatItemKind::Assistant { .. });
        app.feed.snapshot.items.iter().find(is_it).unwrap().id.clone()
    })
}

#[test]
fn the_texts_of_an_answer_are_numbered_as_they_are_drawn() {
    e2e(answered, |t| {
        t.until_text("The end of it.");
        t.run(900);
        let (id, theme) = (answer_id(t), t.app(|app, _| app.theme));
        let cwd = t.app(|app, _| app.active_pane().unwrap().cwd.clone());
        let answer = answer_of(ANSWER, &cwd, theme);
        assert!(std::sync::Arc::ptr_eq(&answer, &answer_of(ANSWER, &cwd, theme)), "it was made anew");
        let drawn: Vec<_> = painted_keys()
            .into_iter()
            .filter_map(|(key, text)| Some((text_number(&key, &id)?, text)))
            .collect();
        t.shot("everything");
        assert!(drawn.len() > 20, "{drawn:#?}");
        for (number, text) in &drawn {
            let piece = &answer.pieces()[*number];
            // Neither a picture that can't be shown nor what stands for a title is said by the answer.
            let is_ours = piece.text.is_empty() && (text.contains("can't be shown") || text == "Note");
            assert!(is_ours || piece.text.trim_end() == text.trim_end(), "{number}: {text:?} isn't {piece:?}");
        }
        let all = drawn.iter().map(|(number, _)| *number).collect::<std::collections::HashSet<_>>();
        for (number, piece) in answer.pieces().iter().enumerate() {
            assert!(piece.text.is_empty() || all.contains(&number), "{number} isn't drawn: {piece:?}");
        }
        let cells = answer.pieces().iter().filter(|piece| matches!(piece.kind, PieceKind::Cell { table: 1, .. }));
        assert_eq!(cells.count(), 5);

        // What is selected is known by these numbers.
        let text = t.text_bounds("The end of it.");
        t.drag(point(text.left() + px(1.0), text.center().y), point(text.right() - px(1.0), text.center().y));
        let [(first, from), (last, to)] = selected_ends().unwrap();
        let place = |key: &str, at| (text_number(key, &id).unwrap(), at);
        let passage = answer.pick(place(&first, from), place(&last, to)).unwrap();
        assert!("The end of it.".contains(&passage.text) && passage.text.len() > 8, "{passage:?}");
    });
}

const PLAN: &str = "## Deploy\n\nStop the old server, then move the data.\n\nTo go back, start the old image.\n\n- Check the page\n- Check the page";

fn planned(core: &FakeCore) {
    for folder in ["bakery", "cafe"] {
        let address = core.add_session("omp", folder);
        core.reply(&address, if folder == "bakery" { PLAN } else { "Hello." });
    }
}

/// Selects all of the text that has these words and begins a note on it.
fn note(t: &mut E2e, words: &str, says: &str) {
    super::selection::select(t, words, words);
    t.keys("cmd-alt-m");
    t.until("the field", |t| t.app(|app, _| app.notes.writing.is_some()));
    t.type_text(says);
}

fn notes(t: &mut E2e) -> Vec<(String, String)> {
    t.app(|app, _| app.notes.passages.iter().map(|n| (n.passage.text.clone(), n.text.clone())).collect())
}

fn says(t: &mut E2e) -> Vec<String> {
    notes(t).into_iter().map(|(_, says)| says).collect()
}

fn draft(t: &mut E2e) -> String {
    t.app(|app, cx| app.composer_input.read(cx).text().to_string())
}

fn sent(t: &E2e) -> Vec<String> {
    t.core.calls("terminal.send").iter().map(|call| call["text"].as_str().unwrap().to_string()).collect()
}

/// The id of the note that says this, for what is drawn of it.
fn id_of(t: &mut E2e, says: &str) -> String {
    t.app(|app, _| app.notes.passages.iter().find(|note| note.text == says).unwrap().id.clone())
}

#[test]
fn notes_on_a_reply_are_written_below_it_changed_and_sent_together() {
    e2e(planned, |t| {
        t.open_session("t1");
        let below = t.text_bounds("To go back").top();
        note(t, "Stop the old server", "Roll it");
        // Below its part, and above what comes next. The rest makes room.
        let first = id_of(t, "Roll it");
        let (at, part) = (t.bounds(&format!("reply-note-{first}")), t.text_bounds("Stop the old server"));
        assert!(at.top() >= part.bottom() && at.bottom() <= t.text_bounds("To go back").top());
        assert!(t.text_bounds("To go back").top() > below);
        t.shot("writing");
        t.keys("shift-enter");
        t.type_text("out.");
        t.keys("enter");
        assert!(t.app(|app, _| app.notes.writing.is_none()));
        assert_eq!(says(t), ["Roll it\nout."]);
        // What is typed next is the message, and another part can be picked.
        t.type_text("The first matters.");
        note(t, "To go back", "And the data?");
        t.keys("escape");
        assert_eq!(says(t), ["Roll it\nout.", "And the data?"]);
        assert_eq!(draft(t), "The first matters.");
        t.run(300);
        t.shot("two");

        // One that says nothing is none.
        super::selection::select(t, "Deploy", "Deploy");
        t.keys("cmd-alt-m");
        t.keys("escape");
        assert_eq!(says(t).len(), 2);
        // The same part again is the same note.
        super::selection::select(t, "To go back", "To go back");
        t.click("sel-note");
        t.keys("cmd-a");
        t.type_text("Which?");
        t.keys("enter");
        assert_eq!(says(t), ["Roll it\nout.", "Which?"]);
        // So is a click on it.
        t.click(&format!("reply-note-words-{first}"));
        t.keys("cmd-a");
        t.type_text("Roll.");
        t.keys("enter");
        assert_eq!(says(t), ["Roll.", "Which?"]);

        t.click(&format!("reply-note-remove-{first}"));
        assert_eq!(says(t), ["Which?"]);
        t.click("composer-notes-undo");
        assert_eq!(says(t), ["Roll.", "Which?"]);

        t.click("composer-input");
        t.keys("enter");
        t.until("the message", |t| sent(t).len() == 1);
        let message = sent(t).remove(0);
        for part in [
            "Notes on what you wrote: 2 notes.",
            "\n\nThe first matters.\n\n1. In your message that begins “Deploy”, under “Deploy”:\n> Stop the old server, then move the data.\n\nRoll.\n\n2. ",
            ":\n> To go back, start the old image.\n\nWhich?\n</karas-review>",
        ] {
            assert!(message.contains(part), "{part:?} isn't in {message}");
        }
        assert!(notes(t).is_empty() && draft(t).is_empty());
        t.until("the card", |t| t.all("notes-card-").len() == 1);
        t.run(600);
        t.shot("card");
        assert!(!t.text().contains("karas-review"));
    });
}

#[test]
fn notes_on_a_reply_wait_with_the_draft_and_in_the_queue() {
    e2e_and_again(
        planned,
        |t| {
            t.open_session("t1");
            note(t, "Stop the old server", "Roll it out");
            // Also without ending it.
            t.open_session("t2");
            assert!(notes(t).is_empty());
            t.open_session("t1");
            assert_eq!(says(t), ["Roll it out"]);
            assert!(t.app(|app, _| app.notes.writing.is_none()));

            t.core.set("t1", "status", json!({ "state": "blocked", "kind": "question" }));
            t.run(1200);
            t.click("composer-input");
            t.keys("enter");
            t.until("it to wait", |t| t.all("queued-prompt-").len() == 1);
            assert!(notes(t).is_empty() && sent(t).is_empty());
            t.shot("waits");
            t.keys("cmd-shift-e");
            t.until("it back", |t| t.app(|app, _| app.notes.passages.len()) == 1);
            assert!(t.all("queued-prompt-").is_empty());
            // It is written down within moments.
            t.until("the file", |t| {
                let drafts = std::fs::read_to_string(t.home.join("config/drafts.json")).unwrap_or_default();
                drafts.contains("Roll it out")
            });
        },
        |t| {
            t.open_session("t1");
            t.until("the note", |t| t.app(|app, _| app.notes.passages.len()) == 1);
            let id = id_of(t, "Roll it out");
            let at = t.bounds(&format!("reply-note-{id}"));
            assert!(at.top() >= t.text_bounds("Stop the old server").bottom());
        },
    );
}

#[test]
fn a_note_stays_with_its_part_when_the_reply_goes_on_or_changes() {
    e2e(planned, |t| {
        t.open_session("t1");
        let second = t.text_bounds("Check the page");
        // The second of two that say the same.
        let at = second.center() + point(px(0.0), second.size.height + px(4.0));
        t.drag(point(second.left() + px(1.0), at.y), point(second.left() + px(200.0), at.y));
        t.keys("cmd-alt-m");
        t.type_text("And the login.");
        t.keys("enter");
        let id = id_of(t, "And the login.");
        let parts = |t: &mut E2e| {
            t.app(|app, cx| {
                let notes = app.reply_notes(std::sync::Arc::new(|_| {}), cx);
                notes.by_message.values().flatten().map(|one| one.parts.clone()).collect::<Vec<_>>()
            })
        };
        let of = parts(t);
        assert_eq!(of.len(), 1);
        assert_eq!(of[0][0].0, 4, "{of:?}");
        assert!(t.sees(&format!("reply-note-{id}")));

        let says = |t: &mut E2e, text: &str| {
            let text = text.to_string();
            t.app(move |app, cx| {
                let items = &mut app.feed.snapshot.items;
                let item = items.iter_mut().find(|item| matches!(item.kind, karas_core::transcript::ChatItemKind::Assistant { .. }));
                item.unwrap().kind = karas_core::transcript::ChatItemKind::Assistant { text };
                cx.notify();
            });
            t.run(60);
        };
        says(t, &format!("First:\n\n{PLAN}\n- Check the page"));
        assert_eq!(parts(t)[0][0].0, 5);
        // Gone, it is at the end of the reply and says so, and still goes with what it was on.
        says(t, "Nothing of that.");
        assert!(parts(t)[0].is_empty());
        assert!(t.bounds(&format!("reply-note-{id}")).top() >= t.text_bounds("Nothing of that").bottom());
        t.shot("gone");
    });
}

#[test]
fn what_a_sent_note_is_on_is_shown_in_the_reply() {
    e2e(steps, |t| {
        t.open_session("t1");
        t.until_text("Step 60:");
        let feed = t.app(|app, _| app.chat_scroll_handle.bounds());
        t.move_to(feed.center(), None);
        t.wheel(9000.0);
        t.run(300);
        note(t, "Step 7:", "Shorter.");
        t.keys("enter");
        t.click("composer-input");
        t.keys("enter");
        t.until("the card", |t| t.all("notes-passage-said-").len() == 1);
        t.run(300);
        // That is for notes on pictures.
        assert!(t.all("msg-change-").is_empty());
        let is_seen = |t: &mut E2e| feed.contains(&t.text_bounds("Step 7:").center());
        assert!(!is_seen(t), "there is nothing to go to");
        let said = t.all("notes-passage-said-").remove(0);
        // One that is shown twice would be.
        assert!(t.app(|app, _| app.sent_messages().is_empty()));
        t.click(&said);
        assert_eq!(t.app(|app, _| app.said()), None);
        t.until("it to be seen", is_seen);
        t.run(300);
        t.shot("shown");
        assert!(t.app(|app, _| app.notes.look.is_some()));
        t.run(2400);
        assert!(t.app(|app, _| app.notes.look.is_none() && app.said().is_none()));
        assert!(is_seen(t));
    });
}

/// A reply of sixty lines, seen from somewhere in the middle.
fn in_the_middle(t: &mut E2e) {
    t.open_session("t1");
    t.until_text("Step 60:");
    scroll(t, 900.0);
}

fn scroll(t: &mut E2e, by: f32) {
    let feed = t.app(|app, _| app.chat_scroll_handle.bounds());
    t.move_to(feed.center(), None);
    t.wheel(by);
    t.run(300);
}

fn steps(core: &FakeCore) {
    let address = core.add_session("omp", "bakery");
    let parts: Vec<_> = (1..=60).map(|n| format!("Step {n}: knead for {n} minutes.")).collect();
    core.reply(&address, &parts.join("\n\n"));
}

/// The steps that are wholly in sight.
fn seen(t: &mut E2e) -> Vec<String> {
    let feed = t.app(|app, _| app.chat_scroll_handle.bounds());
    let steps = (1..=60).map(|n| format!("Step {n}:"));
    steps.filter(|step| {
        let at = t.text_bounds(step);
        at.top() > feed.top() + px(30.0) && at.bottom() < feed.bottom()
    }).collect()
}

#[test]
fn notes_dont_move_what_is_read() {
    e2e(steps, |t| {
        in_the_middle(t);
        let all = seen(t);
        let (first, second, last) = (all[0].clone(), all[1].clone(), all.last().unwrap().clone());
        let top = |t: &mut E2e, text: &str| f32::from(t.text_bounds(text).top());
        let before = (top(t, &first), top(t, &second));
        note(t, &first, "Shorter.");
        t.run(600);
        // It makes room for itself below, at the cost of what comes after.
        assert_eq!(top(t, &first), before.0);
        assert!(top(t, &second) > before.1 + 30.0);
        t.keys("enter");

        // Out of sight above, it comes and goes without a move, in every frame.
        scroll(t, -300.0);
        let feed = t.app(|app, _| app.chat_scroll_handle.bounds());
        assert!(t.text_bounds(&second).bottom() < feed.top());
        let at = top(t, &last);
        for key in ["composer-notes-remove", "composer-notes-undo"] {
            t.click(key);
            for _ in 0..12 {
                t.run(50);
                assert!((top(t, &last) - at).abs() < 1.0, "{key}: {at} -> {}", top(t, &last));
            }
        }
        assert_eq!(says(t), ["Shorter."]);

        // Who is at the end stays there.
        scroll(t, -9000.0);
        let end = top(t, "Step 60:");
        note(t, "Step 57:", "Longer.");
        for _ in 0..12 {
            t.run(50);
            assert!((top(t, "Step 60:") - end).abs() < 1.0);
        }
        // What the agent goes on with doesn't take away what is being written.
        let at = top(t, "Step 57:");
        t.core.reply("t1", "And then bake it.");
        t.until_text("And then bake it.");
        t.run(600);
        assert!((top(t, "Step 57:") - at).abs() < 1.0);
    });
}

#[test]
fn a_note_is_begun_from_the_menu_and_found_by_its_number() {
    e2e(steps, |t| {
        in_the_middle(t);
        let all = seen(t);
        super::selection::select(t, &all[2], &all[2]);
        let at = t.text_bounds(&all[2]);
        super::text_menu::right_click(t, point(at.left() + px(20.0), at.center().y));
        t.click("text-menu-note");
        t.until("the field", |t| t.app(|app, _| app.notes.writing.is_some()));
        // One that says nothing yet is none.
        assert!(!t.sees("composer-notes"));
        t.type_text("Shorter.");
        t.keys("enter");
        assert!(t.sees("composer-note-1"));
        scroll(t, -9000.0);
        assert!(!seen(t).contains(&all[2]));
        t.click("composer-note-1");
        t.until("it in sight", |t| seen(t).contains(&all[2]));

        // Without its message it is above the composer, where it can be changed and removed.
        t.app(|app, cx| {
            app.feed.snapshot.items.retain(|item| !matches!(item.kind, karas_core::transcript::ChatItemKind::Assistant { .. }));
            app.feed.snapshot.total_items = app.feed.snapshot.items.len();
            cx.notify();
        });
        t.run(60);
        let id = id_of(t, "Shorter.");
        assert!(t.sees("composer-lost-notes"));
        t.shot("lost");
        t.click(&format!("reply-note-remove-{id}"));
        assert!(notes(t).is_empty());
    });
}

#[test]
fn notes_on_a_reply_go_with_those_on_pictures_but_not_with_changes_to_them() {
    use super::sent_notes::{cards, change, done, note as note_picture, say};
    let pictures = |core: &FakeCore| {
        super::sent_notes::two_pictures(core);
        core.reply("t1", "The first is the page, the second how one gets there.");
    };
    e2e(pictures, |t| {
        t.open_session("t1");
        note_picture(t, 0, &[(0.3, 0.4, "Too pale")]);
        scroll(t, -9000.0);
        note(t, "The first is", "Which page?");
        t.keys("enter");
        // The numbers go on from those on the picture.
        assert!(t.sees("composer-notes-0") && t.sees("composer-note-2") && !t.sees("composer-note-1"));
        t.run(600);
        t.shot("with-picture");
        t.click("composer-input");
        t.keys("enter");
        t.until("the message", |t| cards(t).len() == 1 && t.app(|app, _| app.reviews.history.len()) == 1);
        let (review, images) = cards(t).remove(0);
        assert_eq!((images, review.pictures.len(), review.passages.len()), (1, 1, 1));
        let message = sent(t).remove(0);
        assert!(message.contains("\n1. Too pale") && message.contains("\n2. In your message that begins “The first is"), "{message}");

        t.core.reply("t1", "On it.");
        t.until_text("On it.");
        t.run(600);
        note(t, "On it.", "On which?");
        t.keys("enter");
        // With a single picture that is opened at once.
        change(t, 0);
        t.bounds("viewer-picture");
        t.run(500);
        say(t, (0.5, 0.15), "New one");
        done(t);
        t.click("composer-input");
        t.keys("enter");
        t.until("the change", |t| cards(t).len() == 2);
        assert!(sent(t)[1].contains("New one") && !sent(t)[1].contains("On which?"), "{}", sent(t)[1]);
        assert_eq!(says(t), ["On which?"]);
        assert!(t.app(|app, _| app.said()).is_some(), "nothing says that it stays");
    });
}

#[test]
fn notes_on_code_and_tables_are_below_them_and_sent_with_whole_lines() {
    let mixed = |core: &FakeCore| {
        let address = core.add_session("omp", "bakery");
        core.reply(&address, "Run it:\n\n```sh\ncargo build --release\ncargo test\n```\n\n| Step | Takes |\n|---|---|\n| Knead | 12 min |\n| Bake | 40 min |\n\n> Keep it warm.\n\nThat is all.");
    };
    e2e(mixed, |t| {
        t.open_session("t1");
        t.until_text("cargo build");
        t.run(900);
        // In the first line of the code: below its words, and right of them.
        let code = t.text_bounds("cargo build");
        let line = code.top() + code.size.height / 2.0 - px(1.5);
        let places = [code.left() + px(20.0), code.right() - px(20.0)];
        let look = |t: &mut E2e| {
            let picture = t.picture();
            places.map(|x| *picture.get_pixel((f32::from(x) * 2.0) as u32, (f32::from(line) * 2.0) as u32))
        };
        let plain = look(t);
        for (on, next, says) in [
            ("cargo build", "Knead", "Without release"),
            ("40 min", "Keep it warm", "Too long"),
            ("Keep it warm", "That is all", "How warm?"),
        ] {
            note(t, on, says);
            t.keys("enter");
            t.run(500);
            let id = id_of(t, says);
            let at = t.bounds(&format!("reply-note-{id}"));
            assert!(at.top() >= t.text_bounds(on).bottom() && at.bottom() <= t.text_bounds(next).top(), "{on}");
        }
        let noted = look(t);
        assert!(noted[0] != plain[0] && noted[1] == plain[1], "{plain:?} {noted:?}");
        t.shot("blocks");
        t.core.fail_next("terminal.send", "no room");
        t.click("composer-input");
        t.type_text("Look:");
        t.keys("enter");
        // It waits in the queue then, with all that is in it.
        t.until("it to be held", |t| t.app(|app, _| app.queue_view().waiting.first().is_some_and(|q| q.why.is_some())));
        t.click("queued-edit-0");
        assert_eq!((says(t).len(), draft(t).as_str()), (3, "Look:"));
        // A command takes no notes with it.
        t.keys("cmd-a");
        t.type_text("/compact ");
        t.keys("enter");
        t.until("the command", |t| sent(t).last().is_some_and(|sent| sent == "/compact"));
        assert_eq!(says(t).len(), 3);
        t.keys("enter");
        // The first is the one that failed.
        t.until("the message", |t| sent(t).len() == 3);
        let message = sent(t).remove(2);
        for part in ["\n> cargo build --release\n> cargo test\n", "\n> | Step | Takes |\n", "\n> | Bake | 40 min |\n", "\n> Keep it warm.\n"] {
            assert!(message.contains(part), "{part:?} isn't in {message}");
        }
        assert!(!message.contains("Knead"), "{message}");
    });
}

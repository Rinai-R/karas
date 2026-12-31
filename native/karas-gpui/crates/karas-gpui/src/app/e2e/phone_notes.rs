//! Notes that were made on a page on the phone, as the window shows them.

use karas_core::i18n::Lang;
use karas_core::outbox::{Attachment, Queued};
use karas_core::remote::notes::message_of;
use karas_core::review::Review;
use serde_json::{Value, json};

use super::*;

fn a_session(core: &FakeCore) {
    core.keep_files();
    let address = core.add_session("omp", "work");
    core.reply(&address, "Done. Have a look at localhost:5173.");
}

/// What the phone puts beside the session: a page, with numbers on it.
fn page(t: &E2e, name: &str) -> Attachment {
    let picture = image::RgbImage::from_fn(412, 640, |x, y| match (x, y) {
        (24..=388, 30..=70) => image::Rgb([40, 52, 80]),
        (24..=388, 100..=300) => image::Rgb([222, 230, 244]),
        (24..=388, 330..=530) => image::Rgb([236, 226, 214]),
        _ => image::Rgb([250, 251, 253]),
    });
    let mut bytes = std::io::Cursor::new(Vec::new());
    picture.write_to(&mut bytes, image::ImageFormat::Jpeg).unwrap();
    let folder = t.home.join("core/files/t1");
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join(name);
    std::fs::write(&path, bytes.into_inner()).unwrap();
    Attachment { name: name.into(), path: path.display().to_string() }
}

fn note(words: &str, tag: &str, text: &str, drawn: bool) -> Value {
    let html = format!("<{tag}>{text}</{tag}>");
    json!({ "text": words, "on": {
        "tag": tag, "text": text, "selector": format!("main > {tag}"), "source": "src/App.tsx",
        "html": html, "drawn": drawn,
    } })
}

/// Three notes on two pages.
fn from_phone(t: &E2e) -> Queued {
    let files = vec![page(t, "page-1.jpg"), page(t, "page-2.jpg")];
    let on = |file: usize, url: &str, notes: Vec<Value>| json!({ "file": file, "url": url, "width": 412, "notes": notes });
    let notes = json!([
        on(0, "localhost:5173", vec![note("Make this larger", "h1", "Shop", false), note("", "button", "Next shelf", true)]),
        on(1, "localhost:5173/cart", vec![note("Too close together", "ul", "2. Delete everything", false)]),
    ]);
    message_of("t1", "as text".into(), files, &notes, Lang::En)
}

fn waiting(t: &mut E2e) -> Vec<Queued> {
    t.app(|app, _| app.queue_view().waiting)
}

fn composed(t: &mut E2e) -> String {
    t.app(|app, cx| app.composer_input.read(cx).text().to_string())
}

fn post(t: &mut E2e, message: Queued) {
    t.app(|app, _| app.outbox.post("t1", message).unwrap());
}

fn use_settings(t: &mut E2e, settings: &str) {
    let file = t.home.join("config/settings.jsonc");
    std::fs::write(file, settings).unwrap();
    t.run(2500);
}

#[test]
fn notes_from_the_phone_show_as_the_same_card_and_offer_no_change() {
    e2e(a_session, |t| {
        t.open_session("t1");
        let message = from_phone(t);
        let review = Review::read(&message.text).unwrap();
        post(t, message);
        t.until("the card", |t| t.sees(&format!("notes-card-{}", review.id)));
        t.until("both pictures", |t| (0..2).all(|at| t.sees(&format!("notes-picture-{}-{at}", review.id))));
        t.run(800);
        t.shot("card");
        let text = t.text();
        assert!(text.contains("Make this larger") && text.contains("Too close together"), "{text}");
        // What the page says isn't among it until it is asked for.
        assert!(!text.contains("Delete everything") && !text.contains("<karas-review"), "{text}");
        assert_eq!(review.pictures[1].name, "localhost:5173/cart · 412 px");
        let card = t.bounds(&format!("notes-card-{}", review.id)).center();
        t.move_to(card, None);
        t.run(300);
        assert!(!t.all("msg-bar-").is_empty());
        assert!(t.all("msg-change-").is_empty());

        t.click(&format!("notes-places-{}-1", review.id));
        t.until_text("3. ul “2. Delete everything” · main > ul");
        t.shot("details");
        t.click(&format!("notes-places-{}-1", review.id));
        t.until("it to fold", |t| !t.text().contains("Delete everything"));

        let desk = image::RgbImage::from_fn(720, 450, |x, y| image::Rgb([(x / 3) as u8, 90, (y / 2) as u8 + 30]));
        desk.save(t.home.join("desk.png")).unwrap();
        let desk = t.home.join("desk.png").display().to_string();
        let frosted = format!(r#""window": {{ "material": "frosted", "opacity": 0.6, "image": {{ "path": "{desk}" }} }}"#);
        for (name, look) in [
            ("light", r#""appearance": "light", "theme": "paper""#),
            ("frosted", &frosted),
            ("dark", r#""appearance": "dark""#),
        ] {
            use_settings(t, &format!(r#"{{ "language": "en", {look} }}"#));
            t.shot(name);
        }
    });
}

#[test]
fn notes_from_the_phone_wait_without_an_edit_and_are_not_lost_with_their_session() {
    e2e(a_session, |t| {
        t.open_session("t1");
        t.core.set("t1", "status", json!({ "state": "working" }));
        t.bounds("cmp-stop-btn");
        t.send("First.");
        t.until("it to wait", |t| waiting(t).len() == 1);
        let message = from_phone(t);
        let (id, files) = (message.id.clone(), message.attachments.clone());
        post(t, message);
        t.until("both to wait", |t| waiting(t).len() == 2);
        t.run(300);
        t.shot("queued");
        assert!(t.sees("queued-review-1"));
        assert!(t.sees("queued-edit-0") && !t.sees("queued-edit-1") && t.sees("queued-send-1"));

        // The keyboard passes them, and says why if there is nothing else.
        t.click("composer-input");
        t.keys("cmd-shift-e");
        assert_eq!(composed(t), "First.");
        t.click("queued-cancel-0");
        t.click("queued-rm-0");
        t.until("only the notes", |t| waiting(t).len() == 1);
        t.click("composer-input");
        t.keys("cmd-shift-e");
        let told = |app: &KarasApp| app.status_banner.as_ref().is_some_and(|b| b.contains("can't be edited here"));
        t.until("why not", |t| t.app(|app, _| told(app)));
        assert_eq!((composed(t).as_str(), waiting(t)[0].id.as_str()), ("", id.as_str()));

        // All of it is still there to be taken along.
        let unsent = t.app(|app, cx| app.unsent_words(app.active_pane_id.as_deref().unwrap(), cx));
        assert_eq!(unsent.attachments, files);
        for words in ["1. Make this larger\n2. (see the picture)", "3. Too close together", "main > button"] {
            assert!(unsent.text.contains(words), "{}", unsent.text);
        }
        assert!(!unsent.text.contains("karas-review"));
    });
}

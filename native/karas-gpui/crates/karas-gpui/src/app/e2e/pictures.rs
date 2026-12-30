use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use gpui::{ClipboardEntry, ClipboardItem, ExternalPaths, FileDropEvent, Image, ImageFormat};

use super::*;

fn a_session(core: &FakeCore) {
    let address = core.add_session("omp", "work");
    core.reply(&address, "Ready.");
}

fn picture(format: image::ImageFormat) -> Vec<u8> {
    let mut bytes = std::io::Cursor::new(Vec::new());
    image::RgbImage::from_pixel(40, 30, image::Rgb([220, 40, 40]))
        .write_to(&mut bytes, format)
        .unwrap();
    bytes.into_inner()
}

fn copy(t: &mut E2e, entry: ClipboardEntry) {
    t.window(|_, cx| cx.write_to_clipboard(ClipboardItem { entries: vec![entry] }));
}

fn copy_picture(t: &mut E2e, format: ImageFormat, bytes: Vec<u8>) {
    copy(t, ClipboardEntry::Image(Image::from_bytes(format, bytes)));
}

/// The files the session was given: their names and what is in them.
fn given(t: &E2e) -> Vec<(String, Vec<u8>)> {
    let calls = t.core.calls("terminal.put");
    let text = |call: &serde_json::Value, key: &str| call[key].as_str().unwrap().to_string();
    calls.iter().map(|c| (text(c, "name"), BASE64.decode(text(c, "data")).unwrap())).collect()
}

fn chips(t: &E2e) -> usize {
    t.all("att-chip-").len()
}

/// Drags files from another app to `at` and lets go of them, which moves no mouse of ours.
fn drop_files(t: &mut E2e, files: &[PathBuf], at: Point<Pixels>) {
    let paths = ExternalPaths(files.iter().cloned().collect());
    t.input(PlatformInput::FileDrop(FileDropEvent::Entered { position: at, paths }));
    t.input(PlatformInput::FileDrop(FileDropEvent::Pending { position: at }));
    t.input(PlatformInput::FileDrop(FileDropEvent::Submit { position: at }));
}

#[test]
fn a_picture_is_pasted_after_a_click_beside_the_composer() {
    e2e(a_session, |t| {
        // Either click takes the focus from the composer.
        t.open_session("t1");
        let png = picture(image::ImageFormat::Png);
        copy_picture(t, ImageFormat::Png, png.clone());
        t.keys("cmd-v");
        t.until("the screenshot", |t| chips(t) == 1);
        let text = t.text_bounds("Ready.");
        t.click_at(text.center());
        let file = t.home.join("a shot.png");
        std::fs::write(&file, &png).unwrap();
        copy(t, ClipboardEntry::ExternalPaths(ExternalPaths([file].into_iter().collect())));
        t.keys("cmd-v");
        t.until("the file", |t| chips(t) == 2);
        t.shot("pasted");

        let given = given(t);
        assert!(given[0].0.starts_with("clipboard-") && given[0].0.ends_with(".png"));
        assert_eq!(given[1].0, "a shot.png");
        assert!(given.iter().all(|(_, bytes)| *bytes == png));
        // Typing goes on in the composer.
        t.type_text("look");
        t.keys("enter");
        t.until("the message", |t| t.core.calls("terminal.send").len() == 1);
        assert_eq!(t.core.calls("terminal.send")[0]["text"], "look");
        let pasted = format!(
            "\x1b[200~'/uploads/{}'\x1b[201~\x1b[200~'/uploads/a shot.png'\x1b[201~",
            given[0].0
        );
        assert_eq!(t.core.pasted("t1"), pasted);
    });
}

#[test]
fn a_picture_agents_cannot_read_is_pasted_as_one_they_can() {
    e2e(a_session, |t| {
        t.click("composer-input");
        copy_picture(t, ImageFormat::Tiff, picture(image::ImageFormat::Tiff));
        t.keys("cmd-v");
        t.until("the picture", |t| chips(t) == 1);
        let (name, bytes) = given(t).remove(0);
        assert!(name.ends_with(".png"), "{name}");
        let read = image::load_from_memory_with_format(&bytes, image::ImageFormat::Png).unwrap();
        assert_eq!(read.to_rgb8().get_pixel(20, 15).0, [220, 40, 40]);
        t.keys("enter");
        t.until("it to go", |t| t.core.pasted("t1").contains(&name));
    });
}

#[test]
fn pictures_dropped_right_after_typing_are_given_to_the_session() {
    e2e(a_session, |t| {
        let png = picture(image::ImageFormat::Png);
        let files = ["one.png", "two.png"].map(|name| t.home.join(name));
        for file in &files {
            std::fs::write(file, &png).unwrap();
        }
        t.click("composer-input");
        t.type_text("look");
        let composer = t.bounds("composer-input").center();
        drop_files(t, &files[..1], composer);
        t.until("the one on the composer", |t| chips(t) == 1);
        t.keys("shift-enter");
        let feed = t.text_bounds("Ready.").center();
        drop_files(t, &files[1..], feed);
        t.until("the one on the conversation", |t| chips(t) == 2);
        t.shot("dropped");
        // They may be on another machine than the session, or gone soon, as a screenshot's
        // thumbnail is.
        let given = given(t);
        assert_eq!(given.iter().map(|(name, _)| name.as_str()).collect::<Vec<_>>(), ["one.png", "two.png"]);
        assert!(given.iter().all(|(_, bytes)| *bytes == png));
        t.keys("enter");
        t.until("the pictures", |t| {
            t.core.pasted("t1")
                == "\x1b[200~'/uploads/one.png'\x1b[201~\x1b[200~'/uploads/two.png'\x1b[201~"
        });
    });
}

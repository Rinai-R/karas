use super::*;
use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;

const RED: [u8; 3] = [230, 40, 40];
const GREEN: [u8; 3] = [30, 200, 60];
const BLUE: [u8; 3] = [40, 80, 240];
/// What a core sends before it replays its pictures.
const NONE_LEFT: &str = "\x1b_Ga=d,d=R,x=1,y=4294967295,q=2\x1b\\";

/// Sends a picture in this color as `id`, in two pieces.
fn sent(id: u32, color: [u8; 3]) -> String {
    let mut png = std::io::Cursor::new(Vec::new());
    let picture = image::RgbImage::from_pixel(64, 64, image::Rgb(color));
    picture.write_to(&mut png, image::ImageFormat::Png).unwrap();
    let data = BASE64.encode(png.into_inner());
    let (first, last) = data.split_at(64);
    [
        format!("\x1b_Ga=t,f=100,q=2,i={id},m=1;{first}\x1b\\"),
        format!("\x1b_Gm=0;{last}\x1b\\"),
        format!("\x1b_Ga=p,U=1,q=2,i={id},p={id},c=8,r=4\x1b\\"),
    ]
    .concat()
}

/// The cells `id` shows in, as omp prints them. They are all a repaint of the core has.
fn cells(id: u32) -> String {
    let rows = ['\u{305}', '\u{30d}', '\u{30e}', '\u{310}'];
    let rest = "\u{10eeee}".repeat(7);
    let color = format!("\x1b[38;2;0;0;{id}m\x1b[58:2::0:0:{id}m");
    let row = |mark| format!("{color}\u{10eeee}{mark}{rest}\x1b[39;59m\r\n");
    rows.map(row).concat()
}

fn sessions(core: &FakeCore) {
    for folder in ["work", "play"] {
        let address = core.add_session("omp", folder);
        core.print(&address, &format!("\x1b[2J\x1b[H{folder}\r\n"));
        core.reply(&address, "Hello.");
    }
}

/// Opens the session's terminal.
fn show(t: &mut E2e, address: &str, folder: &str) {
    t.open_session(address);
    if t.sees("hdr-mode-term") {
        t.click("hdr-mode-term");
    }
    t.until("its terminal", |t| {
        t.app(|app, cx| app.terminal_view.read(cx).screen()).iter().any(|row| row == folder)
    });
}

fn pictures(t: &mut E2e) -> Vec<(u32, i32, i32)> {
    t.app(|app, cx| app.terminal_view.read(cx).pictures())
}

/// How much of the terminal has this color.
fn painted(t: &mut E2e, color: [u8; 3]) -> usize {
    let area = t.bounds("ghostty-terminal-root");
    let near = |p: &image::Rgba<u8>| p.0.iter().zip(color).all(|(a, b)| a.abs_diff(b) < 30);
    t.picture_of(area).pixels().filter(|p| near(p)).count()
}

#[track_caller]
fn shows_only(t: &mut E2e, color: [u8; 3]) {
    t.until("the picture", |t| painted(t, color) > 1000);
    for other in [RED, GREEN, BLUE] {
        assert!(other == color || painted(t, other) == 0, "another picture shows");
    }
}

#[test]
fn pictures_stay_when_the_session_the_view_or_the_size_changes() {
    e2e(sessions, |t| {
        // Programs count their pictures by themselves, so both have the same id.
        show(t, "t1", "work");
        t.core.print("t1", &(sent(7, RED) + &cells(7)));
        shows_only(t, RED);
        show(t, "t2", "play");
        assert_eq!(pictures(t), []);
        t.core.print("t2", &(sent(7, BLUE) + &cells(7)));
        shows_only(t, BLUE);
        show(t, "t1", "work");
        shows_only(t, RED);
        t.shot("back");

        t.click("hdr-mode-chat");
        t.until("the conversation", |t| !t.sees("ghostty-terminal-root"));
        t.until("nobody at the terminal", |t| t.core.screen_size("t1") == (200, 120));
        t.click("hdr-mode-term");
        shows_only(t, RED);

        let ours = t.core.screen_size("t1");
        t.core.other_window("t1", Some((82, 35)));
        t.run(400);
        shows_only(t, RED);
        t.core.other_window("t1", None);
        t.until("the size from before", |t| t.core.screen_size("t1") == ours);
        t.run(400);
        shows_only(t, RED);
    });
}

#[test]
fn a_session_that_isnt_shown_changes_its_pictures() {
    e2e(sessions, |t| {
        show(t, "t1", "work");
        t.core.print("t1", &(sent(7, RED) + &cells(7) + &sent(8, BLUE) + &cells(8)));
        t.until("both pictures", |t| painted(t, RED) > 1000 && painted(t, BLUE) > 1000);
        show(t, "t2", "play");
        // The id gets another picture, and the other one goes. Its cells are still there.
        let gone = |id| format!("\x1b_Ga=d,d=I,i={id},q=2\x1b\\");
        t.core.print("t1", &(gone(7) + &gone(8) + &sent(7, GREEN)));
        show(t, "t1", "work");
        shows_only(t, GREEN);
    });
}

#[test]
fn a_core_that_sends_pictures_again_does_no_harm() {
    e2e(sessions, |t| {
        // Drawn before the terminal was opened: only such a core can bring them.
        let direct = "\x1b[12;1H\x1b_Ga=p,i=8,p=3,c=8,r=4,C=1,q=2\x1b\\\x1b[7;1H";
        t.core.print("t1", &(sent(7, RED) + &cells(7)));
        t.core.replay("t1", &format!("{NONE_LEFT}{}{}{direct}", sent(7, RED), sent(8, BLUE)));
        show(t, "t1", "work");
        t.until("both pictures", |t| painted(t, RED) > 1000 && painted(t, BLUE) > 1000);
        let first = pictures(t);
        let once: std::collections::HashSet<_> = first.iter().collect();
        assert_eq!(once.len(), first.len(), "{first:?}");

        show(t, "t2", "play");
        let green = NONE_LEFT.to_string() + &sent(7, GREEN);
        t.core.print("t1", &green);
        t.core.replay("t1", &green);
        show(t, "t1", "work");
        shows_only(t, GREEN);
        // As anew, with nothing kept.
        t.app(|app, cx| app.terminal_view.update(cx, |terminal, cx| terminal.reconnect(cx)));
        t.run(300);
        shows_only(t, GREEN);
        assert!(pictures(t).iter().all(|(id, ..)| *id == 7));

        t.core.print("t1", NONE_LEFT);
        t.until("no picture", |t| pictures(t).is_empty());
    });
}

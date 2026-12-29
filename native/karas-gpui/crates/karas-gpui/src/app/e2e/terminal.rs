use super::*;

fn with_screen(core: &FakeCore) {
    let address = core.add_session("omp", "work");
    core.print(&address, "\x1b[2J\x1b[Htop line\r\n\x1b[32mgreen\x1b[0m 中文 wide\r\n> ");
    core.reply(&address, "Hello.");
}

fn screen(t: &mut E2e) -> Vec<String> {
    t.app(|app, cx| app.terminal_view.read(cx).screen())
}

fn show_terminal(t: &mut E2e) {
    t.until_text("Hello.");
    t.click("hdr-mode-term");
    t.until("the terminal's screen", |t| screen(t).first().is_some_and(|row| row == "top line"));
}

#[test]
fn the_terminal_shows_each_row_once_and_fits_its_pane() {
    e2e(with_screen, |t| {
        show_terminal(t);
        let (cols, rows) = t.core.screen_size("t1");
        assert!(cols > 100 && rows > 30, "{cols}x{rows}");
        // A program that fills the screen: every row is there once, the last one whole.
        let mut full = String::from("\x1b[2J\x1b[H");
        for row in 1..=rows {
            full += &format!("\x1b[{row};1Hrow-{row}-");
        }
        t.core.print("t1", &full);
        t.until("the last row", |t| {
            screen(t).last().is_some_and(|row| *row == format!("row-{rows}-"))
        });
        for row in 1..=rows {
            let name = format!("row-{row}-");
            assert_eq!(screen(t).iter().filter(|line| **line == name).count(), 1, "{name}");
        }
        let pane = t.bounds("ghostty-terminal-root");
        assert!(pane.bottom() <= px(900.0) && pane.right() <= px(1440.0));
        t.run(200);
        let foot = Bounds::new(
            point(pane.left(), pane.bottom() - px(34.0)),
            size(px(120.0), px(34.0)),
        );
        assert!(colours(&t.picture_of(foot)) > 2, "the last row is cut off");
    });
}

#[test]
fn typing_goes_to_the_program_and_the_size_follows_the_window() {
    e2e(with_screen, |t| {
        show_terminal(t);
        t.click("ghostty-terminal-root");
        t.type_text("ls");
        t.keys("enter up ctrl-c");
        t.until("the keys", |t| t.core.typed("t1") == "ls\r\x1b[A\x03");

        let wide = t.core.screen_size("t1").0;
        t.click("hdr-insp-toggle");
        t.until("a narrower screen", |t| t.core.screen_size("t1").0 < wide);
        t.until("its text again", |t| screen(t).iter().filter(|row| *row == "top line").count() == 1);
        t.click("hdr-insp-toggle");
        t.until("the size from before", |t| t.core.screen_size("t1").0 == wide);
    });
}

#[test]
fn cmd_backspace_deletes_the_line_and_a_copied_file_goes_in_as_its_path() {
    e2e(with_screen, |t| {
        show_terminal(t);
        t.click("ghostty-terminal-root");
        t.keys("cmd-backspace");
        t.until("the key", |t| t.core.typed("t1") == "\x15");
        // As Finder copies files: with their names as text.
        let files = ["/clips/my clip.mp4", "/clips/it's.mov"].map(PathBuf::from);
        let copied = gpui::ClipboardItem {
            entries: vec![
                gpui::ClipboardEntry::ExternalPaths(gpui::ExternalPaths(files.into_iter().collect())),
                gpui::ClipboardEntry::String(gpui::ClipboardString::new("my clip.mp4\nit's.mov".into())),
            ],
        };
        t.window(|_, cx| cx.write_to_clipboard(copied));
        t.keys("cmd-v");
        t.until("the paths", |t| {
            t.core.typed("t1") == "\x15'/clips/my clip.mp4' '/clips/it'\\''s.mov'"
        });
        t.run(300);
        t.shot("terminal");
    });
}

#[test]
fn plus_and_minus_change_the_size_of_the_terminal_while_it_has_the_focus() {
    e2e(with_screen, |t| {
        show_terminal(t);
        t.click("ghostty-terminal-root");
        let usual = t.core.screen_size("t1").0;
        let size = t.app(|app, _| app.cfg.chat.font_size);
        t.keys("cmd-= cmd-+");
        t.until("fewer columns", |t| t.core.screen_size("t1").0 < usual);
        assert_eq!(t.app(|app, _| app.cfg.chat.font_size), size);
        t.keys("cmd-0");
        t.until("as many as before", |t| t.core.screen_size("t1").0 == usual);
        // The other commands go past it.
        t.keys("cmd-shift-t");
        t.until("the conversation", |t| !t.sees("ghostty-terminal-root"));
    });
}

#[test]
fn a_redraw_never_shows_half_a_frame() {
    e2e(with_screen, |t| {
        show_terminal(t);
        t.core.print("t1", "\x1b[?25l\x1b[2J\x1b[Hframe one");
        t.until("the first frame", |t| screen(t)[0] == "frame one");
        // The program clears the screen and is slow to fill it again.
        t.core.print("t1", "\x1b[?2026h\x1b[2J\x1b[H");
        // It has a moment to do so before the screen is shown as it is.
        let start = Instant::now();
        let mut looks = 0;
        while start.elapsed() < Duration::from_millis(80) {
            t.frame();
            let row = screen(t)[0].clone();
            if start.elapsed() < Duration::from_millis(120) {
                assert_eq!(row, "frame one");
                looks += 1;
            }
        }
        assert!(looks > 0);
        t.core.print("t1", "frame two\x1b[?2026l");
        t.until("the second frame", |t| screen(t)[0] == "frame two");
    });
}

#[test]
fn a_resize_never_shows_the_screen_before_the_program_drew_it_anew() {
    e2e(with_screen, |t| {
        show_terminal(t);
        t.core.print("t1", "\x1b[2J\x1b[Hold frame");
        t.until("the first frame", |t| screen(t)[0] == "old frame");
        t.core.reflow_as("t1", "torn ");
        // The old frame may only go once the program had its time, which a slow machine can take
        // a single frame for. Then the last resize's screen can be there when the next one comes.
        let look = |t: &mut E2e| {
            let row = screen(t)[0].clone();
            if let Some((cols, at)) = t.core.resized("t1")
                && at.elapsed() < Duration::from_millis(120)
            {
                assert_ne!(row, format!("torn {cols}"));
            }
            row
        };
        let resize = |t: &mut E2e| {
            let before = t.core.screen_size("t1");
            t.click("hdr-insp-toggle");
            t.until("the new size", |t| {
                look(t);
                t.core.screen_size("t1") != before
            });
        };
        resize(t);
        for _ in 0..3 {
            t.run(10);
            look(t);
        }
        // The pane may still settle by a column, which a program answers by drawing once more.
        t.until("the new frame", |t| {
            t.core.print("t1", "\x1b[?2026h\x1b[2J\x1b[Hnew frame\x1b[?2026l");
            t.run(30);
            look(t) == "new frame"
        });
        // A program that doesn't draw again leaves it to the core.
        resize(t);
        t.until("what the core made of it", |t| screen(t)[0].starts_with("torn "));
    });
}

#[test]
fn going_between_terminal_and_conversation_stays_in_the_session() {
    e2e(with_screen, |t| {
        show_terminal(t);
        t.click("hdr-mode-chat");
        t.until_text("Hello.");
        assert!(t.is_open("t1"));
        t.until("the terminal to be let go", |t| !t.sees("ghostty-terminal-root"));
        t.click("hdr-mode-split");
        t.bounds("ghostty-terminal-root");
        t.until("both", |t| t.sees("chat-feed-scroll") && screen(t)[0] == "top line");
    });
}

#[test]
fn a_card_is_answered_above_the_terminal() {
    let ask = |core: &FakeCore| {
        with_screen(core);
        core.say("t1", "Hello.\n\n```openui\nname = Input(\"name\", \"Your name\")\nform = Form(\"who\", [name], \"Send\")\nroot = Card(\"Who are you?\", [form])\n```\n");
    };
    e2e(ask, |t| {
        show_terminal(t);
        let (dock, terminal) = (t.bounds("card-dock"), t.bounds("ghostty-terminal-root"));
        assert!(dock.bottom() <= terminal.top() + px(1.0) && terminal.size.height > px(200.0));
        t.run(300);
        t.shot("asked");
        t.click("oui-field-name");
        t.type_text("Rin");
        let send = t.all("oui-btn-").remove(0);
        t.click(&send);
        t.until("the answer", |t| t.core.calls("terminal.send").len() == 1);
        let sent = t.core.calls("terminal.send")[0]["text"].as_str().unwrap().to_string();
        assert!(sent.starts_with("OpenUI ") && sent.contains("\"name\":\"Rin\""), "{sent}");
        t.until("the card to go", |t| !t.sees("card-dock"));
        // The keyboard is the program's again, and nothing of the form went to it.
        t.type_text("ok");
        t.until("the keys", |t| t.core.typed("t1") == "ok");

        t.core.reply("t1", "```openui\nroot = Card(\"Done\", [Text(\"All good.\")])\n```");
        t.click("card-dock-close");
        t.until("the card to go", |t| !t.sees("card-dock"));
    });
}

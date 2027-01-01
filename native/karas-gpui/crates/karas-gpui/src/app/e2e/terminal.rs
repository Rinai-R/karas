use super::*;

pub(super) fn with_screen(core: &FakeCore) {
    let address = core.add_session("omp", "work");
    core.print(&address, "\x1b[2J\x1b[Htop line\r\n\x1b[32mgreen\x1b[0m 中文 wide\r\n> ");
    core.reply(&address, "Hello.");
}

fn screen(t: &mut E2e) -> Vec<String> {
    t.app(|app, cx| app.terminal_view.read(cx).screen())
}

pub(super) fn show_terminal(t: &mut E2e) {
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

pub(super) fn cell(t: &mut E2e, col: usize, row: usize) -> Point<Pixels> {
    t.app(|app, cx| app.terminal_view.read(cx).cell_center(col, row))
}

/// Has the program clear its screen and print this.
pub(super) fn print(t: &mut E2e, output: &str) {
    t.core.print("t1", &format!("\x1b[2J\x1b[H{output}"));
    t.run(100);
}

/// What the program was sent since `before`.
fn typed_since(t: &mut E2e, before: &str) -> String {
    t.run(60);
    t.core.typed("t1").strip_prefix(before).unwrap().to_string()
}

fn cmd_click(t: &mut E2e, button: MouseButton, col: usize, row: usize) {
    let (position, modifiers) = (cell(t, col, row), Modifiers::command());
    t.input(PlatformInput::MouseMove(MouseMoveEvent { position, pressed_button: None, modifiers }));
    t.input(PlatformInput::MouseDown(MouseDownEvent {
        button,
        position,
        modifiers,
        click_count: 1,
        first_mouse: false,
    }));
    t.input(PlatformInput::MouseUp(MouseUpEvent { button, position, modifiers, click_count: 1 }));
}

/// ⌘-clicks a cell and says what that opened.
#[track_caller]
fn opens(t: &mut E2e, button: MouseButton, col: usize, row: usize) -> String {
    let count = t.opened().len();
    cmd_click(t, button, col, row);
    t.until("something opened", |t| t.opened().len() > count);
    t.opened().pop().unwrap()
}

#[test]
fn cmd_and_either_button_open_a_link() {
    e2e(with_screen, |t| {
        show_terminal(t);
        let (left, right) = (MouseButton::Left, MouseButton::Right);
        // An address on screen, which Chinese text goes on after without a space.
        print(t, "see https://a.dev/x. 打开https://b.dev/y查看");
        for button in [left, right] {
            assert_eq!(opens(t, button, 8, 0), "https://a.dev/x");
            assert_eq!(opens(t, button, 30, 0), "https://b.dev/y");
        }
        // One that goes on in the next row.
        let cols = t.core.screen_size("t1").0 as usize;
        let long = format!("https://c.dev/{}end", "p".repeat(cols));
        print(t, &long);
        assert_eq!(opens(t, left, 5, 0), long);
        assert_eq!(opens(t, right, 5, 1), long);
        // A link that only the program knows, as OMP prints them.
        print(t, "\x1b]8;;https://d.dev/pull/60\x1b\\PR 60\x1b]8;;\x1b\\ is out");
        assert_eq!(opens(t, right, 2, 0), "https://d.dev/pull/60");
        t.shot("link");
        // Programs that take the mouse don't get these clicks, nor only their end.
        print(t, "\x1b[?1002h\x1b[?1006hhttps://e.dev/x");
        let before = t.core.typed("t1");
        assert_eq!(opens(t, left, 9, 0), "https://e.dev/x");
        assert_eq!(opens(t, right, 9, 0), "https://e.dev/x");
        assert_eq!(typed_since(t, &before), "");
        cmd_click(t, left, 40, 3);
        assert!(typed_since(t, &before).contains(";41;4M"), "a click beside a link is its own");
    });
}

#[test]
fn cmd_click_opens_a_file_the_program_names() {
    use std::os::unix::fs::PermissionsExt;
    e2e(with_screen, |t| {
        std::fs::create_dir_all(t.home.join("work/src")).unwrap();
        std::fs::write(t.home.join("work/src/main.rs"), "").unwrap();
        std::fs::write(t.home.join("work/run.sh"), "").unwrap();
        std::fs::write(t.home.join("work/bake.d"), "").unwrap();
        for program in ["work/run.sh", "work/bake.d"] {
            let run = std::fs::Permissions::from_mode(0o755);
            std::fs::set_permissions(t.home.join(program), run).unwrap();
        }
        show_terminal(t);
        let file = |t: &E2e, name: &str| t.home.join("work").join(name).to_string_lossy().into_owned();
        print(t, "at src/main.rs:3:14\r\n修改了（src/main.rs）\r\n./run.sh\r\nno/such/file.rs\r\n./bake.d");
        assert_eq!(opens(t, MouseButton::Left, 6, 0), file(t, "src/main.rs"));
        assert_eq!(opens(t, MouseButton::Right, 12, 1), file(t, "src/main.rs"));
        // Opening these would run them.
        assert_eq!(opens(t, MouseButton::Left, 4, 2), format!("-t {}", file(t, "run.sh")));
        assert_eq!(opens(t, MouseButton::Left, 4, 4), format!("-R {}", file(t, "bake.d")));
        let count = t.opened().len();
        cmd_click(t, MouseButton::Left, 4, 3);
        t.run(200);
        assert_eq!(t.opened().len(), count);
    });
}

#[test]
fn a_far_sessions_paths_dont_open_files_of_this_machine() {
    let far = |core: &FakeCore| {
        let address = core.add_far_session("zsh", "work");
        core.print(&address, "\x1b[2J\x1b[H/etc/hosts https://a.dev/x");
    };
    e2e(far, |t| {
        t.open_session("box/t1");
        t.until("its screen", |t| screen(t).first().is_some_and(|row| row.starts_with("/etc")));
        assert_eq!(opens(t, MouseButton::Left, 16, 0), "https://a.dev/x");
        cmd_click(t, MouseButton::Left, 4, 0);
        t.run(200);
        assert_eq!(t.opened().len(), 1);
    });
}

#[test]
fn the_program_is_told_the_cell_the_mouse_is_on() {
    e2e(with_screen, |t| {
        show_terminal(t);
        print(t, "\x1b[?1002h\x1b[?1006h");
        let cols = t.core.screen_size("t1").0 as usize;
        for col in [0, 60, cols - 1] {
            let before = t.core.typed("t1");
            let at = cell(t, col, 5);
            t.click_at(at);
            let n = col + 1;
            assert_eq!(typed_since(t, &before), format!("\x1b[<0;{n};6M\x1b[<0;{n};6m"));
        }
        // A drag tells of each cell once, and ends where the mouse is let go outside.
        let before = t.core.typed("t1");
        let at = cell(t, 30, 5);
        t.move_to(at, None);
        t.press(MouseButton::Left, 1);
        for step in 0..4 {
            t.move_to(at + point(px(step as f32 * 0.5), px(0.0)), Some(MouseButton::Left));
        }
        let next = cell(t, 31, 5);
        t.move_to(next, Some(MouseButton::Left));
        t.move_to(point(px(20.0), px(400.0)), Some(MouseButton::Left));
        t.release(MouseButton::Left, 1);
        let told = typed_since(t, &before);
        assert_eq!(told.matches("\x1b[<32;32;6M").count(), 1, "{told:?}");
        assert!(told.matches("\x1b[<32;31;6M").count() <= 1, "{told:?}");
        assert!(told.starts_with("\x1b[<0;31;6M") && told.ends_with('m'), "{told:?}");
    });
}

/// Drags over the text from one cell to another and copies it.
fn copied(t: &mut E2e, from: (usize, usize), to: (usize, usize)) -> String {
    let (from, to) = (cell(t, from.0, from.1), cell(t, to.0, to.1) + point(px(3.0), px(0.0)));
    t.drag(from - point(px(3.0), px(0.0)), to);
    t.keys("cmd-c");
    t.clipboard()
}

#[test]
fn copying_gives_the_text_that_was_selected() {
    e2e(with_screen, |t| {
        show_terminal(t);
        print(t, "中文 wide");
        assert_eq!(copied(t, (0, 0), (8, 0)), "中文 wide");
        let cols = t.core.screen_size("t1").0 as usize;
        let long = format!("echo {}end", "p".repeat(cols));
        print(t, &long);
        assert_eq!(copied(t, (0, 0), (7, 1)), long);
        // A tool that shows up beside a selection copies it, and puts back what was there before.
        t.window(|_, cx| cx.write_to_clipboard(gpui::ClipboardItem::new_string("before".into())));
        t.keys("cmd-c");
        assert_eq!(t.clipboard(), long);
        let before = t.core.typed("t1");
        t.keys("cmd-v");
        assert_eq!(typed_since(t, &before), long);

        // The text stays selected while more is printed and while it is scrolled.
        let lines: String = (1..=80).map(|n| format!("line {n}\r\n")).collect();
        print(t, &lines);
        for scroll in [false, true] {
            let wanted = screen(t)[8].clone();
            let (from, to) = (cell(t, 0, 8), cell(t, 6, 8));
            t.drag(from - point(px(3.0), px(0.0)), to + point(px(3.0), px(0.0)));
            if scroll {
                t.wheel(100.0);
            } else {
                t.core.print("t1", "more\r\nmore\r\nmore\r\n");
                t.run(100);
            }
            t.keys("cmd-c");
            assert_eq!(t.clipboard(), wanted);
        }

        t.keys("cmd-a cmd-c");
        let all = t.clipboard();
        assert!(all.starts_with("top line") || all.contains("line 1\nline 2\n"), "{all}");
        assert!(all.ends_with("more"), "{all}");

        // What the program itself puts on the clipboard.
        t.core.print("t1", "\x1b]52;c;5aSN5Yi2\x07");
        t.until("its text", |t| t.clipboard() == "复制");

        // Dragging past the top goes on into what has scrolled away.
        t.keys("a");
        let top = screen(t)[0].clone();
        let from = cell(t, 0, 5);
        t.move_to(from, None);
        t.press(MouseButton::Left, 1);
        let above = cell(t, 0, 0) - point(px(0.0), px(30.0));
        t.move_to(above, Some(MouseButton::Left));
        t.run(500);
        t.release(MouseButton::Left, 1);
        t.keys("cmd-c");
        let text = t.clipboard();
        assert!(text.contains(&top) && text.lines().count() > 8, "{text}");
    });
}

#[test]
fn a_double_click_selects_a_word_and_a_triple_click_the_line() {
    e2e(with_screen, |t| {
        show_terminal(t);
        print(t, "cargo test src/main.rs，然后提交");
        let click = |t: &mut E2e, col: usize, times: usize| {
            let at = cell(t, col, 0);
            t.move_to(at, None);
            for n in 1..=times {
                t.press(MouseButton::Left, n);
                t.release(MouseButton::Left, n);
            }
            t.keys("cmd-c");
            t.clipboard()
        };
        assert_eq!(click(t, 15, 2), "src/main.rs");
        assert_eq!(click(t, 2, 2), "cargo");
        assert_eq!(click(t, 2, 3), "cargo test src/main.rs，然后提交");
    });
}

#[test]
fn finding_reaches_what_has_scrolled_away() {
    e2e(with_screen, |t| {
        show_terminal(t);
        let lines: String = (1..=200).map(|n| format!("row {n}.\r\n")).collect();
        print(t, &lines);
        t.click("ghostty-terminal-root");
        assert!(!screen(t).iter().any(|row| row == "row 7."));
        t.keys("cmd-f");
        t.type_text("Row 7.");
        assert_eq!(t.core.typed("t1"), "", "what is searched for went to the program");
        t.until("the row", |t| screen(t).iter().any(|row| row == "row 7."));
        t.shot("found");
        // The newest first, then older ones.
        t.keys("cmd-a");
        t.type_text("row 1");
        t.until("the newest", |t| screen(t).iter().any(|row| row == "row 199."));
        t.keys("enter");
        t.until("the one before", |t| screen(t).iter().any(|row| row == "row 198."));
        t.keys("escape");
        t.until("the bar to go", |t| !t.sees("term-find-bar"));
    });
}

#[test]
fn a_program_told_the_size_of_another_window_hears_ours_again() {
    e2e(
        |core| {
            with_screen(core);
            // As omp and Neovim do: their size is what the terminal reports.
            core.print("t1", "\x1b[?2048h");
        },
        |t| {
            show_terminal(t);
            t.click("ghostty-terminal-root");
            let ours = t.core.screen_size("t1");
            let hears_ours = |t: &mut E2e| t.core.reported_size("t1") == Some(ours);
            t.until("our size", hears_ours);
            let told_wrong = |t: &mut E2e| {
                t.run(300);
                t.core.other_window_reports("t1", 82, 35);
                assert_eq!(t.core.screen_size("t1"), ours);
            };
            // A click on what is too narrow.
            told_wrong(t);
            t.click("ghostty-terminal-root");
            t.until("our size after a click", hears_ours);
            // The user comes back to the terminal.
            t.keys("cmd-k");
            t.run(300);
            told_wrong(t);
            t.keys("cmd-k");
            t.until("our size after coming back", hears_ours);
        },
    );
}

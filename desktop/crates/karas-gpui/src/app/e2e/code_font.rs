//! Code, commands and what they print are in the font of the terminal.

use serde_json::{Value, json};

use super::diff::{a_change, open_panel, turn};
use super::*;
use crate::content::chat_selection::fonts_of;

const BUNDLED: &str = "JetBrainsMono Nerd Font Mono";
const ANSWER: &str = "It is sorted by `sortTrip` now.\n\n```ts\nbyStart(a, b)\n```\n\nIn plain words.";

/// What is code, and where it is.
const CODE: [(&str, &str); 5] = [
    ("code in a line", "sortTrip"),
    ("a code block", "byStart(a, b)"),
    ("a command", "npm test -- trip"),
    ("its output", "2 passed"),
    ("the changes", "return found.sort("),
];

fn all_kinds(core: &FakeCore) {
    a_change(core, "omp");
    let does = |id: &str, name: &str, input: Value| {
        let call = json!([{ "type": "toolCall", "id": id, "name": name, "arguments": input }]);
        core.record("t1", json!({ "role": "assistant", "content": call }));
    };
    let ends = |id: &str, output: &str, details: Value| {
        let output = json!([{ "type": "text", "text": output }]);
        core.record(
            "t1",
            json!({ "role": "toolResult", "toolCallId": id, "content": output, "isError": false, "details": details }),
        );
    };
    does("e1", "edit", json!({ "input": "[src/trip.ts#1A2B]\nPUT 2.=2:\n+x" }));
    let diff = " 1|const found = [];\n-2|found;\n+2|found.toSorted();";
    ends("e1", "ok", json!({ "path": "src/trip.ts", "diff": diff }));
    // More than one command, so that they are listed.
    does("b1", "bash", json!({ "command": "cd web\nnpm test -- trip" }));
    ends("b1", "2 passed", Value::Null);
    core.reply("t1", ANSWER);
}

fn set_fonts(t: &mut E2e, terminal: &str) {
    let settings = json!({ "terminal": { "font": terminal }, "chat": { "expand": { "bash": true } } });
    std::fs::create_dir_all(t.home.join("config")).unwrap();
    std::fs::write(t.home.join("config/settings.jsonc"), settings.to_string()).unwrap();
    t.until("the font", |t| t.app(|app, _| app.cfg.terminal.font == terminal));
    t.run(600);
}

#[track_caller]
fn code_is_in(t: &mut E2e, family: &'static str) {
    let id = |t: &mut E2e, family| t.window(|w, _| w.text_system().resolve_font(&gpui::font(family)));
    let (code, plain) = (id(t, family), id(t, ".SystemUIFont"));
    assert_ne!(code, plain);
    for (what, words) in CODE {
        let fonts = fonts_of(words);
        assert!(!fonts.is_empty() && fonts.iter().all(|font| *font == code), "{what}: {fonts:?}, not {code:?}");
    }
    for words in ["It is sorted by", "In plain words."] {
        assert_eq!(fonts_of(words), [plain], "{words}");
    }
}

#[test]
fn code_follows_the_font_of_the_terminal_at_once() {
    e2e(all_kinds, |t| {
        t.until_text("In plain words.");
        open_panel(t);
        turn(t, "trip.ts");
        code_is_in(t, BUNDLED);
        let usual = t.picture();
        // It is selected whole, so that its text isn't known.
        let change = t.bounds("diff-e1");
        let usual_change = t.picture_of(change);

        t.keys("cmd-,");
        t.click("set-nav-layout");
        t.click("set-nav-font-term");
        t.until("the fonts", |t| t.all("set-font-").len() > 2);
        t.run(400);
        // The list comes with the built in one and goes on with those installed.
        let menlo = t.app(|app, _| {
            app.fonts.iter().filter(|name| crate::settings::settings_modal::looks_monospaced(name)).position(|name| name == "Menlo")
        });
        let row = format!("set-font-{}", menlo.expect("Menlo") + 1);
        let list = t.bounds("set-font-0");
        t.move_to(list.center(), None);
        for _ in 0..40 {
            if t.find(&row).is_some_and(|at| at.size.height > px(30.0)) {
                break;
            }
            t.wheel(-60.0);
        }
        t.click(&row);
        t.keys("escape");
        t.until("the settings to go", |t| !t.sees("settings-modal-card"));
        t.run(400);
        code_is_in(t, "Menlo");
        t.shot("menlo");
        assert_eq!(t.bounds("diff-e1"), change);
        let menlo_change = t.picture_of(change);
        assert!(difference(&usual_change, &menlo_change) > 500, "the change looks the same");

        set_fonts(t, "JetBrains Mono");
        code_is_in(t, BUNDLED);
        assert_eq!(difference(&usual, &t.picture()), 0, "it isn't as before");
    });
}

#[test]
fn a_file_in_the_panel_is_in_the_font_of_the_terminal() {
    e2e(|core| a_change(core, "omp"), |t| {
        open_panel(t);
        t.click("insp-tab-files");
        let file = |t: &E2e| t.all("ws-").into_iter().find(|id| id.ends_with("trip.ts") && t.sees(id));
        let folder = |t: &E2e| t.all("ws-").into_iter().find(|id| id.ends_with("src") && t.sees(id));
        t.until("its folder", |t| folder(t).is_some());
        let folder = folder(t).unwrap();
        t.click(&folder);
        t.until("the file", |t| file(t).is_some());
        let file = file(t).unwrap();
        t.click(&file);
        let head = t.bounds("file-copy");
        t.run(600);
        let area = Bounds::new(point(head.left() - px(320.0), head.bottom() + px(8.0)), size(px(320.0), px(200.0)));
        let usual = t.picture_of(area);
        set_fonts(t, "Menlo");
        let menlo = t.picture_of(area);
        t.shot("menlo");
        assert!(difference(&usual, &menlo) > 500, "the file looks the same");
        set_fonts(t, "JetBrains Mono");
        assert_eq!(difference(&usual, &t.picture_of(area)), 0);
    });
}

/// Numbers beside lines, and columns in what a command prints, need it.
#[test]
fn code_stays_of_fixed_width_with_a_font_that_is_not() {
    e2e(all_kinds, |t| {
        t.until_text("In plain words.");
        open_panel(t);
        turn(t, "trip.ts");
        for family in ["Helvetica", "No Such Font Mono"] {
            set_fonts(t, family);
            code_is_in(t, BUNDLED);
        }
    });
}

use super::*;

fn one_session(core: &FakeCore) {
    let address = core.add_session("omp", "work");
    let thinking = serde_json::json!([
        { "type": "thinking", "thinking": "a-secret-thought" },
        { "type": "text", "text": "Done." }
    ]);
    core.record(&address, serde_json::json!({ "role": "assistant", "content": thinking }));
    core.set(&address, "status", serde_json::json!({ "state": "done" }));
}

fn saved(t: &E2e) -> String {
    std::fs::read_to_string(t.home.join("config/settings.jsonc")).unwrap_or_default()
}

fn open(t: &mut E2e, page: &str) {
    t.keys("cmd-,");
    t.bounds("settings-modal-card");
    t.click(page);
    t.bounds("settings-back-btn");
    t.run(400);
}

#[test]
fn plus_and_minus_change_the_size_of_the_conversation() {
    e2e(one_session, |t| {
        t.until_text("Done.");
        // As usual, the composer has the focus.
        t.click("composer-input");
        t.run(300);
        let usual = t.picture();
        let size = |t: &mut E2e| t.app(|app, _| app.cfg.chat.font_size);
        t.keys("cmd-= cmd-= cmd-+");
        t.run(300);
        assert_eq!(size(t), 16);
        t.until("the size to be saved", |t| saved(t).contains("\"fontSize\": 16"));
        assert!(difference(&usual, &t.picture()) > 200, "the text looks the same");
        t.shot("larger");
        t.keys("cmd-0");
        assert_eq!(size(t), 13);
        t.keys("cmd--");
        assert_eq!(size(t), 12);
        assert!(t.app(|app, cx| app.composer_input.read(cx).text().is_empty()));
    });
}

#[test]
fn enter_in_the_command_palette_does_what_a_click_does() {
    e2e(one_session, |t| {
        let pick = |t: &mut E2e, name: &str| {
            t.keys("cmd-shift-p");
            t.run(300);
            t.type_text(name);
            t.shot(&format!("palette-{}", name.replace(' ', "-")));
            t.keys("enter");
            t.until("the palette to go", |t| {
                t.app(|app, _| app.active_modal == crate::app::ActiveModal::None)
            });
            t.run(300);
        };
        pick(t, "paper");
        t.until("the theme to be saved", |t| saved(t).contains("\"paper\""));
        assert!(t.app(|app, _| !app.theme.dark && app.cfg_raw.contains("\"paper\"")));

        pick(t, "find in");
        t.type_text("done");
        let (find, composer) = t.app(|app, cx| {
            let text = |i: &gpui::Entity<_>| -> String {
                let input: &crate::components::KarasTextInput = i.read(cx);
                input.text().to_string()
            };
            (text(&app.chat_find_input), text(&app.composer_input))
        });
        assert_eq!((find.as_str(), composer.as_str()), ("done", ""));
        t.keys("escape");

        // The same command from the composer and from the keyboard.
        t.click("composer-input");
        t.type_text("/settings");
        t.keys("enter");
        t.bounds("settings-modal-card");
        t.keys("cmd-,");
        t.until("the settings to go", |t| !t.sees("settings-modal-card"));
        t.keys("cmd-/");
        t.bounds("settings-modal-card");
        t.run(400);
        t.shot("shortcuts");
    });
}

#[test]
fn choosing_chinese_changes_the_window_at_once_and_stays() {
    e2e(one_session, |t| {
        t.run(300);
        let sidebar = Bounds::new(point(px(16.0), px(50.0)), size(px(100.0), px(190.0)));
        let english = t.picture_of(sidebar);
        t.click("sb-settings-btn");
        t.click("set-lang-1");
        t.until("the choice to be saved", |t| saved(t).contains("\"zh\""));
        t.click("settings-close-btn");
        t.until("the settings to go", |t| !t.sees("settings-modal-backdrop"));
        t.run(300);
        assert!(difference(&english, &t.picture_of(sidebar)) > 200);
        assert_eq!(t.app(|app, _| app.lang), karas_core::i18n::Lang::Zh);
    });
}

#[test]
fn pages_go_back_to_where_they_were_opened_from() {
    e2e(one_session, |t| {
        t.keys("cmd-,");
        for page in ["theme", "layout", "chat", "dictation", "shortcuts", "config", "about"] {
            t.click(&format!("set-nav-{page}"));
            t.bounds("settings-back-btn");
            t.run(350);
            t.shot(page);
            t.click("settings-back-btn");
            t.until("the first page", |t| t.sees("set-nav-theme"));
            t.run(350);
        }
        // Where the settings are, nothing behind them reacts.
        t.keys("escape");
        t.until("the settings to go", |t| !t.sees("settings-modal-backdrop"));
    });
}

#[test]
fn thoughts_unfold_by_themselves_when_asked_to() {
    e2e(one_session, |t| {
        t.until_text("Done.");
        assert!(!t.text().contains("a-secret-thought"));
        open(t, "set-nav-chat");
        t.click("set-exp-think");
        t.until("the choice to be saved", |t| saved(t).contains("\"thinking\": true"));
        t.keys("escape");
        t.until_text("a-secret-thought");
    });
}

#[test]
fn material_font_and_theme_can_be_chosen() {
    e2e(one_session, |t| {
        open(t, "set-nav-layout");
        t.click("set-mat-3");
        t.until("glass", |t| saved(t).contains("\"glass\""));
        t.click("settings-back-btn");
        t.run(400);
        t.click("set-nav-chat");
        t.click("set-nav-font-chat");
        t.until("the fonts", |t| t.all("set-font-").len() > 5);
        t.run(400);
        let font = t.all("set-font-").remove(3);
        t.click(&font);
        t.until("the font to be saved", |t| !t.app(|app, _| app.cfg.chat.font.clone()).is_empty());
        t.click("settings-back-btn");
        t.run(400);
        t.click("settings-back-btn");
        t.run(400);
        t.click("set-nav-theme");
        t.click("set-theme-paper");
        t.until("the light theme", |t| t.app(|app, _| !app.theme.dark));
        t.keys("escape");
        t.until_text("Done.");
    });
}

#[test]
fn edits_of_the_file_apply_and_a_broken_file_is_told() {
    e2e(one_session, |t| {
        let file = t.home.join("config/settings.jsonc");
        std::fs::create_dir_all(t.home.join("config")).unwrap();
        std::fs::write(&file, "{ \"chat\": { \"fontSize\": 21 } } // mine").unwrap();
        t.until("the new size", |t| t.app(|app, _| app.cfg.chat.font_size) == 21);
        std::fs::write(&file, "{ \"chat\": ").unwrap();
        t.bounds("ext-cfg-error-banner");
        assert_eq!(t.app(|app, _| app.cfg.chat.font_size), 21);
        std::fs::write(&file, "{}").unwrap();
        t.until("the warning to go", |t| !t.sees("ext-cfg-error-banner"));
    });
}

#[test]
fn a_skill_that_is_off_is_kept_from_new_sessions() {
    e2e(one_session, |t| {
        let told = |t: &mut E2e| {
            let before = t.core.calls("terminal.run").len();
            t.keys("cmd-n");
            t.bounds("new-chat-card");
            t.keys("enter");
            t.until("the new session", |t| t.core.calls("terminal.run").len() > before);
            t.until("the picker to go", |t| !t.sees("new-chat-card"));
            t.core.calls("terminal.run").pop().unwrap()["argv"].to_string()
        };
        let all = told(t);
        assert!(all.contains("- openui:") && all.contains("- diagrams:"), "{all}");

        open(t, "set-nav-skills");
        t.shot("skills");
        t.click("set-skill-openui");
        t.until("the choice to be saved", |t| saved(t).contains("\"openui\": false"));
        t.keys("escape");
        t.until("the settings to go", |t| !t.sees("settings-modal-backdrop"));
        let fewer = told(t);
        assert!(!fewer.contains("- openui:") && fewer.contains("- diagrams:"), "{fewer}");
    });
}

#[test]
fn a_newer_karas_is_told_of_where_it_cannot_be_installed() {
    e2e(one_session, |t| {
        let folder = t.home.join("karas-releases");
        let release = |version: &str| {
            let zip = |arch: &str| {
                let name = format!("Karas-macOS-{arch}.zip");
                serde_json::json!({ "name": name, "browser_download_url": "https://zip" })
            };
            let assets = [zip("arm64"), zip("x86_64")];
            serde_json::json!({ "tag_name": version, "html_url": "https://page", "assets": assets })
        };
        let text = |t: &mut E2e| t.app(|app, _| app.update.text(app.lang).unwrap_or_default());
        open(t, "set-nav-about");
        t.click("set-update");
        t.until("the failure", |t| text(t) == "The update failed");
        t.run(300);
        t.shot("failed");

        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("latest"), release("v0.0.1").to_string()).unwrap();
        t.click("set-update");
        t.until("nothing newer", |t| text(t) == "Up to date");
        assert!(!t.sees("sb-update"));

        std::fs::write(folder.join("latest"), release("v99.0.0").to_string()).unwrap();
        t.click("set-update");
        t.until("the newer one", |t| text(t) == "Karas 99.0.0 is out");
        t.run(300);
        t.shot("about");
        t.keys("escape");
        t.bounds("sb-update-action");
    });
}

#[test]
fn the_conversation_gets_an_opacity_of_its_own() {
    e2e(one_session, |t| {
        let file = t.home.join("config/settings.jsonc");
        let frosted = r#"{ "window": { "material": "frosted", "opacity": 0.6 } }"#;
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, frosted).unwrap();
        t.until("the frosted window", |t| t.app(|app, _| app.cfg.window.material == "frosted"));
        open(t, "set-nav-layout");
        t.shot("opacity");
        t.click("set-main-op-inc");
        t.until("the choice to be saved", |t| saved(t).contains("mainOpacity"));
        let window = t.app(|app, _| app.cfg.window.clone());
        assert_eq!((window.opacity, window.main_opacity), (0.6, Some(0.85)));
    });
}

#[test]
fn a_conversation_as_see_through_as_the_sidebar_keeps_its_own_color() {
    e2e(one_session, |t| {
        let file = t.home.join("config/settings.jsonc");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        let mut colors = |opacity: f32| {
            let window = format!(
                r##"{{ "material": "frosted", "opacity": {opacity}, "mainOpacity": {opacity}, "sidebarColor": "#000000", "mainColor": "#16213d" }}"##
            );
            std::fs::write(&file, format!("{{ \"window\": {window} }}")).unwrap();
            t.until("the opacity", |t| t.app(|app, _| app.cfg.window.opacity == opacity as f64));
            t.move_to(point(px(700.0), px(5.0)), None);
            t.run(400);
            t.shot(&format!("see-through-{}", (opacity * 100.0) as u32));
            let picture = t.picture();
            let scale = picture.width() as f32 / 1440.0;
            let at = |x: f32, y: f32| picture.get_pixel((x * scale) as u32, (y * scale) as u32).0;
            // Within the sidebar, in the gap above the conversation, and within that.
            [at(100.0, 700.0), at(800.0, 3.0), at(800.0, 400.0)]
        };
        let [sidebar, gap, main] = colors(1.0);
        assert!(sidebar == gap && main[2] > sidebar[2] + 50, "{sidebar:?} {gap:?} {main:?}");
        let [sidebar, gap, main] = colors(0.5);
        assert!(sidebar == gap && main[2] > sidebar[2] + 20, "{sidebar:?} {gap:?} {main:?}");
    });
}

#[test]
fn the_sidebar_and_the_conversation_each_get_a_color() {
    e2e(one_session, |t| {
        let colors = |t: &mut E2e| {
            t.move_to(point(px(700.0), px(5.0)), None);
            t.run(400);
            let picture = t.picture();
            let scale = picture.width() as f32 / 1440.0;
            let at = |x: f32, y: f32| picture.get_pixel((x * scale) as u32, (y * scale) as u32).0;
            (at(100.0, 700.0), at(800.0, 400.0))
        };
        let near = |a: [u8; 4], b: [u8; 3]| a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 2);
        t.until_text("Done.");
        let plain = colors(t);

        open(t, "set-nav-layout");
        t.click("set-side-color-2");
        t.until("the sidebar's color", |t| saved(t).contains("sidebarColor"));
        t.shot("colors-page");
        t.keys("escape");
        let (sidebar, main) = colors(t);
        assert!(near(sidebar, [0x16, 0x21, 0x3d]) && main == plain.1, "{sidebar:?} {main:?}");

        open(t, "set-nav-layout");
        t.click("set-main-color-3");
        t.until("the conversation's color", |t| saved(t).contains("mainColor"));
        t.keys("escape");
        let (sidebar, main) = colors(t);
        assert!(near(sidebar, [0x16, 0x21, 0x3d]) && near(main, [0x23, 0x1a, 0x40]), "{main:?}");
        t.shot("colors-both");

        open(t, "set-nav-layout");
        t.click("set-side-color-0");
        t.click("set-main-color-0");
        t.until("the theme's colors", |t| !saved(t).contains("Color"));
        t.keys("escape");
        assert_eq!(colors(t), plain);

        // A color of one's own, in a light window.
        let file = t.home.join("config/settings.jsonc");
        let own = r##"{ "appearance": "light", "window": { "sidebarColor": "#ffd7a8", "mainColor": "#16213d" } }"##;
        std::fs::write(&file, own).unwrap();
        t.until("the light window", |t| t.app(|app, _| !app.theme.dark));
        t.shot("colors-light");
        open(t, "set-nav-layout");
        t.shot("colors-light-page");
    });
}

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

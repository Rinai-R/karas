use super::*;

fn nothing(_: &FakeCore) {}

fn open_page(t: &mut E2e) {
    t.keys("cmd-,");
    t.click("set-nav-remote");
    t.bounds("remote-offer");
    t.run(400);
}

#[test]
fn a_password_is_only_sent_to_a_relay_with_tls_and_cannot_be_copied() {
    e2e(nothing, |t| {
        open_page(t);
        t.click("remote-change-relay");
        t.click("remote-relay");
        t.keys("cmd-a");
        t.type_text("http://relay.example.com");
        t.keys("tab");
        t.type_text("me");
        t.keys("tab");
        t.type_text("hunter2");
        t.window(|_, cx| cx.write_to_clipboard(gpui::ClipboardItem::new_string("before".into())));
        t.keys("cmd-a cmd-c cmd-x");
        let copied = t.window(|_, cx| cx.read_from_clipboard().and_then(|item| item.text()));
        assert_eq!(copied.as_deref(), Some("before"));
        assert_eq!(t.app(|app, cx| app.remote.password.read(cx).text().to_string()), "hunter2");
        t.shot("form");
        t.keys("enter");
        t.bounds("remote-trouble");
        assert!(t.app(|app, _| app.cfg.relay == "https://dsh.r2049.cn"));
    });
}

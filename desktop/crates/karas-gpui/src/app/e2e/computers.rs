//! Working with the sessions of another computer. Both are this Karas, which connects to itself: what
//! is done with `studio/t1` is asked of `t1` by the same way another Mac would.

use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use karas_core::remote::desk::phones_dir;
use karas_core::remote::fake_relay::FakeRelay;
use karas_core::remote::pairing::{Join, Offer};
use karas_core::remote::phones::Power;
use serde_json::{Value, json};

use super::scopes::looks;
use super::*;

const AT_LAST: Duration = Duration::from_secs(40);

/// Two keys that belong together, as both ends have them.
fn key() -> (String, String) {
    let (secret, public) = karas_core::remote::noise::new_key().unwrap();
    use karas_core::remote::wire::encode_bytes;
    (encode_bytes(&secret), encode_bytes(&public))
}

/// A pairing as it is on disk: what one end keeps of itself and of the other.
fn binding(own: (&str, &(String, String)), other: (&str, &(String, String))) -> Value {
    json!({
        // Nothing listens there, so only the way without a relay is left.
        "server": "http://127.0.0.1:9",
        "local": { "deviceId": own.0, "identityKey": own.1.1, "privateKey": own.1.0 },
        "peer": { "deviceId": other.0, "identityKey": other.1.1 },
        "tokens": {
            "accessToken": "an-access-token-", "accessTokenExpiresAt": i64::MAX,
            "refreshToken": "a-refresh-token-", "refreshTokenExpiresAt": i64::MAX,
        },
    })
}

/// Pairs this Karas with itself. `named` is what it has called the other computer before.
fn pair(t: &mut E2e, named: &str) {
    let (here, there) = (key(), key());
    let host = json!({ "pairedMs": 1, "binding": binding(("there", &there), ("here", &here)) });
    std::fs::create_dir_all(phones_dir()).unwrap();
    std::fs::write(phones_dir().join("here.json"), host.to_string()).unwrap();
    t.app(|app, cx| app.open_phones(cx));
    let port = t.app(|app, _| app.remote.port()).expect("it listens");
    let client = json!({
        "name": named, "pairedMs": 1, "near": [format!("127.0.0.1:{port}")],
        "binding": binding(("here", &here), ("there", &there)),
    });
    let dir = t.home.join("config/computers");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("there.json"), client.to_string()).unwrap();
    t.app(|app, cx| app.open_computers(cx));
    t.until_within(AT_LAST, "the other computer", |t| t.app(|app, _| {
        app.remote.computers().first().is_some_and(|c| c.reach.is_online())
    }));
}

fn a_session(core: &FakeCore) {
    let address = core.add_session("omp", "work");
    core.record(&address, json!({ "role": "user", "content": [{ "type": "text", "text": "Sort the shelves" }] }));
    core.reply(&address, "The shelves are sorted by color.");
}

fn far(t: &mut E2e) -> Option<karas_core::herdr::HerdrPane> {
    t.app(|app, _| app.sessions.snapshot().panes.iter().find(|p| p.address == "studio/t1").cloned())
}

#[test]
fn a_session_of_another_computer_is_listed_and_read_like_one_here() {
    e2e(a_session, |t| {
        pair(t, "studio");
        t.until("the far session", |t| far(t).is_some());
        t.open_session("studio/t1");
        t.until("what was said", |t| t.text().contains("The shelves are sorted by color."));
        assert!(t.text().contains("Sort the shelves"));
        // What is said from now on comes by itself.
        t.core.say("t1", "Now by height, too.");
        t.until("the next words", |t| t.text().contains("Now by height, too."));
        // There is no terminal of it here, and nothing to press that would show none.
        assert!(!t.sees("hdr-mode-term") && !t.sees("hdr-mode-split"));
        t.shot("read");
        t.keys("cmd-j");
        assert!(!t.sees("term-view"));
    });
}

#[test]
fn a_far_session_is_renamed_and_closed_where_it_runs() {
    e2e(a_session, |t| {
        pair(t, "studio");
        t.until("the far session", |t| far(t).is_some());
        t.app(|app, cx| {
            app.renaming = Some("studio/t1".into());
            app.session_name_input.update(cx, |input, cx| input.set_text("Shelves", cx));
            app.rename_session(cx);
        });
        t.until("the new name", |t| t.core.terminal("t1")["labels"]["karas.title"] == "Shelves");
        t.until("it here", |t| far(t).is_some_and(|p| p.conversation_title() == "Shelves"));
        t.app(|app, cx| {
            app.closing_pane = app.sessions.snapshot().panes.iter().find(|p| p.address == "studio/t1").cloned();
            app.close_asked_session(cx);
        });
        t.until("it to be gone", |t| far(t).is_none());
    });
}

#[test]
fn what_was_there_stays_in_view_while_the_computer_is_gone_and_goes_with_its_pairing() {
    e2e(a_session, |t| {
        pair(t, "studio");
        t.until("the far session", |t| far(t).is_some());
        t.open_session("studio/t1");
        t.until("what was said", |t| t.text().contains("sorted by color"));
        t.app(|app, _| app.remote.close_phones());
        t.until_within(AT_LAST, "the line to be cut", |t| far(t).is_some_and(|p| p.cut_off.is_some()));
        assert!(t.text().contains("sorted by color"), "what was read stays");
        t.bounds("cut-off");
        assert!(!t.sees("cut-off-act"), "it is called again by itself");
        t.shot("cut-off");
        t.app(|app, cx| app.open_phones(cx));
        let port = t.app(|app, _| app.remote.port());
        assert!(port.is_some());

        t.keys("cmd-,");
        t.click("set-nav-remote");
        t.click("remote-remove-there");
        t.shot("asks");
        t.click("remote-remove-there");
        t.until("its sessions to go", |t| far(t).is_none());
        assert!(!t.sees("remote-remove-there"));
    });
}

#[test]
fn a_device_is_allowed_to_run_jobs_only_where_it_makes_sense() {
    e2e(a_session, |t| {
        pair(t, "studio");
        // A phone beside it, which was paired before there was anything to allow.
        let (phone, mac) = (key(), key());
        let old = json!({ "name": "Pixel 9", "pairedMs": 2, "binding": binding(("mac", &mac), ("phone", &phone)) });
        std::fs::write(phones_dir().join("phone.json"), old.to_string()).unwrap();
        t.app(|app, _| app.remote.close_phones());
        t.app(|app, cx| app.open_phones(cx));
        let jobs = |t: &mut E2e| t.app(|app, _| {
            app.remote.list().into_iter().map(|d| (d.id.clone(), d.computer, d.may(Power::Jobs))).collect::<Vec<_>>()
        });
        assert_eq!(jobs(t), [("here".into(), true, false), ("phone".into(), false, false)]);

        t.keys("cmd-,");
        t.click("set-nav-remote");
        t.run(400);
        t.shot("page");
        t.click("remote-device-phone");
        t.bounds("remote-remove-phone");
        assert!(!t.sees("remote-jobs"), "a phone has nothing to switch");
        t.click("remote-device-here");
        t.click("remote-jobs");
        t.run(300);
        t.shot("allowed");
        assert_eq!(jobs(t)[0], ("here".into(), true, true));
        let kept: Value =
            serde_json::from_slice(&std::fs::read(phones_dir().join("here.json")).unwrap()).unwrap();
        assert_eq!(kept["powers"], json!(["jobs"]));
        t.click("remote-jobs");
        assert!(!jobs(t)[0].2);
    });
}

#[test]
fn a_session_is_started_on_another_computer() {
    e2e(a_session, |t| {
        t.keys("cmd-n");
        t.bounds("new-ws");
        assert!(!t.sees("new-on-here"), "there is no other computer to choose");
        t.keys("escape");
        pair(t, "studio");
        t.keys("cmd-n");
        t.click("new-on-there");
        t.run(300);
        assert!(!t.sees("new-ag-shell"), "no terminal of it could be shown");
        t.shot("where");
        t.keys("enter");
        t.until("the new session", |t| t.is_open("studio/t2"));
        assert_eq!(t.core.calls("terminal.run").len(), 1);
        t.until("the other computer to tell of it", |t| {
            t.app(|app, _| app.remote.computers()[0].home.sessions.len() == 2)
        });
        assert!(t.is_open("studio/t2"));
    });
}

fn open_page(t: &mut E2e) {
    t.keys("cmd-,");
    t.click("set-nav-remote");
    t.bounds("remote-offer");
    t.run(400);
}

/// Pastes `text` into the field for an address.
fn paste(t: &mut E2e, text: &str) {
    t.window(|_, cx| cx.write_to_clipboard(gpui::ClipboardItem::new_string(text.into())));
    t.click("remote-address");
    t.keys("cmd-a cmd-v");
}

#[test]
fn a_computer_is_added_by_its_code_and_works_through_the_relay() {
    e2e(a_session, |t| {
        let relay = FakeRelay::open();
        t.app(|app, cx| app.open_phones(cx));
        let offer = Arc::new(Offer::make(&relay.address, "studio", None).unwrap());
        open_page(t);
        paste(t, &offer.invite.code());
        t.click("remote-add");
        t.bounds("remote-shown-digits");
        t.shot("digits");
        let digits = t.app(|app, _| match &app.remote.joining {
            crate::app::remote::Joining::Shown(shown) => shown.digits.clone(),
            _ => panic!("no digits"),
        });
        let host = offer.confirm(&digits, &AtomicBool::new(false)).unwrap();
        t.app(|app, _| app.remote.take_phone(host));
        t.until_within(AT_LAST, "the computer", |t| t.app(|app, _| {
            app.remote.computers().first().is_some_and(|c| c.reach.is_online())
        }));
        t.until("its session", |t| t.app(|app, _| {
            app.sessions.snapshot().panes.iter().any(|p| p.far)
        }));
        assert!(!t.sees("remote-shown-digits"));
        t.shot("added");
    });
}

#[test]
fn another_device_is_let_in_with_the_digits_it_shows() {
    e2e(a_session, |t| {
        let relay = FakeRelay::open();
        t.app(|app, cx| {
            app.cfg.relay = relay.address.clone();
            cx.notify();
        });
        open_page(t);
        t.click("remote-offer");
        t.bounds("remote-copy-code");
        t.run(300);
        t.click("remote-jobs");
        let code = t.app(|app, _| match &app.remote.pairing {
            crate::app::remote::Pairing::Offered(offered) => offered.code(),
            _ => panic!("no offer"),
        });
        let join = Join::claim(&code, "mini").unwrap();
        t.bounds("remote-digits");
        t.type_text(&join.digits);
        t.shot("asked");
        t.click("remote-confirm");
        t.until("the device", |t| t.app(|app, _| app.remote.list().len() == 1));
        assert!(join.look().unwrap().is_some());
        // Nothing may run commands that hasn't said that it is a computer.
        assert!(!t.app(|app, _| app.remote.list()[0].may(Power::Jobs)));
    });
}

#[test]
fn what_cant_be_added_says_why() {
    e2e(a_session, |t| {
        open_page(t);
        paste(t, "eyJhIjoxfQ");
        t.click("remote-add");
        let why = |t: &mut E2e| t.app(|app, _| app.remote.trouble.clone());
        t.until("why", |t| why(t).as_deref() == Some("Not a pairing code"));
        t.bounds("remote-trouble");
        t.core.fail_next("machine.add", "no route to host");
        paste(t, "me@192.168.1.20");
        t.click("remote-add");
        t.until("the reason of ssh", |t| why(t).is_some_and(|why| why.contains("no route to host")));
        t.shot("why");
    });
}

#[test]
fn pictures_of_remote_control() {
    e2e(
        |core| {
            for (asked, said) in [("把货架按颜色排", "排好了，暖色在左，冷色在右。"), ("价格牌改大一号", "改好了，门口那排先看一眼？")] {
                let address = core.add_session("omp", "shop");
                core.record(&address, json!({ "role": "user", "content": [{ "type": "text", "text": asked }] }));
                core.reply(&address, said);
            }
        },
        |t| {
            t.core.set_machine("win", &json!({ "state": "needs_login", "since_ms": 1 }));
            pair(t, "工作室 Mac mini");
            let (phone, mac, gone, own) = (key(), key(), key(), key());
            let phone = json!({ "name": "Pixel 9", "pairedMs": 2, "binding": binding(("mac", &mac), ("phone", &phone)) });
            std::fs::write(phones_dir().join("phone.json"), phone.to_string()).unwrap();
            let gone = json!({ "name": "家里的 MacBook", "pairedMs": 3, "binding": binding(("own", &own), ("gone", &gone)) });
            std::fs::write(t.home.join("config/computers/gone.json"), gone.to_string()).unwrap();
            t.app(|app, cx| {
                app.remote.close_phones();
                app.remote.computers = None;
                cx.notify();
            });
            t.run(1500);
            t.app(|app, cx| app.open_phones(cx));
            // It listens at another port by now.
            let port = t.app(|app, _| app.remote.port()).unwrap();
            let file = t.home.join("config/computers/there.json");
            let mut there: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
            there["near"] = json!([format!("127.0.0.1:{port}")]);
            std::fs::write(&file, there.to_string()).unwrap();
            t.app(|app, cx| app.open_computers(cx));
            t.until_within(AT_LAST, "both", |t| t.app(|app, _| {
                let all = app.remote.computers();
                all.len() == 2 && all[0].reach.is_online() && all[1].cut_off().is_some()
            }));
            let relay = FakeRelay::open();
            let page = |t: &mut E2e| {
                t.keys("cmd-,");
                t.click("set-nav-remote");
                t.run(500);
            };
            looks(t, |t, look| {
                t.open_session("工作室 Mac mini/t2");
                t.until("the words", |t| t.text().contains("门口那排"));
                t.run(400);
                t.shot(&format!("chat-{look}"));
                page(t);
                t.shot(&format!("page-{look}"));
                t.click("remote-device-here");
                t.run(400);
                t.shot(&format!("open-{look}"));
                t.app(|app, _| app.cfg.relay = relay.address.clone());
                t.app(|app, cx| app.show_remote_page(cx));
                t.click("remote-offer");
                t.bounds("remote-copy-code");
                t.run(400);
                t.shot(&format!("code-{look}"));
                t.click("remote-cancel");
                let offer = Offer::make(&relay.address, "studio", None).unwrap();
                paste(t, &offer.invite.code());
                t.click("remote-add");
                t.bounds("remote-shown-digits");
                t.run(300);
                t.shot(&format!("digits-{look}"));
                t.click("remote-cancel");
                t.keys("escape");
                t.keys("cmd-n");
                t.click("new-on-there");
                t.run(300);
                t.shot(&format!("new-{look}"));
                t.keys("escape");
            });
        },
    );
}

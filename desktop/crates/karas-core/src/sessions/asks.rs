//! Agents that don't report what they do, such as Codex 0.155. herdr-core can't tell that one of them
//! asks something, and would type a message into the question, where its Enter approves a command. So
//! that is found here, from what they show.

use std::net::Shutdown;
use std::os::unix::net::UnixStream;
use std::sync::LazyLock;
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::time::Duration;

use anyhow::{Result, bail};
use regex::Regex;
use serde_json::{Value, json};

use crate::herdr::HerdrClient;
use crate::sessions::prompt::{blank_hc_notes, strip_ansi};
use crate::system::i18n::Trouble;

/// Why a message wasn't sent.
pub const ASKS: Trouble = Trouble(
    "it is waiting for your approval or an answer, and would take a message for that",
    "它正在等你批准或回答，发过去的消息会被当成回答",
);

/// How often a session is looked at while the core holds a message for it.
const LOOK: Duration = Duration::from_millis(40);

/// Codex has this in the title of its terminal while it asks. The mark blinks.
static RE_TITLE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\[ [!.] \] Action Required\b").expect("valid title regex"));
/// The keys a question names below its options.
static RE_KEYS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\benter to (?:confirm|continue|select|submit)\b|\besc to (?:cancel|go back)\b")
        .expect("valid keys regex")
});
static RE_CURSOR: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\s*[❯›]\s+\d{1,3}[.)]\s+\S").expect("valid cursor regex"));

/// Whether the program in a terminal, going by its record, never said what it does.
pub(crate) fn is_silent(terminal: &Value) -> bool {
    terminal["status"].is_null()
}

pub(crate) fn title_asks(title: &str) -> bool {
    RE_TITLE.is_match(title.trim())
}

/// Whether a question has the keyboard. It takes the place of the agent's input, so nothing is below
/// the keys it names. What an agent says, or someone is writing, has at least the input or a status
/// line below it.
pub fn screen_asks(screen: &str) -> bool {
    let clean = strip_ansi(screen);
    let lines: Vec<String> = clean.lines().map(|line| line.trim_end().to_string()).collect();
    let lines = blank_hc_notes(&lines);
    let mut up = lines.iter().rev().skip_while(|line| line.is_empty());
    up.next().is_some_and(|line| RE_KEYS.is_match(line))
        && up
            .skip_while(|line| line.is_empty())
            .take_while(|line| !line.is_empty())
            .any(|line| RE_CURSOR.is_match(line))
}

impl HerdrClient {
    pub(crate) fn asks_now(&self, address: &str) -> Result<bool> {
        let get = json!({ "terminal": address });
        let terminal = self.call("terminal.get", get, Duration::from_secs(5))?;
        if !is_silent(&terminal) {
            return Ok(false);
        }
        let title = terminal["title"].as_str().unwrap_or_default();
        Ok(title_asks(title) || screen_asks(&self.read_screen(address, 0)?))
    }

    /// Fails if the silent agent at `address` asks something.
    pub(crate) fn ensure_asks_nothing(&self, address: &str) -> Result<()> {
        if self.asks_now(address)? {
            bail!(ASKS);
        }
        Ok(())
    }

    /// Does what `send` does with a connection, unless the silent agent at `address` asks something.
    /// The core may hold a message for long before it types it, while someone types there or the
    /// agent starts. Hanging up until then takes the message back.
    pub(crate) fn unless_it_asks<T>(
        &self,
        address: &str,
        send: impl FnOnce(UnixStream) -> Result<T>,
    ) -> Result<T> {
        let line = self.connect()?;
        let held = line.try_clone()?;
        self.ensure_asks_nothing(address)?;
        let (sent, asked) = std::thread::scope(|scope| {
            let (done, over) = channel::<()>();
            let watch = scope.spawn(move || {
                while over.recv_timeout(LOOK) == Err(RecvTimeoutError::Timeout) {
                    if self.asks_now(address).unwrap_or(false) {
                        return held.shutdown(Shutdown::Both).is_ok();
                    }
                }
                false
            });
            let sent = send(line);
            drop(done);
            (sent, watch.join().unwrap_or(false))
        });
        if asked && sent.is_err() {
            bail!(ASKS);
        }
        sent
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::io::{BufRead, BufReader, Read, Write};
    use std::os::unix::net::UnixListener;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc::Receiver;

    use super::*;
    use crate::herdr::{Stop, snapshot_of};
    use crate::testing::Folder;

    // As Codex 0.155.1 draws them.
    const APPROVAL: &str = "• Running echo hi && echo there\n\n\n  Would you like to run the following command?\n\n  \
        Environment: local\n\n  Reason: probe\n\n  $ echo hi && echo there\n\n› 1. Yes, proceed (y)\n  \
        2. Yes, and don't ask again for commands that start with `echo hi` (p)\n  \
        3. No, and tell Codex what to do differently (esc)\n\n  Press enter to confirm or esc to cancel\n\n\n";
    const INPUT: &str = "\n\n› Ask Codex to do anything\n\n  gpt-6-astra default · ~/work · probe\n";

    #[test]
    fn a_question_is_told_from_talk_about_one() {
        let narrow = "  $ echo hi\n\n  1. Yes, proceed (y)\n› 2. Yes, and don't ask again for\n     commands that \
            start with `echo\n     hi` (p)\n\n  Press enter to confirm or esc to cance";
        let question = "  Question 1/1 (1 unanswered)\n  Which store should it use?\n\n  \
            › 1. SQLite (Recommended)  One file.\n    2. Redis                 A server.\n\n  \
            tab to add notes | enter to submit answer | esc to interrupt";
        let trust = "  Do you trust the contents of this directory?\n\n› 1. Yes, continue\n  2. No, quit\n\n  \
            Press enter to continue";
        let models = "  Select Model and Effort\n\n› 1. gpt-6-astra (default)  Our best.\n  2. gpt-5.5  Older.\n\n  \
            Press enter to confirm or esc to go back";
        for screen in [APPROVAL, narrow, question, trust, models] {
            assert!(screen_asks(screen), "{screen}");
        }

        let said = format!("• {}{INPUT}", APPROVAL.replace('›', " "));
        let quoted = format!("• It shows:\n\n{APPROVAL}{INPUT}");
        let list = format!("• Would you like to:\n\n  1. Keep it\n  2. Drop it\n\n  Tell me which.{INPUT}");
        let draft = "› 1. Yes\n  2. No\n\n  Press enter to confirm or esc to cancel\n\n  gpt-6-astra default · ~/work";
        let works = format!("› 1. do this\n\n\n• Working (2s • esc to interrupt){INPUT}");
        let bare = "› 1. do this\n  2. and that";
        for screen in [&said, &quoted, &list, draft, &works, bare, ""] {
            assert!(!screen_asks(screen), "{screen}");
        }
    }

    #[test]
    fn only_the_mark_codex_makes_in_a_title_counts() {
        assert!(title_asks("[ ! ] Action Required | probe | work"));
        assert!(title_asks("[ . ] Action Required | probe | work"));
        assert!(!title_asks("⠧ Action Required for the release | work"));

        let seen = |status: Value| {
            let title = "[ ! ] Action Required | work";
            let record = json!({
                "address": "t1", "agent": "codex", "state": "live", "status": status, "title": title,
            });
            let pane = snapshot_of(&[record], &Value::Null, Vec::new()).panes.remove(0);
            (pane.status, pane.blocked_kind)
        };
        assert_eq!(seen(Value::Null), ("blocked".to_string(), "question".to_string()));
        assert_eq!(seen(json!({ "state": "working" })), ("working".to_string(), String::new()));
    }

    /// A core that holds messages, as the real one does while someone types in the terminal. Gives
    /// what it typed once the connection of a message is over, and the folder its socket is in.
    pub(crate) fn holding(asks: Arc<AtomicBool>, status: Value) -> (HerdrClient, Receiver<bool>, Folder) {
        let folder = Folder::new();
        let socket = folder.join("s");
        let listener = UnixListener::bind(&socket).unwrap();
        let (tell, told) = channel();
        std::thread::spawn(move || {
            for mut stream in listener.incoming().flatten() {
                let (asks, status, tell) = (asks.clone(), status.clone(), tell.clone());
                std::thread::spawn(move || {
                    let mut line = String::new();
                    if BufReader::new(stream.try_clone().unwrap()).read_line(&mut line).unwrap() == 0 {
                        return;
                    }
                    let request: Value = serde_json::from_str(&line).unwrap();
                    let result = match request["method"].as_str().unwrap() {
                        "terminal.get" => {
                            json!({ "address": "t1", "agent": "codex", "state": "live", "status": status })
                        }
                        "terminal.read" if asks.load(Ordering::Relaxed) => json!({ "text": APPROVAL }),
                        "terminal.read" => json!({ "text": INPUT }),
                        _ => {
                            asks.store(true, Ordering::Relaxed);
                            stream.set_read_timeout(Some(Duration::from_millis(600))).unwrap();
                            let hung_up = stream.read(&mut [0]).is_ok_and(|n| n == 0);
                            tell.send(!hung_up).unwrap();
                            json!({ "turn": 3 })
                        }
                    };
                    let _ = writeln!(stream, "{}", json!({ "id": request["id"], "result": result }));
                });
            }
        });
        (HerdrClient::new(socket), told, folder)
    }

    #[test]
    fn a_message_is_taken_back_when_a_question_comes_up_before_it_is_typed() {
        let (client, typed, _folder) = holding(Arc::default(), Value::Null);
        let err = client.send_text("t1", "hello").unwrap_err();
        assert!(err.is::<Trouble>(), "{err:#}");
        assert!(!typed.recv().unwrap(), "it answered the question");

        // One that says what it does is left to the core.
        let (client, typed, _folder) = holding(Arc::default(), json!({ "state": "idle" }));
        assert_eq!(client.send_text("t1", "hello").unwrap(), 3);
        assert!(typed.recv().unwrap());
    }

    #[test]
    fn nothing_is_typed_or_pasted_into_a_question() {
        let (client, typed, _folder) = holding(Arc::new(true.into()), Value::Null);
        assert!(client.send_text("t1", "hello").unwrap_err().is::<Trouble>());
        let stop = Stop::default();
        let pasted = client.type_to("t1", &stop).and_then(|mut to| to.paste_media(&["'a.png'".into()]));
        assert!(pasted.unwrap_err().is::<Trouble>());
        assert!(typed.try_recv().is_err());
    }
}

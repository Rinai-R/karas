//! herdr-core on this computer: finding it, starting it, installing and updating it with its own
//! installer and updater. Karas doesn't carry a core: sessions belong to the one every client
//! shares, and it outlives them all.

use std::env::consts::EXE_SUFFIX;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::herdr::{HerdrClient, session_socket};
use crate::platform::{command, core_dir, core_installer, core_start, end_all, set_apart};

const RELEASES: &str = "https://releases.herdr.dev";
/// The protocol generation Karas speaks.
const GENERATION: u64 = 1;
/// What Karas calls. A core without one of these is too old for it.
pub const METHODS: &[&str] = &[
    "terminal.list",
    "terminal.get",
    "terminal.run",
    "terminal.attach",
    "terminal.read",
    "terminal.send",
    "terminal.keys",
    "terminal.interrupt",
    "terminal.kill",
    "terminal.label",
    "terminal.put",
    "doc.get",
    "doc.set",
    "events.subscribe",
];
const START_LIMIT: Duration = Duration::from_secs(30);
const ANSWER_LIMIT: Duration = Duration::from_secs(15);
const DOWNLOAD_LIMIT: Duration = Duration::from_secs(300);

/// Whether a running core and this Karas can work together.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum CoreFit {
    #[default]
    Fits,
    TooOld,
    TooNew,
}

impl CoreFit {
    pub fn of(hello: &Value) -> Self {
        if hello["generation"].as_u64().unwrap_or(0) > GENERATION {
            return Self::TooNew;
        }
        let has = |method: &&str| {
            hello["methods"].as_array().is_some_and(|all| all.iter().any(|m| m == *method))
        };
        if METHODS.iter().all(has) { Self::Fits } else { Self::TooOld }
    }
}

/// Whether the core Karas talks to is one it may start. A socket given to it is someone else's.
pub fn is_ours() -> bool {
    std::env::var_os("HC_TERMINAL_SOCKET")
        .is_none_or(|given| given.is_empty() || session_socket().as_deref() == Some(Path::new(&given)))
}

/// The installed herdr-core. Some window managers ship another program called `hc`.
pub fn find() -> Option<PathBuf> {
    // As in Herdr: replaces every place to look.
    let dirs: Vec<PathBuf> = match std::env::var_os("HERDR_CORE_DIRS") {
        Some(dirs) => std::env::split_paths(&dirs).collect(),
        None => {
            let path = std::env::var_os("PATH").unwrap_or_default();
            std::env::split_paths(&path).chain(usual_dirs()).collect()
        }
    };
    dirs.iter()
        .flat_map(|dir| ["herdr-core", "hc"].map(|name| dir.join(format!("{name}{EXE_SUFFIX}"))))
        .filter(|bin| bin.is_absolute() && bin.is_file())
        .find(|bin| {
            let mut version = command(bin);
            version.arg("--version");
            run(version, Duration::from_secs(5)).is_ok_and(|said| said.starts_with("hc "))
        })
}

/// Where installers put it. An app opened from the Dock doesn't get the shell's PATH.
fn usual_dirs() -> Vec<PathBuf> {
    let mut dirs = vec![PathBuf::from("/opt/homebrew/bin"), PathBuf::from("/usr/local/bin")];
    if let Some(home) = crate::platform::home_dir() {
        dirs.insert(0, home.join(".local/bin"));
        dirs.extend(
            [".local/share/mise/shims", ".nix-profile/bin", ".cargo/bin"].map(|dir| home.join(dir)),
        );
    }
    dirs.extend(core_dir());
    dirs
}

/// Starts the installed core and waits until it answers.
pub fn start() -> Result<HerdrClient, String> {
    let bin = find().ok_or("herdr-core isn't installed")?;
    if core_start(&bin).is_none_or(|login| run(login, START_LIMIT).is_err()) {
        // A broken shell profile must not keep the core down.
        let mut direct = command(&bin);
        direct.args(["server", "start"]);
        run(direct, START_LIMIT)?;
    }
    answering()
}

/// Installs the latest core with its own installer, which checks what it downloads, and starts it.
pub fn install() -> Result<HerdrClient, String> {
    let releases = std::env::var("HERDR_RELEASES_URL").unwrap_or_else(|_| RELEASES.to_string());
    run(core_installer(&releases), DOWNLOAD_LIMIT)?;
    start()
}

/// Updates the core to its latest release. Programs in its terminals keep running.
pub fn update() -> Result<HerdrClient, String> {
    let mut update = command(find().ok_or("herdr-core isn't installed")?);
    update.args(["update", "--json"]);
    run(update, DOWNLOAD_LIMIT)?;
    answering()
}

fn answering() -> Result<HerdrClient, String> {
    let end = Instant::now() + ANSWER_LIMIT;
    loop {
        if let Some(client) = HerdrClient::connect_default()
            && client.call("hello", json!({}), Duration::from_secs(2)).is_ok()
        {
            return Ok(client);
        }
        if Instant::now() > end {
            return Err("herdr-core started but doesn't answer".to_string());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Runs a command to its end. Returns what it printed, or why it failed.
pub(crate) fn run(mut command: Command, limit: Duration) -> Result<String, String> {
    let name = command.get_program().to_string_lossy().into_owned();
    // What only concerns this process and the terminal it was started in: a core would pass it
    // on to every session.
    const OWN: &[&str] = &["HC_TERMINAL_ID", "HC_TERMINAL_SOCKET", "HC_SCOPE", "KARAS_CONFIG_HOME", "KARAS_LANG"];
    /// An AppImage sets these for itself. With the last, zsh tells programs a wrong name.
    const OF_IMAGE: &[&str] = &["APPDIR", "APPIMAGE", "OWD", "ARGV0"];
    for own in OWN.iter().chain(OF_IMAGE) {
        command.env_remove(own);
    }
    command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    set_apart(&mut command);
    let mut child = command.spawn().map_err(|err| format!("cannot run {name}: {err}"))?;
    let out = child.stdout.take().map(read_all);
    let err = child.stderr.take().map(read_all);
    let end = Instant::now() + limit;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < end => std::thread::sleep(Duration::from_millis(20)),
            _ => {
                end_all(&mut child);
                let _ = child.wait();
                return Err(format!("{name} took longer than {} s", limit.as_secs()));
            }
        }
    };
    // A core it started may still hold the pipes.
    let text = |pipe: Option<Receiver<String>>| {
        pipe.and_then(|p| p.recv_timeout(Duration::from_secs(1)).ok()).unwrap_or_default()
    };
    if status.success() {
        return Ok(text(out));
    }
    Err(reason(&text(err)).unwrap_or_else(|| format!("{name} failed ({status})")))
}

fn read_all(mut pipe: impl Read + Send + 'static) -> Receiver<String> {
    let (send, receive) = mpsc::channel();
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = pipe.read_to_end(&mut bytes);
        let _ = send.send(String::from_utf8_lossy(&bytes).into_owned());
    });
    receive
}

/// The last thing a failed command said. hc says it as JSON.
fn reason(stderr: &str) -> Option<String> {
    let line = stderr.lines().rev().map(str::trim).find(|line| !line.is_empty())?;
    let said: Value = serde_json::from_str(line).unwrap_or_default();
    let Some(message) = said.pointer("/error/message").and_then(Value::as_str) else {
        return Some(line.to_string());
    };
    Some(match said.pointer("/error/hint").and_then(Value::as_str) {
        Some(hint) if !hint.is_empty() => format!("{message} ({hint})"),
        _ => message.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_core_has_to_know_what_karas_calls() {
        let hello = |generation: u64, methods: &[&str]| {
            CoreFit::of(&json!({ "generation": generation, "methods": methods }))
        };
        assert_eq!(hello(1, METHODS), CoreFit::Fits);
        assert_eq!(hello(1, &METHODS[1..]), CoreFit::TooOld);
        assert_eq!(hello(2, METHODS), CoreFit::TooNew);
    }

    #[test]
    fn a_failure_is_told_in_words() {
        let json = r#"{"error":{"message":"belongs to Homebrew","hint":"brew upgrade herdr-core"}}"#;
        assert_eq!(reason(json).unwrap(), "belongs to Homebrew (brew upgrade herdr-core)");
        assert_eq!(reason("noise\nhc: download failed\n\n").unwrap(), "hc: download failed");
    }
}

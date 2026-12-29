//! Follows herdr-core over one connection, on which it tells every change to its terminals and
//! documents. What it told is kept in order, so nothing older ever replaces something newer.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use serde_json::{Value, json};

use crate::herdr::{HerdrClient, HerdrSnapshot, detect_installed_agents, snapshot_of};

/// The core says something at least every 15 seconds. After this long without it is gone.
const SILENCE: Duration = Duration::from_secs(40);
const RETRY: Duration = Duration::from_millis(500);
/// How long what is installed on this machine is taken as known.
const AGENTS_KNOWN_FOR: Duration = Duration::from_secs(10);

#[derive(Debug, Clone)]
pub enum Update {
    /// A core answers now, maybe another one than before.
    Connected(HerdrClient),
    /// The sessions, whenever something about them that is shown has changed.
    Sessions(HerdrSnapshot),
    /// This document changed; without a name, any of them may have.
    Doc(Option<String>),
    Lost,
}

/// The core's terminals, as its last snapshot and the events since then tell them.
#[derive(Debug, Default)]
struct Records {
    /// The last event that is in here.
    seq: u64,
    terminals: Vec<Value>,
}

#[derive(Debug, Default, PartialEq, Eq)]
struct Change {
    terminals: bool,
    docs: Vec<Option<String>>,
}

impl Records {
    fn new(snapshot: &Value) -> Self {
        Self {
            seq: snapshot["seq"].as_u64().unwrap_or(0),
            terminals: snapshot["terminals"].as_array().cloned().unwrap_or_default(),
        }
    }

    fn take(&mut self, message: &Value, change: &mut Change) {
        let params = &message["params"];
        match message["method"].as_str() {
            // It told more than was read in time, and starts over.
            Some("missed") => {
                *self = Self::new(params);
                change.terminals = true;
                change.docs.push(None);
            }
            Some("event") => {
                let seq = params["seq"].as_u64().unwrap_or(0);
                if seq <= self.seq {
                    return;
                }
                self.seq = seq;
                if params["type"] == "doc" {
                    change.docs.push(params["data"]["name"].as_str().map(str::to_string));
                } else {
                    change.terminals |= self.apply(params);
                }
            }
            _ => {}
        }
    }

    /// Applies one event as the core's schema says. False if it changed nothing here.
    fn apply(&mut self, event: &Value) -> bool {
        let (kind, address) = (event["type"].as_str().unwrap_or_default(), &event["terminal"]);
        let data = &event["data"];
        let at = self.terminals.iter().position(|t| t["address"] == *address);
        let whole = match kind {
            "created" | "restarted" => Some(data),
            "labels" => data.get("record"),
            _ => None,
        };
        if let Some(record) = whole {
            match at {
                Some(i) => self.terminals[i] = record.clone(),
                None => self.terminals.push(record.clone()),
            }
            return true;
        }
        let Some(i) = at else { return false };
        if kind == "removed" {
            self.terminals.remove(i);
            return true;
        }
        let terminal = &mut self.terminals[i];
        let fields: &[&str] = match kind {
            "finished" | "lost" => &["reason", "exit_code", "signal", "finished_ms"],
            "status" => &["status", "records", "reported"],
            "turn" => &["turn"],
            "title" => &["title"],
            "labels" => &["labels"],
            "keep" => &["keep"],
            "size" => &["cols", "rows"],
            "foreground" => &[],
            _ => return false,
        };
        for field in fields {
            terminal[*field] = data[*field].clone();
        }
        match kind {
            "finished" | "lost" => {
                terminal["state"] = json!(if kind == "lost" { "live" } else { "finished" });
                terminal["foreground"] = Value::Null;
            }
            // An older core on another machine doesn't tell when.
            "status" if !data["status_ms"].is_null() => {
                terminal["status_ms"] = data["status_ms"].clone();
            }
            "foreground" => terminal["foreground"] = data.clone(),
            _ => {}
        }
        true
    }
}

/// Tells `on_update` everything that happens, on a thread of its own, until it returns false.
/// Connects again whenever the core is gone, or another one has taken its place.
pub fn follow(on_update: impl FnMut(Update) -> bool + Send + 'static) -> Result<()> {
    follow_with(HerdrClient::connect_default, on_update)
}

fn follow_with(
    find: impl Fn() -> Option<HerdrClient> + Send + 'static,
    mut on_update: impl FnMut(Update) -> bool + Send + 'static,
) -> Result<()> {
    std::thread::Builder::new()
        .name("herdr-events".into())
        .spawn(move || {
            let mut told_lost = false;
            loop {
                let mut connected = false;
                if let Some(client) = find() {
                    let done = run(&client, &mut |update| {
                        connected = true;
                        on_update(update)
                    });
                    match done {
                        Ok(()) => return,
                        Err(err) => log::warn!("herdr-core is gone: {err:#}"),
                    }
                }
                if (connected || !told_lost) && !on_update(Update::Lost) {
                    return;
                }
                told_lost = true;
                std::thread::sleep(RETRY);
            }
        })
        .context("failed to start the thread that follows herdr-core")?;
    Ok(())
}

/// Follows one core until it is gone. `Ok` when nobody listens anymore.
fn run(client: &HerdrClient, on_update: &mut dyn FnMut(Update) -> bool) -> Result<()> {
    let hello = client.call("hello", json!({}), Duration::from_secs(5))?;
    let version = hello["version"].as_str().unwrap_or("of unknown version");
    log::info!("herdr-core {version} answers at {}", client.socket().display());
    let mut stream = UnixStream::connect(client.socket())?;
    stream.set_read_timeout(Some(SILENCE))?;
    let request = json!({ "jsonrpc": "2.0", "id": 1, "method": "events.subscribe", "params": {} });
    writeln!(stream, "{request}")?;
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    let mut read = |reader: &mut BufReader<UnixStream>| -> Result<Value> {
        line.clear();
        if reader.read_line(&mut line)? == 0 {
            bail!("herdr-core closed the connection");
        }
        Ok(serde_json::from_str(&line)?)
    };

    let reply = read(&mut reader)?;
    if !reply["error"].is_null() {
        // Too old to tell what changes. Its sessions are still shown, with what to do about it.
        let mut going = on_update(Update::Connected(client.clone()));
        while going {
            going = on_update(Update::Sessions(client.fetch_snapshot()?));
            std::thread::sleep(Duration::from_secs(2));
        }
        return Ok(());
    }
    let mut records = Records::new(&reply["result"]);
    let mut agents = (detect_installed_agents(), Instant::now());
    let mut shown = snapshot_of(&records.terminals, &hello, agents.0.clone());
    for update in [
        Update::Connected(client.clone()),
        Update::Sessions(shown.clone()),
        Update::Doc(None),
    ] {
        if !on_update(update) {
            return Ok(());
        }
    }
    loop {
        let mut change = Change::default();
        records.take(&read(&mut reader)?, &mut change);
        // What came together is told together.
        while reader.buffer().contains(&b'\n') {
            records.take(&read(&mut reader)?, &mut change);
        }
        if agents.1.elapsed() > AGENTS_KNOWN_FOR {
            agents = (detect_installed_agents(), Instant::now());
            change.terminals = true;
        }
        if change.terminals {
            let now = snapshot_of(&records.terminals, &hello, agents.0.clone());
            // Much of what it tells, like the size, isn't shown.
            if now != shown {
                shown = now;
                if !on_update(Update::Sessions(shown.clone())) {
                    return Ok(());
                }
            }
        }
        for name in change.docs {
            if !on_update(Update::Doc(name)) {
                return Ok(());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::net::UnixListener;
    use std::sync::mpsc;

    use super::*;

    fn event(seq: u64, kind: &str, data: Value) -> Value {
        let params = json!({ "seq": seq, "type": kind, "terminal": "t1", "data": data });
        json!({ "jsonrpc": "2.0", "method": "event", "params": params })
    }

    fn terminal(address: &str) -> Value {
        json!({ "address": address, "argv": ["omp"], "state": "live", "turn": 0, "cwd": "/w" })
    }

    #[test]
    fn events_are_applied_in_order_and_never_older_than_the_snapshot() {
        let mut records = Records::new(&json!({ "seq": 5, "terminals": [terminal("t1")] }));
        let mut take = |message: Value| {
            let mut change = Change::default();
            records.take(&message, &mut change);
            (change.terminals, change.docs, records.terminals.clone())
        };
        assert!(!take(event(5, "title", json!({ "title": "old" }))).0);
        assert_eq!(take(event(6, "title", json!({ "title": "new" }))).2[0]["title"], "new");
        let status = json!({ "status": { "state": "working" }, "records": {}, "status_ms": 9 });
        let (_, _, now) = take(event(7, "status", status));
        assert_eq!((&now[0]["status"]["state"], &now[0]["status_ms"]), (&json!("working"), &json!(9)));

        let (_, _, now) = take(event(8, "lost", json!({ "reason": "signaled", "signal": 9 })));
        assert_eq!((&now[0]["state"], &now[0]["signal"]), (&json!("live"), &json!(9)));
        let (_, _, now) = take(event(9, "finished", json!({ "reason": "exited", "exit_code": 7 })));
        assert_eq!((&now[0]["state"], &now[0]["exit_code"]), (&json!("finished"), &json!(7)));

        let doc = event(10, "doc", json!({ "name": "karas.topics", "version": 3 }));
        assert_eq!(take(doc).1, [Some("karas.topics".to_string())]);
        assert!(take(event(11, "removed", json!({}))).2.is_empty());

        let missed = json!({ "seq": 20, "terminals": [terminal("t2"), terminal("t3")] });
        let (changed, docs, now) = take(json!({ "method": "missed", "params": missed }));
        assert!(changed && docs == [None] && now.len() == 2);
        assert!(!take(event(20, "removed", json!({}))).0);
    }

    #[test]
    fn a_core_that_comes_back_is_followed_again() {
        let path = std::env::temp_dir().join(format!("karas-{}.sock", uuid::Uuid::new_v4()));
        // Answers `hello`, then tells what `lines` says to whoever subscribes, and hangs up.
        let serve = |listener: UnixListener, terminals: Value, lines: Vec<Value>| {
            std::thread::spawn(move || {
                for stream in listener.incoming().take(2) {
                    let mut stream = stream.unwrap();
                    let mut request = String::new();
                    BufReader::new(stream.try_clone().unwrap()).read_line(&mut request).unwrap();
                    let request: Value = serde_json::from_str(&request).unwrap();
                    let subscribes = request["method"] == "events.subscribe";
                    let result = json!({ "seq": 1, "terminals": terminals, "core": { "name": "m" } });
                    writeln!(stream, "{}", json!({ "id": request["id"], "result": result })).unwrap();
                    for line in lines.iter().filter(|_| subscribes) {
                        writeln!(stream, "{line}").unwrap();
                    }
                }
            })
        };
        let title = |seq, title: &str| event(seq, "title", json!({ "title": title }));
        let first = serve(
            UnixListener::bind(&path).unwrap(),
            json!([terminal("t1")]),
            vec![title(2, "π ⠹ Task"), title(3, "π ⠸ Task")],
        );
        let (tx, rx) = mpsc::channel();
        let socket = path.clone();
        follow_with(
            move || socket.exists().then(|| HerdrClient::new(socket.clone())),
            move |update| tx.send(update).is_ok(),
        )
        .unwrap();
        let mut heard = Vec::new();
        let until_lost = |heard: &mut Vec<String>| loop {
            match rx.recv_timeout(Duration::from_secs(10)).unwrap() {
                Update::Sessions(snapshot) => heard.extend(
                    snapshot.panes.iter().map(|p| format!("{} {}", p.address, p.conversation_title())),
                ),
                Update::Lost => return,
                _ => {}
            }
        };
        until_lost(&mut heard);
        first.join().unwrap();
        std::fs::remove_file(&path).unwrap();
        let second = serve(UnixListener::bind(&path).unwrap(), json!([terminal("t2")]), Vec::new());
        until_lost(&mut heard);
        second.join().unwrap();
        let _ = std::fs::remove_file(&path);
        // The spinner turning in the title is nothing new.
        assert_eq!(heard.first().unwrap(), "t1 omp");
        assert_eq!(heard.iter().filter(|h| *h == "t1 Task").count(), 1);
        assert_eq!(heard.last().unwrap(), "t2 omp");
    }
}

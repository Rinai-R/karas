//! The phones this computer is paired with: kept across restarts, reachable while Karas runs, and
//! undone one by one.

use std::path::PathBuf;
use std::sync::{Arc, Weak};

use anyhow::{Context, Result};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use tokio::runtime::{Builder, Handle};
use tokio::task::AbortHandle;

use super::link::{Host, Request, State, serve};
use super::pairing::{Binding, Refusal, Tokens, Trouble, forget};
use crate::config::write_file_atomic;

/// What a phone gets to work with.
pub trait Service: Send + Sync + 'static {
    /// Runs on the thread of the connections, so it must not take long.
    fn asked(&self, phones: &Phones, phone: &str, request: Request);
}

/// A paired phone, as the settings show it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Phone {
    pub id: String,
    /// What it calls itself, empty until it first connected.
    pub name: String,
    pub relay: String,
    pub paired_ms: i64,
    pub state: State,
}

/// A pairing as it is on disk. The file is only for the user to read: it has the keys.
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Record {
    #[serde(default)]
    name: String,
    paired_ms: i64,
    binding: Binding,
}

struct Entry {
    record: Record,
    state: State,
    task: AbortHandle,
}

impl Entry {
    fn id(&self) -> &str {
        &self.record.binding.peer.device_id
    }
}

struct Inner {
    dir: PathBuf,
    entries: Mutex<Vec<Entry>>,
    service: Arc<dyn Service>,
    changed: Box<dyn Fn() + Send + Sync>,
    connections: Handle,
    /// Ends the thread of the connections when it is dropped.
    _running: tokio::sync::oneshot::Sender<()>,
    /// The relay takes a computer once, so a second Karas would only cut off the first.
    _lock: std::fs::File,
}

#[derive(Clone)]
pub struct Phones(Arc<Inner>);

impl Phones {
    /// Makes this computer reachable for the phones whose pairings are in `dir`, unless another
    /// Karas does that already. `changed` is told whenever `list` would say something else, on any
    /// thread.
    pub fn open(
        dir: PathBuf,
        service: Arc<dyn Service>,
        changed: impl Fn() + Send + Sync + 'static,
    ) -> Result<Self> {
        std::fs::create_dir_all(&dir)?;
        let lock = std::fs::File::create(dir.with_extension("lock"))?;
        lock.try_lock().context(Trouble(
            "phones connect to another Karas that is open",
            "手机正连接着另一个打开的 Karas",
        ))?;
        let runtime = Builder::new_current_thread().enable_all().build()?;
        let connections = runtime.handle().clone();
        let (running, ended) = tokio::sync::oneshot::channel::<()>();
        std::thread::Builder::new()
            .name("phones".into())
            .spawn(move || {
                let _ = runtime.block_on(ended);
                runtime.shutdown_background();
            })
            .context("failed to start the thread that talks to phones")?;
        let phones = Self(Arc::new(Inner {
            dir,
            entries: Mutex::default(),
            service,
            changed: Box::new(changed),
            connections,
            _running: running,
            _lock: lock,
        }));
        for record in phones.0.read_records() {
            phones.start(record);
        }
        Ok(phones)
    }

    pub fn list(&self) -> Vec<Phone> {
        let entries = self.0.entries.lock();
        let phone = |entry: &Entry| Phone {
            id: entry.id().to_string(),
            name: entry.record.name.clone(),
            relay: entry.record.binding.server.clone(),
            paired_ms: entry.record.paired_ms,
            state: entry.state,
        };
        entries.iter().map(phone).collect()
    }

    pub fn add(&self, binding: Binding) -> Result<()> {
        // They are listed by it, so no two may have the same.
        let last = self.list().last().map_or(0, |phone| phone.paired_ms);
        let paired_ms = chrono::Utc::now().timestamp_millis().max(last + 1);
        let record = Record { name: String::new(), paired_ms, binding };
        self.0.write(&record)?;
        self.start(record);
        (self.0.changed)();
        Ok(())
    }

    /// The phone tells what it is called.
    pub fn rename(&self, id: &str, name: &str) -> Result<()> {
        let name: String = name.trim().chars().filter(|c| !c.is_control()).take(60).collect();
        {
            let mut entries = self.0.entries.lock();
            let entry = entries.iter_mut().find(|entry| entry.id() == id);
            let Some(entry) = entry.filter(|entry| entry.record.name != name) else {
                return Ok(());
            };
            entry.record.name = name;
            // Still locked, as nothing newer may be there by the time this is written.
            self.0.write(&entry.record)?;
        }
        (self.0.changed)();
        Ok(())
    }

    /// Undoes a pairing. The phone is cut off right away, whether the relay can be told or not.
    /// Asks the relay, so call it off the main thread.
    pub fn remove(&self, id: &str) -> Result<()> {
        let entry = {
            let mut entries = self.0.entries.lock();
            let Some(at) = entries.iter().position(|entry| entry.id() == id) else { return Ok(()) };
            // First, so that it isn't back after a restart if that fails.
            let path = self.0.dir.join(file_name(id));
            std::fs::remove_file(&path)
                .with_context(|| format!("failed to remove {}", path.display()))?;
            entries.remove(at)
        };
        entry.task.abort();
        (self.0.changed)();
        match forget(&entry.record.binding) {
            // The relay ended it before.
            Err(Refusal::Revoked | Refusal::Unauthorized | Refusal::Refused(404)) | Ok(()) => {}
            Err(why) => log::warn!("a phone is removed here, but the relay wasn't told: {why}"),
        }
        Ok(())
    }

    fn start(&self, record: Record) {
        let id = record.binding.peer.device_id.clone();
        let host = PhoneHost { phones: Arc::downgrade(&self.0), id };
        let binding = record.binding.clone();
        // Its first state must find it here.
        let mut entries = self.0.entries.lock();
        let task = self.0.connections.spawn(serve(binding, Arc::new(host))).abort_handle();
        entries.push(Entry { record, state: State::Connecting, task });
    }
}

impl Inner {
    fn read_records(&self) -> Vec<Record> {
        let Ok(files) = std::fs::read_dir(&self.dir) else { return Vec::new() };
        let mut records: Vec<Record> = files
            .flatten()
            .map(|file| file.path())
            .filter(|path| path.extension().is_some_and(|ext| ext == "json"))
            .filter_map(|path| {
                let read = || -> Result<Record> { Ok(serde_json::from_slice(&std::fs::read(&path)?)?) };
                read().inspect_err(|_| log::warn!("{} isn't a pairing", path.display())).ok()
            })
            .collect();
        records.sort_by_key(|record| record.paired_ms);
        records
    }

    fn write(&self, record: &Record) -> Result<()> {
        let name = file_name(&record.binding.peer.device_id);
        write_file_atomic(&self.dir, &name, &serde_json::to_vec(record)?)?;
        Ok(())
    }
}

/// Ids come from the relay, and must not lead anywhere else.
fn file_name(id: &str) -> String {
    let safe = |c: char| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' };
    format!("{}.json", id.chars().map(safe).collect::<String>())
}

struct PhoneHost {
    phones: Weak<Inner>,
    id: String,
}

impl PhoneHost {
    /// Changes what is known of the phone, unless it was removed meanwhile.
    fn change<R>(&self, change: impl FnOnce(&Inner, &mut Entry) -> R) -> Option<R> {
        let inner = self.phones.upgrade()?;
        let mut entries = inner.entries.lock();
        let entry = entries.iter_mut().find(|entry| entry.id() == self.id)?;
        Some(change(&inner, entry))
    }
}

impl Host for PhoneHost {
    fn keep(&self, tokens: &Tokens) -> Result<()> {
        let kept = self.change(|inner, entry| {
            entry.record.binding.tokens = tokens.clone();
            inner.write(&entry.record)
        });
        kept.context("the phone was removed")?
    }

    fn state(&self, state: State) {
        let old = self.change(|_, entry| std::mem::replace(&mut entry.state, state));
        if old.is_some_and(|old| old != state)
            && let Some(inner) = self.phones.upgrade()
        {
            (inner.changed)();
        }
    }

    fn asked(&self, request: Request) {
        if let Some(inner) = self.phones.upgrade() {
            let service = inner.service.clone();
            service.asked(&Phones(inner), &self.id, request);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Nothing;

    impl Service for Nothing {
        fn asked(&self, _: &Phones, _: &str, _: Request) {}
    }

    fn binding(peer: &str) -> Binding {
        serde_json::from_value(serde_json::json!({
            // Nothing listens there.
            "server": "http://127.0.0.1:9",
            "local": { "deviceId": "mac", "identityKey": "k", "privateKey": "secret" },
            "peer": { "deviceId": peer, "identityKey": "k" },
            "tokens": {
                "accessToken": "a", "accessTokenExpiresAt": i64::MAX,
                "refreshToken": "r", "refreshTokenExpiresAt": i64::MAX,
            },
        }))
        .unwrap()
    }

    #[test]
    fn pairings_last_until_they_are_undone() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("karas-phones-{}", uuid::Uuid::new_v4()));
        let open = || Phones::open(dir.clone(), Arc::new(Nothing), || {}).unwrap();
        let names = |phones: &Phones| phones.list().into_iter().map(|p| p.name).collect::<Vec<_>>();
        // A connection may be telling its state right now.
        let close = |phones: Phones| {
            let left = Arc::downgrade(&phones.0);
            drop(phones);
            while left.strong_count() > 0 {
                std::thread::yield_now();
            }
        };
        let phones = open();
        phones.add(binding("one")).unwrap();
        phones.add(binding("../two")).unwrap();
        phones.rename("one", " Pixel\n ").unwrap();
        assert_eq!(names(&phones), ["Pixel", ""]);
        let files: Vec<_> = std::fs::read_dir(&dir).unwrap().map(|f| f.unwrap().path()).collect();
        assert_eq!(files.len(), 2, "{files:?}");
        for file in &files {
            assert_eq!(std::fs::metadata(file).unwrap().permissions().mode() & 0o777, 0o600);
        }
        close(phones);

        let phones = open();
        assert_eq!(names(&phones), ["Pixel", ""]);
        // Two would push each other off the relay again and again.
        assert!(Phones::open(dir.clone(), Arc::new(Nothing), || {}).is_err());
        phones.remove("one").unwrap();
        // New credentials that arrive late don't bring it back.
        let late = PhoneHost { phones: Arc::downgrade(&phones.0), id: "one".into() };
        assert!(late.keep(&binding("one").tokens).is_err());
        close(phones);
        assert_eq!(open().list().iter().map(|p| p.id.as_str()).collect::<Vec<_>>(), ["../two"]);
        std::fs::remove_dir_all(&dir).unwrap();
        std::fs::remove_file(dir.with_extension("lock")).unwrap();
    }
}

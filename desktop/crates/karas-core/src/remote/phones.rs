//! The phones and other computers that may work with this one: kept across restarts, reachable
//! while Karas runs, and undone one by one. What each may do is decided here alone.

use std::path::PathBuf;
use std::sync::{Arc, Weak};

use anyhow::{Context, Result};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use tokio::runtime::{Builder, Handle};
use tokio::sync::watch;
use tokio::task::AbortHandle;

use super::direct::{self, Known};
use super::link::{Host, Request, State, serve};
use super::pairing::{Binding, Refusal, Tokens, forget};
use crate::system::config::write_file_atomic;
use crate::system::i18n::Trouble;
use crate::system::lock::Lock;

/// What a phone gets to work with.
pub trait Service: Send + Sync + 'static {
    /// Runs on the thread of the connections, so it must not take long.
    fn asked(&self, phones: &Phones, phone: &str, request: Request);
}

/// What a paired computer may be allowed to do beside what every paired device may: see the sessions,
/// write to them and start new ones. No pairing has any of it until the user says so here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Power {
    /// Run commands, and send and fetch code.
    Jobs,
}

impl Power {
    fn name(self) -> &'static str {
        match self {
            Self::Jobs => "jobs",
        }
    }
}

/// A paired phone or computer, as the settings show it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Phone {
    pub id: String,
    /// It is another computer.
    pub computer: bool,
    powers: Vec<String>,
    /// What it calls itself, empty until it first connected.
    pub name: String,
    pub relay: String,
    pub paired_ms: i64,
    pub state: State,
    /// It is connected without the relay.
    pub direct: bool,
}

impl Phone {
    pub fn may(&self, power: Power) -> bool {
        self.computer && self.powers.iter().any(|name| name == power.name())
    }
}

/// A pairing as it is on disk. The file is only for the user to read: it has the keys.
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Record {
    #[serde(default)]
    name: String,
    #[serde(default)]
    computer: bool,
    /// By name, so that a Karas that doesn't know one yet still reads the pairing.
    #[serde(default)]
    powers: Vec<String>,
    paired_ms: i64,
    binding: Binding,
}

struct Entry {
    record: Record,
    /// How it is with the relay.
    state: State,
    task: AbortHandle,
    /// How many connections it has that don't go through the relay, which end with this.
    direct: usize,
    until: watch::Sender<()>,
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
    /// The relay takes a computer once, so a second Karas would only cut off the first. It goes
    /// before `changed`, whose end tells that it is free.
    _lock: Lock,
    changed: Box<dyn Fn() + Send + Sync>,
    connections: Handle,
    /// The port phones on the same network connect to, once there are any.
    port: Mutex<Option<u16>>,
    /// Ends the thread of the connections when it is dropped.
    _running: tokio::sync::oneshot::Sender<()>,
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
        let lock = Lock::take(&dir.with_extension("lock"))?.context(Trouble(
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
            _lock: lock,
            changed: Box::new(changed),
            connections,
            port: Mutex::default(),
            _running: running,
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
            computer: entry.record.computer,
            powers: entry.record.powers.clone(),
            name: entry.record.name.clone(),
            relay: entry.record.binding.server.clone(),
            paired_ms: entry.record.paired_ms,
            state: if entry.direct > 0 { State::Connected } else { entry.state },
            direct: entry.direct > 0,
        };
        entries.iter().map(phone).collect()
    }

    /// `powers` only count should it turn out to be a computer.
    pub fn add(&self, binding: Binding, powers: &[Power]) -> Result<()> {
        // They are listed by it, so no two may have the same.
        let last = self.list().last().map_or(0, |phone| phone.paired_ms);
        let paired_ms = chrono::Utc::now().timestamp_millis().max(last + 1);
        let powers = powers.iter().map(|power| power.name().to_string()).collect();
        let record = Record { name: String::new(), computer: false, powers, paired_ms, binding };
        self.0.write(&record)?;
        self.start(record);
        (self.0.changed)();
        Ok(())
    }

    /// The port devices on the same network connect to, once there are any.
    pub fn port(&self) -> Option<u16> {
        *self.0.port.lock()
    }

    /// Where a phone on the same network can connect to.
    pub fn addresses(&self) -> Vec<String> {
        self.0.port.lock().map(direct::addresses).unwrap_or_default()
    }

    /// The device tells what it is called, and whether it is a computer.
    pub fn introduce(&self, id: &str, name: &str, computer: bool) -> Result<()> {
        let name: String = name.trim().chars().filter(|c| !c.is_control()).take(60).collect();
        self.change(id, |record| {
            // A computer that was only just opened may not know yet what it is called.
            let name = if name.is_empty() { record.name.clone() } else { name };
            let same = record.name == name && record.computer == computer;
            (record.name, record.computer) = (name, computer);
            !same
        })
    }

    /// Lets a computer do this or not, from its next request on. What it began already goes on.
    pub fn allow(&self, id: &str, power: Power, on: bool) -> Result<()> {
        self.change(id, |record| {
            let had = record.powers.len();
            record.powers.retain(|name| name != power.name());
            record.powers.extend(on.then(|| power.name().to_string()));
            record.powers.len() != had
        })
    }

    /// Changes what is kept of a device, if `change` says that there is something new.
    fn change(&self, id: &str, change: impl FnOnce(&mut Record) -> bool) -> Result<()> {
        {
            let mut entries = self.0.entries.lock();
            let Some(entry) = entries.iter_mut().find(|entry| entry.id() == id) else { return Ok(()) };
            let mut record = entry.record.clone();
            if !change(&mut record) {
                return Ok(());
            }
            // Still locked, as nothing newer may be there by the time this is written.
            self.0.write(&record)?;
            entry.record = record;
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

    /// Lets phones on the same network connect. Without that they still can through the relay.
    fn listen(&self) {
        let mut port = self.0.port.lock();
        if port.is_some() {
            return;
        }
        let known = Arc::downgrade(&self.0);
        let find = move |computer: &str, phone: &str| {
            let inner = known.upgrade()?;
            let entries = inner.entries.lock();
            let entry = entries.iter().find(|entry| {
                let binding = &entry.record.binding;
                binding.local.device_id == computer && binding.peer.device_id == phone
            })?;
            let host = PhoneHost { phones: known.clone(), id: phone.to_string() };
            (!matches!(entry.state, State::Over(_))).then(|| Known {
                binding: entry.record.binding.clone(),
                host: Arc::new(host),
                until: entry.until.subscribe(),
            })
        };
        let listening = direct::listen().and_then(|listener| {
            *port = Some(listener.local_addr()?.port());
            Ok(listener)
        });
        match listening {
            Ok(listener) => {
                self.0.connections.spawn(async move {
                    if let Err(err) = direct::serve(listener, Arc::new(find)).await {
                        log::warn!("phones only connect through the relay: {err:#}");
                    }
                });
            }
            Err(err) => log::warn!("phones only connect through the relay: {err:#}"),
        }
    }

    fn start(&self, record: Record) {
        self.listen();
        let id = record.binding.peer.device_id.clone();
        let host = PhoneHost { phones: Arc::downgrade(&self.0), id };
        let binding = record.binding.clone();
        // Its first state must find it here.
        let mut entries = self.0.entries.lock();
        let task = self.0.connections.spawn(serve(binding, Arc::new(host))).abort_handle();
        let until = watch::Sender::new(());
        entries.push(Entry { record, state: State::Connecting, task, direct: 0, until });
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
pub(super) fn file_name(id: &str) -> String {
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
        let old = self.change(|_, entry| {
            if matches!(state, State::Over(_)) {
                entry.until = watch::Sender::new(());
            }
            std::mem::replace(&mut entry.state, state)
        });
        if old.is_some_and(|old| old != state)
            && let Some(inner) = self.phones.upgrade()
        {
            (inner.changed)();
        }
    }

    fn direct(&self, on: bool) {
        let changed = self.change(|_, entry| {
            entry.direct = if on { entry.direct + 1 } else { entry.direct.saturating_sub(1) };
        });
        if changed.is_some()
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
    use crate::testing::Folder;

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

    /// Answers whatever is asked with the same words.
    struct Echo;

    impl Service for Echo {
        fn asked(&self, _: &Phones, _: &str, mut request: Request) {
            tokio::spawn(async move {
                request.next().await;
                request.say(&serde_json::json!("it answers"));
            });
        }
    }

    #[test]
    fn only_the_paired_phone_connects_directly_and_only_until_it_is_removed() {
        use super::super::noise::{Ends, Noise, Role, new_key};
        use super::super::streams::{Event, Message, Streams};
        use super::super::wire::{Limits, decode, decode_bytes, encode, encode_bytes};
        use serde_json::json;
        use tokio_tungstenite::tungstenite::{Message as Raw, connect};

        let (mac, phone, other) = (new_key().unwrap(), new_key().unwrap(), new_key().unwrap());
        let mut paired = binding("phone");
        paired.local.private_key = encode_bytes(&mac.0);
        paired.peer.identity_key = encode_bytes(&phone.1);
        let dir = Folder::new();
        let phones = Phones::open(dir.join("phones"), Arc::new(Echo), || {}).unwrap();
        assert!(phones.addresses().is_empty(), "nobody is paired yet");
        phones.add(paired, &[]).unwrap();
        let port = phones.0.port.lock().unwrap();

        let limits = Limits::default();
        let greet = |secret: &[u8]| {
            let ends = Ends {
                role: Role::Client,
                connection: "c",
                own_id: "phone",
                own_secret: secret,
                peer_id: "mac",
                peer_key: &mac.1,
            };
            let mut noise = Noise::new(&ends).unwrap();
            let (mut socket, _) = connect(format!("ws://127.0.0.1:{port}")).unwrap();
            let hello = json!({ "connectionId": "c", "hostDeviceId": "mac",
                "clientDeviceId": "phone", "data": encode_bytes(&noise.greet().unwrap()) });
            socket.send(Raw::text(encode("direct.hello", hello, limits).unwrap())).unwrap();
            (noise, socket)
        };
        let (_, mut stranger) = greet(&other.0);
        assert!(!matches!(stranger.read(), Ok(Raw::Text(_))), "a stranger got an answer");

        let (mut noise, mut socket) = greet(&phone.0);
        let mut next = || match socket.read() {
            Ok(Raw::Text(text)) => Some(decode(text.as_str(), limits).unwrap()),
            _ => None,
        };
        let ready = next().unwrap();
        assert_eq!(ready.kind, "direct.ready");
        noise.meet(&decode_bytes(ready.text("data").unwrap()).unwrap()).unwrap();
        assert!(next().is_some_and(|frame| frame.kind == "ping"));
        assert!(phones.list()[0].direct && phones.list()[0].state == State::Connected);

        let mut streams = Streams::new(Role::Client);
        let (id, open) = streams.open().unwrap();
        let ask = streams.say(id, &Message::Text("hi".into())).unwrap();
        for (counter, packet) in std::iter::once(open).chain(ask).enumerate() {
            let sealed = encode_bytes(&noise.encrypt(&packet).unwrap());
            let payload = json!({ "connectionId": "c", "targetDeviceId": "mac",
                "counter": counter, "ciphertext": sealed });
            socket.send(Raw::text(encode("relay", payload, limits).unwrap())).unwrap();
        }
        let mut next = || match socket.read() {
            Ok(Raw::Text(text)) => Some(decode(text.as_str(), limits).unwrap()),
            _ => None,
        };
        let said = loop {
            let frame = next().unwrap();
            if frame.kind != "relay" {
                continue;
            }
            let sealed = decode_bytes(frame.text("ciphertext").unwrap()).unwrap();
            if let Some(Event::Said(_, message)) =
                streams.receive(&noise.decrypt(&sealed).unwrap()).unwrap()
            {
                break message;
            }
        };
        assert_eq!(said, Message::Text("\"it answers\"".into()));

        phones.remove("phone").unwrap();
        while next().is_some() {}
        let (_, mut late) = greet(&phone.0);
        assert!(!matches!(late.read(), Ok(Raw::Text(_))), "it got in after it was removed");
    }

    #[test]
    fn pairings_last_until_they_are_undone() {
        use std::os::unix::fs::PermissionsExt;
        let folder = Folder::new();
        let dir = folder.join("phones");
        let open = || {
            let (held, ended) = std::sync::mpsc::channel::<()>();
            let changed = move || drop(held.clone());
            (Phones::open(dir.clone(), Arc::new(Nothing), changed).unwrap(), ended)
        };
        let names = |phones: &Phones| phones.list().into_iter().map(|p| p.name).collect::<Vec<_>>();
        // A connection may be telling its state right now, and then it is the one to end it all.
        let close = |phones: Phones, ended: std::sync::mpsc::Receiver<()>| {
            drop(phones);
            assert!(ended.recv().is_err());
        };
        let (phones, ended) = open();
        phones.add(binding("one"), &[]).unwrap();
        phones.add(binding("../two"), &[]).unwrap();
        phones.introduce("one", " Pixel\n ", false).unwrap();
        assert_eq!(names(&phones), ["Pixel", ""]);
        let files: Vec<_> = std::fs::read_dir(&dir).unwrap().map(|f| f.unwrap().path()).collect();
        assert_eq!(files.len(), 2, "{files:?}");
        for file in &files {
            assert_eq!(std::fs::metadata(file).unwrap().permissions().mode() & 0o777, 0o600);
        }
        close(phones, ended);

        let (phones, ended) = open();
        assert_eq!(names(&phones), ["Pixel", ""]);
        // Two would push each other off the relay again and again.
        assert!(Phones::open(dir.clone(), Arc::new(Nothing), || {}).is_err());
        phones.remove("one").unwrap();
        // New credentials that arrive late don't bring it back.
        let late = PhoneHost { phones: Arc::downgrade(&phones.0), id: "one".into() };
        assert!(late.keep(&binding("one").tokens).is_err());
        close(phones, ended);
        assert_eq!(open().0.list().iter().map(|p| p.id.as_str()).collect::<Vec<_>>(), ["../two"]);
    }
}

//! A stand-in for a DSH relay on this computer. It knows who is paired with whom, as the real one
//! does, and can be cut off and brought back.

use std::collections::HashMap;
use std::sync::Arc;

use futures_util::{SinkExt, StreamExt};
use parking_lot::Mutex;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};
use tokio_tungstenite::accept_async;
use tokio_tungstenite::tungstenite::Message as Raw;

use super::noise::new_key;
use super::wire::{Limits, decode, encode, encode_bytes};

#[derive(Default)]
struct Pairing {
    ticket: String,
    relay_key: String,
    expires_at: i64,
    host: Value,
    mobile: Value,
    digits: String,
    submission: Value,
    failed: bool,
}

#[derive(Default)]
struct State {
    pairings: HashMap<String, Pairing>,
    /// Identity keys by device.
    keys: HashMap<String, String>,
    /// Computers and the devices that may work with them.
    members: Vec<(String, String)>,
    online: HashMap<String, (u64, UnboundedSender<Option<String>>)>,
    calls: HashMap<String, (String, String)>,
    sockets: u64,
    full: bool,
    down: bool,
}

#[derive(Clone)]
pub struct FakeRelay {
    pub address: String,
    state: Arc<Mutex<State>>,
}

impl FakeRelay {
    pub fn open() -> Self {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let this = Self { address, state: Arc::default() };
        let relay = this.clone();
        std::thread::spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
            runtime.block_on(async move {
                let listener = TcpListener::from_std(listener).unwrap();
                while let Ok((stream, _)) = listener.accept().await {
                    tokio::spawn(relay.clone().take(stream));
                }
            });
        });
        this
    }

    /// Ends every connection, and takes none until this is undone.
    pub fn set_down(&self, down: bool) {
        let mut state = self.state.lock();
        state.down = down;
        if down {
            state.online.values().for_each(|(_, to)| drop(to.send(None)));
        }
    }

    /// Takes no more devices.
    pub fn fill(&self) {
        self.state.lock().full = true;
    }

    pub fn members(&self) -> usize {
        self.state.lock().members.len()
    }

    async fn take(self, mut stream: TcpStream) {
        let mut head = [0; 2048];
        if self.state.lock().down {
            return;
        }
        let seen = stream.peek(&mut head).await.unwrap_or(0);
        if head[..seen].starts_with(b"GET /ws/") {
            return self.carry(stream).await;
        }
        let mut read = Vec::new();
        let (path, method, caller, body) = loop {
            let mut more = [0; 4096];
            let Ok(len @ 1..) = stream.read(&mut more).await else { return };
            read.extend_from_slice(&more[..len]);
            let text = String::from_utf8_lossy(&read).into_owned();
            let Some((head, body)) = text.split_once("\r\n\r\n") else { continue };
            let header = |name: &str| {
                let mut lines = head.lines().filter_map(|line| line.split_once(": "));
                lines.find(|(key, _)| key.eq_ignore_ascii_case(name)).map(|(_, value)| value.to_string())
            };
            if body.len() < header("content-length").and_then(|n| n.parse().ok()).unwrap_or(0) {
                continue;
            }
            let mut words = head.split(' ');
            let (method, path) = (words.next().unwrap().to_string(), words.next().unwrap().to_string());
            // A token says whose it is.
            let caller = header("authorization").unwrap_or_default();
            let caller = caller.trim_start_matches("Bearer access-token-of-").to_string();
            break (path, method, caller, serde_json::from_str(body).unwrap_or(Value::Null));
        };
        let (status, answer) = self.answer(&method, &path, &caller, &body);
        let answer = answer.to_string();
        let head = format!(
            "HTTP/1.1 {status} OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
            answer.len()
        );
        let _ = stream.write_all(format!("{head}{answer}").as_bytes()).await;
    }

    fn answer(&self, method: &str, path: &str, caller: &str, body: &Value) -> (u16, Value) {
        let mut state = self.state.lock();
        let text = |value: &Value| value.as_str().unwrap_or_default().to_string();
        let tokens = |id: &str| {
            json!({
                "accessToken": format!("access-token-of-{id}"), "accessTokenExpiresAt": i64::MAX,
                "refreshToken": format!("refresh-token-of-{id}"), "refreshTokenExpiresAt": i64::MAX,
            })
        };
        let path = path.strip_prefix("/api/v1/").unwrap_or_default();
        if let Some(peer) = path.strip_prefix("device-memberships/") {
            let had = state.members.len();
            let pair = |(host, client): &(String, String)| {
                (host == peer && client == caller) || (host == caller && client == peer)
            };
            state.members.retain(|members| !pair(members));
            return if method == "DELETE" && state.members.len() < had { (200, json!({})) } else { (404, json!({})) };
        }
        if let Some(device) = path.strip_prefix("devices/") {
            let Some(key) = state.keys.get(device) else { return (404, json!({})) };
            let role = if state.members.iter().any(|(host, _)| host == device) { "host" } else { "client" };
            let known = json!({ "deviceId": device, "identityKey": key, "role": role, "membershipId": "m" });
            return (200, known);
        }
        // As dsh.r2049.cn answers, which sends whoever calls to the server the computer is on.
        if let Some(host) = path.strip_prefix("routing/hosts/") {
            if !state.members.contains(&(host.to_string(), caller.to_string())) {
                let error = json!({ "code": "MEMBERSHIP_REQUIRED", "message": "m", "requestId": "r", "retryable": false });
                return (403, json!({ "error": error }));
            }
            return if state.online.contains_key(host) { (200, json!({})) } else { (409, json!({})) };
        }
        if path == "device-pairing/sessions" {
            let id = uuid::Uuid::new_v4().to_string();
            let pairing = Pairing {
                ticket: encode_bytes(&new_key().unwrap().1),
                relay_key: encode_bytes(&new_key().unwrap().1),
                expires_at: chrono::Utc::now().timestamp_millis() + 200_000,
                host: body["device"].clone(),
                digits: format!("{:08}", uuid::Uuid::new_v4().as_u128() % 100_000_000),
                ..Default::default()
            };
            let told = told(&id, &pairing);
            state.pairings.insert(id, pairing);
            return (200, told);
        }
        if path == "device-pairing/resolve" {
            let of = |(_, pairing): &(&String, &Pairing)| {
                body["ticket"] == *pairing.ticket && pairing.mobile.is_null()
            };
            let found = state.pairings.iter().find(of).map(|(id, pairing)| told(id, pairing));
            return found.map_or((404, json!({})), |told| (200, told));
        }
        let Some(rest) = path.strip_prefix("device-pairing/sessions/") else { return (404, json!({})) };
        let (id, action) = rest.split_once('/').unwrap();
        let full = state.full;
        let Some(pairing) = state.pairings.get_mut(id) else { return (404, json!({})) };
        match action {
            "claim" => {
                pairing.mobile = body["device"].clone();
                let claimed = json!({
                    "state": "claimed", "verificationCode": pairing.digits, "expiresAt": pairing.expires_at,
                });
                return (200, claimed);
            }
            "host/confirm" => {
                pairing.submission = body["submissionId"].clone();
                pairing.failed = full || body["verificationCode"] != *pairing.digits;
            }
            _ => {}
        }
        let done = !pairing.submission.is_null() && !pairing.failed;
        let side = if action.starts_with("host") { &pairing.host } else { &pairing.mobile };
        let status = json!({
            "sessionId": id, "expiresAt": pairing.expires_at,
            "state": if done { "completed" } else if pairing.failed { "failed" } else { "claimed" },
            "failureReason": if full { "HOST_DEVICE_LIMIT_REACHED" } else { "verification_failed" },
            "host": pairing.host, "mobile": if pairing.mobile.is_null() { &pairing.host } else { &pairing.mobile },
            "submissionId": if action.starts_with("host") { pairing.submission.clone() } else { Value::Null },
            "attemptConsumed": !pairing.submission.is_null(),
            "credentials": done.then(|| json!({ "device": side, "tokens": tokens(&text(&side["deviceId"])) })),
        });
        if action == "host/confirm" && done {
            let (host, mobile) = (pairing.host.clone(), pairing.mobile.clone());
            for device in [&host, &mobile] {
                state.keys.insert(text(&device["deviceId"]), text(&device["identityKey"]));
            }
            state.members.push((text(&host["deviceId"]), text(&mobile["deviceId"])));
        }
        (200, status)
    }

    async fn carry(self, stream: TcpStream) {
        let Ok(mut socket) = accept_async(stream).await else { return };
        let (to, mut from) = unbounded_channel::<Option<String>>();
        let number = {
            let mut state = self.state.lock();
            state.sockets += 1;
            state.sockets
        };
        let mut own = String::new();
        loop {
            tokio::select! {
                said = socket.next() => {
                    let Some(Ok(Raw::Text(text))) = said else { break };
                    self.hear(&mut own, number, &to, text.as_str());
                }
                told = from.recv() => match told.flatten() {
                    Some(text) => if socket.send(Raw::text(text)).await.is_err() { break },
                    None => break,
                },
            }
        }
        let mut state = self.state.lock();
        if state.online.get(&own).is_some_and(|(at, _)| *at == number) {
            state.online.remove(&own);
            let of = |(_, (host, client)): &(&String, &(String, String))| *host == own || *client == own;
            let over: Vec<_> = state.calls.iter().filter(of).map(|(id, call)| (id.clone(), call.clone())).collect();
            for (id, (host, client)) in over {
                state.calls.remove(&id);
                let other = if host == own { client } else { host };
                say(&state, &other, "error", json!({ "connectionId": id, "code": "CONNECTION_FAILED" }));
            }
        }
    }

    fn hear(&self, own: &mut String, number: u64, to: &UnboundedSender<Option<String>>, text: &str) {
        let frame = decode(text, Limits::default()).unwrap();
        let mut state = self.state.lock();
        match frame.kind.as_str() {
            "hello" => {
                *own = frame.text("deviceId").unwrap().to_string();
                state.online.insert(own.clone(), (number, to.clone()));
                let ack = json!({
                    "protocol": 1, "heartbeatIntervalMs": 20_000, "maxControlFrameBytes": 65_536,
                    "maxRelayFrameBytes": 1_048_576, "capabilities": ["transport.relay"],
                });
                say(&state, own, "hello.ack", ack);
            }
            "ping" => say(&state, own, "pong", Value::Object(frame.payload)),
            "pong" => {}
            "connect.request" => {
                let host = frame.text("hostDeviceId").unwrap().to_string();
                let refuse = |code: &str| say(&state, own, "error", json!({ "code": code }));
                if !state.members.contains(&(host.clone(), own.clone())) {
                    return refuse("MEMBERSHIP_REQUIRED");
                }
                if !state.online.contains_key(&host) {
                    return refuse("HOST_OFFLINE");
                }
                let id = uuid::Uuid::new_v4().to_string();
                let incoming = json!({
                    "connectionId": id, "authorization": "account", "clientDeviceId": own,
                    "clientIdentityKey": state.keys[own], "preferredTransports": ["relay"],
                });
                say(&state, &host, "connect.incoming", incoming);
                state.calls.insert(id, (host, own.clone()));
            }
            kind => {
                let Some((host, client)) = frame.text("connectionId").and_then(|id| state.calls.get(id)) else {
                    return;
                };
                let other = if host == own { client } else { host };
                say(&state, other, kind, Value::Object(frame.payload.clone()));
            }
        }
    }
}

fn told(id: &str, pairing: &Pairing) -> Value {
    json!({
        "v": 1, "sessionId": id, "host": pairing.host, "scanSecret": pairing.ticket,
        "serverPublicKey": pairing.relay_key, "expiresAt": pairing.expires_at,
    })
}

fn say(state: &State, to: &str, kind: &str, payload: Value) {
    if let Some((_, to)) = state.online.get(to) {
        let _ = to.send(Some(encode(kind, payload, Limits::default()).unwrap()));
    }
}

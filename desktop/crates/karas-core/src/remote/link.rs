//! Keeps this computer reachable for a paired phone through a DSH relay, and hands on what the
//! phone asks.
//!
//! One socket to the relay stays open. When the phone connects, both ends greet each other, and
//! from then on the relay only carries what is encrypted between them: over the same socket, or
//! over another one to a server the relay names. A connection that breaks isn't taken up again.
//! The phone makes a new one.

use std::collections::HashMap;
use std::convert::Infallible;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Result, bail, ensure};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::net::TcpStream;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::task::JoinSet;
use tokio::time::{Instant, MissedTickBehavior, interval, sleep, timeout};
use tokio_tungstenite::tungstenite::Message as Raw;
use tokio_tungstenite::tungstenite::protocol::{CloseFrame, WebSocketConfig};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async_with_config};

use super::noise::{Ends, Noise, Role};
use super::pairing::{Ask, Binding, CLIENT_VERSION, Refusal, Tokens, ask, refresh, relay_origin};
use super::streams::{Event, Message, Streams};
use super::wire::{Frame, Limits, Payload, decode, decode_bytes, encode, encode_bytes};

const CONNECT_LIMIT: Duration = Duration::from_secs(20);
/// How long a phone may take from connecting to being understood.
const GREETING_LIMIT: Duration = Duration::from_secs(30);
const FIRST_RETRY: Duration = Duration::from_millis(500);
const LAST_RETRY: Duration = Duration::from_secs(30);
/// A connection that held this long was a good one.
const STEADY: Duration = Duration::from_secs(60);
const DATA_BEAT: Duration = Duration::from_secs(10);
const DATA_SILENCE: Duration = Duration::from_secs(75);
/// A token that runs out sooner than this is renewed first.
const TOKEN_MARGIN_MS: i64 = 60_000;
const MAX_CONNECTIONS: usize = 8;

pub(super) type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Connecting,
    /// The phone can connect.
    Reachable,
    /// The phone is connected.
    Connected,
    /// The relay ended this pairing. It takes a new one.
    Over(Refusal),
}

/// The side of Karas that a phone works with. What is called here runs on the thread of the
/// connections, so none of it may take long.
pub trait Host: Send + Sync + 'static {
    /// Keeps new credentials. The old ones are of no use afterwards.
    fn keep(&self, tokens: &Tokens) -> Result<()>;
    fn state(&self, state: State);
    /// The phone connected without the relay, or such a connection ended.
    fn direct(&self, on: bool);
    fn asked(&self, request: Request);
}

enum Reply {
    Say(u32, Message),
    Close(u32),
}

/// Something the phone asks. It is over once this is dropped.
pub struct Request {
    id: u32,
    said: UnboundedReceiver<Message>,
    replies: UnboundedSender<Reply>,
}

impl Request {
    /// What the phone says next. `None` once it doesn't want an answer anymore.
    pub async fn next(&mut self) -> Option<Message> {
        self.said.recv().await
    }

    /// False if nobody waits for it anymore.
    pub fn say(&self, value: &Value) -> bool {
        self.reply(Message::Text(value.to_string()))
    }

    /// The same with bytes, in pieces that let other answers through between them.
    pub fn say_bytes(&self, bytes: &[u8]) -> bool {
        bytes.chunks(64 * 1024).all(|piece| self.reply(Message::Binary(piece.to_vec())))
    }

    fn reply(&self, message: Message) -> bool {
        self.is_wanted() && self.replies.send(Reply::Say(self.id, message)).is_ok()
    }

    pub fn is_wanted(&self) -> bool {
        !self.said.is_closed() && !self.replies.is_closed()
    }
}

#[cfg(test)]
impl Request {
    /// One that a phone waits for as long as the other is kept.
    pub(super) fn alone() -> (Self, Waiting) {
        let ((says, said), (replies, told)) = (unbounded_channel(), unbounded_channel());
        (Self { id: 1, said, replies }, Waiting { says, told })
    }
}

#[cfg(test)]
pub(super) struct Waiting {
    says: UnboundedSender<Message>,
    told: UnboundedReceiver<Reply>,
}

#[cfg(test)]
impl Waiting {
    pub(super) fn say(&self, message: Message) {
        self.says.send(message).unwrap();
    }

    /// All it was answered so far.
    pub(super) fn heard(&mut self) -> Vec<Message> {
        let replies = std::iter::from_fn(|| self.told.try_recv().ok());
        let said = replies.filter_map(|reply| match reply {
            Reply::Say(_, message) => Some(message),
            Reply::Close(_) => None,
        });
        said.collect()
    }
}

impl Drop for Request {
    fn drop(&mut self) {
        let _ = self.replies.send(Reply::Close(self.id));
    }
}

/// Stays connected until the relay ends the pairing.
pub async fn serve(mut binding: Binding, host: Arc<dyn Host>) {
    let mut delay = FIRST_RETRY;
    let mut renew = false;
    loop {
        host.state(State::Connecting);
        let since = Instant::now();
        let Err(err) = session(&mut binding, &host, renew).await;
        match err.downcast_ref::<Refusal>() {
            Some(over @ (Refusal::Revoked | Refusal::Unauthorized)) => {
                return host.state(State::Over(*over));
            }
            Some(Refusal::Expired) if !renew => {
                renew = true;
                continue;
            }
            _ => log::info!("the relay is gone: {err:#}"),
        }
        renew = false;
        if since.elapsed() > STEADY {
            delay = FIRST_RETRY;
        }
        // Not all computers at once, when the relay comes back.
        let share = f64::from(uuid::Uuid::new_v4().as_bytes()[0]) / 255.0;
        sleep(delay.mul_f64(0.5 + share / 2.0)).await;
        delay = (delay * 2).min(LAST_RETRY);
    }
}

pub(super) async fn blocking<T: Send + 'static>(run: impl FnOnce() -> T + Send + 'static) -> Result<T> {
    Ok(tokio::task::spawn_blocking(run).await?)
}

async fn renew_tokens(binding: &mut Binding, host: &Arc<dyn Host>, force: bool) -> Result<()> {
    let until = chrono::Utc::now().timestamp_millis() + TOKEN_MARGIN_MS;
    if force || binding.tokens.access_token_expires_at < until {
        let old = binding.clone();
        let tokens = blocking(move || refresh(&old)).await??;
        host.keep(&tokens)?;
        binding.tokens = tokens;
    }
    Ok(())
}

pub(super) async fn get(binding: &Binding, path: String, shared: bool) -> Result<Value, Refusal> {
    let bearer = format!("Bearer {}", binding.tokens.access_token);
    let server = binding.server.clone();
    let run = move || {
        let mut headers = vec![("Authorization", bearer.as_str())];
        headers.extend(shared.then_some(("X-DSH-Shared-Gateway", "1")));
        ask(&server, &path, Ask::Get, &headers)
    };
    blocking(run).await.map_err(|_| Refusal::Lost)?
}

/// Where to connect to. A large relay spreads its devices over several servers. Whoever calls a
/// computer names it as `callee`, as both have to be on the same one.
pub(super) async fn gateway(binding: &Binding, callee: Option<&str>) -> Result<String> {
    let path = match callee {
        Some(callee) => format!("/api/v1/routing/hosts/{callee}"),
        None => "/api/v1/routing/host".into(),
    };
    let route = match get(binding, path, callee.is_none()).await {
        Err(Refusal::Refused(404 | 405 | 501)) => Value::Null,
        route => route?,
    };
    let origin = match route["apiBaseUrl"].as_str() {
        Some(origin) => {
            let same = relay_origin(origin).is_ok_and(|read| read == origin);
            ensure!(same && (origin == binding.server || origin.starts_with("https://")), Refusal::Nonsense);
            origin
        }
        None => &binding.server,
    };
    let socket = format!("{}/ws/v1/connect", origin.replacen("http", "ws", 1));
    if let Some(told) = route["deviceWsUrl"].as_str() {
        ensure!(told == socket, Refusal::Nonsense);
    }
    Ok(socket)
}

pub(super) fn socket_config() -> WebSocketConfig {
    let most = Limits::default().relay;
    WebSocketConfig::default().max_message_size(Some(most)).max_frame_size(Some(most))
}

pub(super) async fn open(url: &str) -> Result<Socket> {
    let config = Some(socket_config());
    match timeout(CONNECT_LIMIT, connect_async_with_config(url, config, true)).await {
        Ok(Ok((socket, _))) => Ok(socket),
        Ok(Err(err)) => Err(anyhow::Error::new(err).context(Refusal::Lost)),
        Err(_) => bail!(Refusal::Lost),
    }
}

/// The next frame. Nothing is lost if this is given up while it waits.
pub(super) async fn read(socket: &mut Socket, limits: Limits) -> Result<Frame> {
    loop {
        match socket.next().await {
            Some(Ok(Raw::Text(text))) => return decode(text.as_str(), limits),
            Some(Ok(Raw::Ping(_) | Raw::Pong(_))) => {}
            Some(Ok(Raw::Close(why))) => bail!(closed(why.as_ref())),
            Some(Ok(_)) => bail!("the relay sent something that isn't text"),
            Some(Err(err)) => return Err(anyhow::Error::new(err).context(Refusal::Lost)),
            None => bail!(Refusal::Lost),
        }
    }
}

pub(super) async fn read_if(socket: &mut Option<Socket>, limits: Limits) -> Result<Frame> {
    match socket {
        Some(socket) => read(socket, limits).await,
        None => std::future::pending().await,
    }
}

pub(super) async fn write(
    socket: &mut Socket,
    kind: &str,
    payload: Value,
    limits: Limits,
) -> Result<()> {
    Ok(socket.send(Raw::text(encode(kind, payload, limits)?)).await?)
}

fn closed(why: Option<&CloseFrame>) -> Refusal {
    match why.map(|why| (u16::from(why.code), why.reason.as_str())) {
        Some((4004, _)) => Refusal::Revoked,
        Some((4001 | 4002, "AUTH_INVALID" | "TOKEN_EXPIRED")) => Refusal::Expired,
        _ => Refusal::Lost,
    }
}

/// What an error of the relay means that isn't about one connection. `renewed` says that the
/// token was just had from it.
pub(super) fn refused(frame: &Frame, renewed: bool) -> Refusal {
    match frame.text("code") {
        Some("DEVICE_REVOKED") => Refusal::Revoked,
        Some("AUTH_INVALID") if renewed => Refusal::Unauthorized,
        Some("AUTH_INVALID" | "TOKEN_EXPIRED") => Refusal::Expired,
        _ => Refusal::Lost,
    }
}

enum Tell {
    Send(&'static str, Value),
    Met,
}

/// What the relay said of itself once it knows who is there.
pub(super) struct Greeted {
    pub limits: Limits,
    pub beat: Duration,
    /// Whether it may name another server to carry a connection.
    pub attaches: bool,
}

/// Says hello to the relay as `role`. `renewed` says that the token was just had from it.
pub(super) async fn greet_relay(
    socket: &mut Socket,
    binding: &Binding,
    role: &str,
    renewed: bool,
) -> Result<Greeted> {
    let mut limits = Limits::default();
    let hello = json!({
        "role": role,
        "deviceId": binding.local.device_id,
        "accessToken": binding.tokens.access_token,
        "protocols": [1],
        "clientVersion": CLIENT_VERSION,
        "capabilities": ["transport.relay", "transport.relay.attach"],
    });
    write(socket, "hello", hello, limits).await?;
    let Ok(ack) = timeout(CONNECT_LIMIT, read(socket, limits)).await else {
        bail!(Refusal::Lost);
    };
    let ack = ack?;
    if ack.kind == "error" {
        bail!(refused(&ack, renewed));
    }
    let number = |name: &str| ack.payload.get(name).and_then(Value::as_u64).filter(|n| *n > 0);
    let (Some(beat_ms), Some(control), Some(relay)) = (
        number("heartbeatIntervalMs"),
        number("maxControlFrameBytes"),
        number("maxRelayFrameBytes"),
    ) else {
        bail!(Refusal::Nonsense);
    };
    ensure!(ack.kind == "hello.ack" && ack.payload.get("protocol") == Some(&json!(1)), Refusal::Nonsense);
    limits.control = limits.control.min(control as usize);
    limits.relay = limits.relay.min(relay as usize);
    let able = ack.payload.get("capabilities").and_then(Value::as_array);
    let attaches = able.is_some_and(|able| able.iter().any(|c| c == "transport.relay.attach"));
    Ok(Greeted { limits, beat: Duration::from_millis(beat_ms), attaches })
}

/// Runs until the socket to the relay is gone.
async fn session(binding: &mut Binding, host: &Arc<dyn Host>, renew: bool) -> Result<Infallible> {
    renew_tokens(binding, host, renew).await?;
    let mut socket = open(&gateway(binding, None).await?).await?;
    let Greeted { limits, beat: every, attaches } =
        greet_relay(&mut socket, binding, "host", renew).await?;
    host.state(State::Reachable);

    let mut beat = interval(every);
    beat.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let mut heard = Instant::now();
    let (tell, mut told) = unbounded_channel();
    let mut frames: HashMap<String, UnboundedSender<Frame>> = HashMap::new();
    let mut tasks = JoinSet::new();
    let mut met = 0usize;
    loop {
        tokio::select! {
            frame = read(&mut socket, limits) => {
                let frame = frame?;
                heard = Instant::now();
                let id = frame.text("connectionId").map(str::to_string);
                match (frame.kind.as_str(), id) {
                    ("ping", _) => {
                        let nonce = frame.text("nonce").unwrap_or_default();
                        write(&mut socket, "pong", json!({ "nonce": nonce }), limits).await?;
                    }
                    ("pong", _) => {}
                    ("error", None) => bail!(refused(&frame, false)),
                    ("connect.incoming", Some(id)) => {
                        renew_tokens(binding, host, false).await?;
                        if frames.len() >= MAX_CONNECTIONS || frames.contains_key(&id) {
                            let no = json!({ "connectionId": id });
                            write(&mut socket, "connect.rejected", no, limits).await?;
                            continue;
                        }
                        let (to, from) = unbounded_channel();
                        frames.insert(id.clone(), to);
                        tasks.spawn(Connection {
                            id,
                            binding: binding.clone(),
                            invitation: frame,
                            limits,
                            attaches,
                            frames: from,
                            tell: tell.clone(),
                            host: host.clone(),
                        }.run());
                    }
                    (_, Some(id)) => {
                        // One that ended here may still be spoken to for a moment.
                        if let Some(to) = frames.get(&id) {
                            let _ = to.send(frame);
                        }
                    }
                    (_, None) => {}
                }
            }
            Some(tell) = told.recv() => match tell {
                Tell::Send(kind, payload) => write(&mut socket, kind, payload, limits).await?,
                Tell::Met => {
                    met += 1;
                    host.state(State::Connected);
                }
            },
            Some(ended) = tasks.join_next() => {
                let (id, had_met) = ended?;
                frames.remove(&id);
                if had_met {
                    met -= 1;
                    if met == 0 {
                        host.state(State::Reachable);
                    }
                }
            }
            _ = beat.tick() => {
                ensure!(heard.elapsed() < every * 3, Refusal::Lost);
                let nonce = uuid::Uuid::now_v7().to_string();
                write(&mut socket, "ping", json!({ "nonce": nonce }), limits).await?;
            }
        }
    }
}

/// A phone that connects.
pub(super) struct Connection {
    id: String,
    binding: Binding,
    invitation: Frame,
    limits: Limits,
    /// Whether the relay may name another server to carry it.
    attaches: bool,
    frames: UnboundedReceiver<Frame>,
    tell: UnboundedSender<Tell>,
    host: Arc<dyn Host>,
}

/// What carries packets between both ends once they have met.
pub(super) struct Line {
    pub noise: Noise,
    /// The other server, or the other end itself, if it isn't the socket everything else goes over.
    pub data: Option<Socket>,
    sent: u64,
    received: u64,
}

impl Line {
    pub(super) fn new(noise: Noise, data: Option<Socket>) -> Self {
        Self { noise, data, sent: 0, received: 0 }
    }

    /// What `frame` carries, if it is the next of `connection`.
    pub(super) fn unpack(&mut self, connection: &str, frame: &Frame) -> Result<Vec<u8>> {
        let turn = frame.payload.get("counter").and_then(Value::as_u64) == Some(self.received);
        ensure!(turn && frame.text("connectionId") == Some(connection), "a packet is out of turn");
        self.received += 1;
        self.noise.decrypt(&decode_bytes(frame.text("ciphertext").unwrap_or_default())?)
    }

    /// The payload of the next frame of `connection` to the device `to`.
    pub(super) fn pack(&mut self, connection: &str, to: &str, packet: &[u8]) -> Result<Value> {
        let payload = json!({
            "connectionId": connection,
            "targetDeviceId": to,
            "counter": self.sent,
            "ciphertext": encode_bytes(&self.noise.encrypt(packet)?),
        });
        self.sent += 1;
        Ok(payload)
    }
}

impl Connection {
    /// One the relay has no part in, once both ends have met.
    pub(super) fn direct(id: String, binding: Binding, host: Arc<dyn Host>) -> Self {
        // Neither ever says anything.
        let ((tell, _), (_, frames)) = (unbounded_channel(), unbounded_channel());
        let invitation = Frame { kind: String::new(), payload: Payload::new() };
        let limits = Limits::default();
        Self { id, binding, invitation, limits, attaches: false, frames, tell, host }
    }

    pub(super) async fn run_direct(mut self, line: Line) {
        self.host.direct(true);
        let ended = self.host.clone();
        // Also when this is given up, as the phone was removed.
        let _end = OnDrop(move || ended.direct(false));
        if let Err(err) = self.carry(line).await {
            log::info!("a phone that was connected directly is gone: {}", why_gone(&err));
        }
    }

    async fn run(mut self) -> (String, bool) {
        let line = match timeout(GREETING_LIMIT, self.meet()).await {
            Ok(Ok(line)) => line,
            Ok(Err(err)) => {
                log::info!("a phone didn't get in: {err:#}");
                return (self.id, false);
            }
            Err(_) => {
                log::info!("a phone connected and said nothing more");
                return (self.id, false);
            }
        };
        let _ = self.tell.send(Tell::Met);
        if let Err(err) = self.carry(line).await {
            log::info!("a phone is gone: {err:#}");
        }
        (self.id, true)
    }

    fn tell(&self, kind: &'static str, mut payload: Value) -> Result<()> {
        payload["connectionId"] = json!(self.id);
        self.tell.send(Tell::Send(kind, payload)).map_err(|_| Refusal::Lost.into())
    }

    /// Makes sure it is the paired phone, and that the relay still lets it in.
    async fn is_welcome(&self) -> Result<bool> {
        let (peer, asks) = (&self.binding.peer, &self.invitation);
        let relays = asks.payload.get("preferredTransports").and_then(Value::as_array);
        if asks.text("authorization") != Some("account")
            || asks.text("clientDeviceId") != Some(&peer.device_id)
            || asks.text("clientIdentityKey") != Some(&peer.identity_key)
            || !relays.is_some_and(|ways| ways.iter().any(|way| way == "relay"))
        {
            return Ok(false);
        }
        let known = get(&self.binding, format!("/api/v1/devices/{}", peer.device_id), false).await?;
        Ok(known["deviceId"] == *peer.device_id
            && known["identityKey"] == *peer.identity_key
            && known["role"] == "client"
            && known["membershipId"].as_str().is_some_and(|id| !id.is_empty()))
    }

    async fn meet(&mut self) -> Result<Line> {
        let welcome = self.is_welcome().await;
        if !matches!(welcome, Ok(true)) {
            self.tell("connect.rejected", json!({}))?;
            bail!("it isn't the paired phone, or the relay can't tell: {welcome:?}");
        }
        let Binding { local, peer, .. } = &self.binding;
        let mut noise = Noise::new(&Ends {
            role: Role::Host,
            connection: &self.id,
            own_id: &local.device_id,
            own_secret: &decode_bytes(&local.private_key)?,
            peer_id: &peer.device_id,
            peer_key: &decode_bytes(&peer.identity_key)?,
        })?;
        self.tell("connect.accepted", json!({}))?;

        let (mut chosen, mut greeting) = (false, None);
        let mut data = None;
        while !chosen || greeting.is_none() {
            let frame = self.frames.recv().await.ok_or(Refusal::Lost)?;
            self.is_for_us(&frame)?;
            match frame.kind.as_str() {
                "transport.selected" => {
                    ensure!(!chosen && frame.text("transport") == Some("relay"), "it chose another way");
                    chosen = true;
                    if self.attaches {
                        data = attach(&self.id, &self.binding, &self.invitation, self.limits).await?;
                    }
                }
                "secure.handshake" => {
                    let first = frame.payload.get("step") == Some(&json!(1));
                    ensure!(first && greeting.is_none(), "its greeting is out of turn");
                    greeting = Some(decode_bytes(frame.text("data").unwrap_or_default())?);
                }
                other => bail!("it was told {other} before it was greeted"),
            }
        }
        noise.meet(&greeting.unwrap_or_default())?;
        let reply = encode_bytes(&noise.greet()?);
        let to = &self.binding.peer.device_id;
        self.tell("secure.handshake", json!({ "step": 2, "data": reply, "targetDeviceId": to }))?;
        Ok(Line::new(noise, data))
    }

    fn is_for_us(&self, frame: &Frame) -> Result<()> {
        is_for(frame, &self.binding)
    }

    async fn carry(&mut self, mut line: Line) -> Result<()> {
        // The relay has nothing to say about it then.
        let direct = self.invitation.kind.is_empty();
        let mut streams = Streams::new(Role::Host);
        let mut requests: HashMap<u32, UnboundedSender<Message>> = HashMap::new();
        let (replies, mut replied) = unbounded_channel();
        let mut beat = interval(DATA_BEAT);
        beat.set_missed_tick_behavior(MissedTickBehavior::Delay);
        let mut heard = Instant::now();
        loop {
            let frame = tokio::select! {
                frame = self.frames.recv(), if !direct => {
                    let frame = frame.ok_or(Refusal::Lost)?;
                    self.is_for_us(&frame)?;
                    // What comes over the other server doesn't come here too.
                    ensure!(frame.kind != "relay" || line.data.is_none(), "it came the wrong way");
                    frame
                }
                frame = read_if(&mut line.data, self.limits) => {
                    heard = Instant::now();
                    frame?
                }
                Some(reply) = replied.recv() => {
                    for packet in answer(&mut streams, &mut requests, reply) {
                        self.send(&mut line, &packet).await?;
                    }
                    continue;
                }
                _ = beat.tick() => {
                    if let Some(data) = &mut line.data {
                        ensure!(heard.elapsed() < DATA_SILENCE, Refusal::Lost);
                        let nonce = uuid::Uuid::now_v7().to_string();
                        write(data, "ping", json!({ "nonce": nonce }), self.limits).await?;
                    }
                    continue;
                }
            };
            match (frame.kind.as_str(), &mut line.data) {
                ("relay", _) => {}
                ("ping", Some(data)) => {
                    let nonce = frame.text("nonce").unwrap_or_default();
                    write(data, "pong", json!({ "nonce": nonce }), self.limits).await?;
                    continue;
                }
                ("pong", Some(_)) => continue,
                // The other end is gone from there.
                (other, Some(_)) => bail!("the relay said {other}"),
                (_, None) => continue,
            }
            self.is_for_us(&frame)?;
            match streams.receive(&line.unpack(&self.id, &frame)?)? {
                Some(Event::Opened(id)) => {
                    let (to, said) = unbounded_channel();
                    requests.insert(id, to);
                    self.host.asked(Request { id, said, replies: replies.clone() });
                }
                Some(Event::Said(id, message)) => {
                    if let Some(to) = requests.get(&id) {
                        let _ = to.send(message);
                    }
                }
                Some(Event::Closed(id)) => drop(requests.remove(&id)),
                None => {}
            }
        }
    }

    async fn send(&self, line: &mut Line, packet: &[u8]) -> Result<()> {
        let payload = line.pack(&self.id, &self.binding.peer.device_id, packet)?;
        match &mut line.data {
            Some(data) => write(data, "relay", payload, self.limits).await,
            None => self.tell("relay", payload),
        }
    }
}

/// Fails if the relay ended the connection, or the frame is for another device than this end.
pub(super) fn is_for(frame: &Frame, own: &Binding) -> Result<()> {
    if matches!(frame.kind.as_str(), "error" | "connect.rejected") {
        bail!("the relay ended it: {}", frame.text("code").unwrap_or("no reason given"));
    }
    let to = frame.text("targetDeviceId");
    ensure!(to == Some(&own.local.device_id), "it was meant for another device");
    Ok(())
}

/// Connects to the server the relay named for the connection `id` in `told`, if it did.
pub(super) async fn attach(
    id: &str,
    own: &Binding,
    told: &Frame,
    limits: Limits,
) -> Result<Option<Socket>> {
    let epoch = told.payload.get("relayEpoch");
    let (Some(url), Some(ticket), Some(node), Some(epoch)) =
        (told.text("relayEndpoint"), told.text("relayTicket"), told.text("relayNodeId"), epoch)
    else {
        return Ok(None);
    };
    let host = url.split_once("://").map(|(_, rest)| rest.split('/').next().unwrap_or_default());
    let here = host.is_some_and(|host| relay_origin(&format!("http://{host}")).is_ok());
    ensure!(url.starts_with("wss://") || url.starts_with("ws://") && here, Refusal::Nonsense);
    let mut socket = open(url).await?;
    let hello = json!({
        "connectionId": id,
        "deviceId": own.local.device_id,
        "peerDeviceId": own.peer.device_id,
        "ticket": ticket,
    });
    write(&mut socket, "relay.attach", hello, limits).await?;
    let ready = read(&mut socket, limits).await?;
    let same = |name: &str, value: &Value| ready.payload.get(name).is_none_or(|v| v == value);
    ensure!(
        ready.kind == "relay.ready"
            && ready.text("connectionId") == Some(id)
            && ready.payload.get("epoch") == Some(epoch)
            && same("nodeId", &json!(node)),
        Refusal::Nonsense
    );
    Ok(Some(socket))
}

/// Why a connection without the relay ended. What it broke with is told as if that were the relay's.
fn why_gone(err: &anyhow::Error) -> String {
    match (err.downcast_ref::<Refusal>(), err.source()) {
        (Some(Refusal::Lost), Some(cause)) => cause.to_string(),
        (Some(Refusal::Lost), None) => "it hung up, or was silent for too long".to_string(),
        _ => format!("{err:#}"),
    }
}

struct OnDrop<F: FnMut()>(F);

impl<F: FnMut()> Drop for OnDrop<F> {
    fn drop(&mut self) {
        self.0();
    }
}

/// The packets that carry a reply. There are none if the phone doesn't wait for it anymore.
fn answer(
    streams: &mut Streams,
    requests: &mut HashMap<u32, UnboundedSender<Message>>,
    reply: Reply,
) -> Vec<Vec<u8>> {
    let id = match reply {
        Reply::Say(id, message) => match streams.say(id, &message) {
            Ok(packets) => return packets,
            Err(err) if requests.contains_key(&id) => {
                log::warn!("a reply to the phone was left out: {err:#}");
                id
            }
            Err(_) => return Vec::new(),
        },
        Reply::Close(id) => id,
    };
    requests.remove(&id);
    streams.close(id).into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_relay_is_not_blamed_for_a_connection_without_it() {
        let reset = std::io::Error::new(std::io::ErrorKind::ConnectionReset, "Connection reset");
        assert_eq!(why_gone(&anyhow::Error::new(reset).context(Refusal::Lost)), "Connection reset");
        assert!(!why_gone(&Refusal::Lost.into()).contains("relay"));
        assert_eq!(why_gone(&anyhow::anyhow!("a packet is out of turn")), "a packet is out of turn");
    }
}

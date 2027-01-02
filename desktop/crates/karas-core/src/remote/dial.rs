//! Calls another computer this one may work with: at an address on the same network if there is
//! one that answers, or else through the relay both know.
//!
//! It is the other end of what `link.rs` and `direct.rs` take. One connection carries any number of
//! requests, each with its answers.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail, ensure};
use serde_json::{Value, json};
use tokio::net::TcpStream;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::task::JoinSet;
use tokio::time::{Instant, MissedTickBehavior, interval, sleep, timeout};
use tokio_tungstenite::{MaybeTlsStream, client_async_with_config};

use super::link::{
    Greeted, Line, Socket, attach, blocking, gateway, greet_relay, is_for, open, read, read_if,
    socket_config, write,
};
use super::noise::{Ends, Noise, Role};
use super::pairing::{Binding, Refusal};
use super::streams::{Event, Message, Streams};
use super::wire::{Frame, Limits, decode_bytes, encode_bytes};

/// How long only the way without the relay is tried, if there may be one, and how long it may take.
const HEAD_START: Duration = Duration::from_millis(600);
pub(super) const TRY_WITHIN: Duration = Duration::from_secs(5);
const MOST_ADDRESSES: usize = 8;
const ACCEPT_LIMIT: Duration = Duration::from_secs(15);
const GREETING_LIMIT: Duration = Duration::from_secs(20);
/// The other end says something at least every ten seconds. After this long without it is gone.
const SILENCE: Duration = Duration::from_secs(35);
const BEAT: Duration = Duration::from_secs(10);

/// Why the other computer isn't there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unreached {
    /// The relay doesn't know it to be there: Karas isn't open, or it is offline.
    Away,
    /// It takes nothing from this computer anymore.
    Unpaired,
    /// The relay itself can't be worked with.
    Relay(Refusal),
}

impl std::fmt::Display for Unreached {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Away => f.write_str("it is offline, or Karas isn't open there"),
            Self::Unpaired => f.write_str("it isn't paired anymore"),
            Self::Relay(why) => why.fmt(f),
        }
    }
}

impl std::error::Error for Unreached {}

/// Gives the pairing with credentials that are still good, newer ones than before if that is asked.
/// It may take long, and keeps new ones before it returns.
pub(super) type Fresh = dyn Fn(bool) -> Result<Binding> + Send + Sync;

enum Order {
    Open(u64, UnboundedSender<Message>),
    Say(u64, Message),
    Close(u64),
}

/// What requests are made with. It is of no use once the connection is gone.
#[derive(Clone)]
pub(super) struct Caller {
    orders: UnboundedSender<Order>,
    last: Arc<AtomicU64>,
}

impl Caller {
    pub(super) fn open(&self, method: &str, params: &Value) -> Asked {
        let key = self.last.fetch_add(1, Ordering::Relaxed);
        let (to, heard) = unbounded_channel();
        let asked = Asked { key, orders: self.orders.clone(), heard };
        let _ = self.orders.send(Order::Open(key, to));
        asked.say(Message::Text(json!({ "method": method, "params": params }).to_string()));
        asked
    }
}

/// A request and what it is answered. It is over once this is dropped.
pub(super) struct Asked {
    key: u64,
    orders: UnboundedSender<Order>,
    heard: UnboundedReceiver<Message>,
}

impl Asked {
    pub(super) fn say(&self, message: Message) {
        let _ = self.orders.send(Order::Say(self.key, message));
    }

    /// `None` once the other end is done with it, or gone.
    pub(super) async fn next(&mut self) -> Option<Message> {
        self.heard.recv().await
    }
}

impl Drop for Asked {
    fn drop(&mut self) {
        let _ = self.orders.send(Order::Close(self.key));
    }
}

/// A connection on which both ends have met.
pub(super) struct Call {
    id: String,
    own: Binding,
    line: Line,
    limits: Limits,
    /// The socket to the relay, unless it has no part in this.
    relay: Option<Socket>,
    relay_beat: Duration,
}

impl Call {
    pub(super) fn is_direct(&self) -> bool {
        self.relay.is_none()
    }

    /// Carries requests until the connection is gone, which is when this ends.
    pub(super) fn start(mut self) -> (Caller, tokio::task::JoinHandle<()>) {
        let (orders, ordered) = unbounded_channel();
        let task = tokio::spawn(async move {
            if let Err(err) = self.carry(ordered).await {
                log::info!("the other computer is gone: {err:#}");
            }
        });
        (Caller { orders, last: Arc::default() }, task)
    }

    async fn carry(&mut self, mut ordered: UnboundedReceiver<Order>) -> Result<()> {
        let mut streams = Streams::new(Role::Client);
        let mut ids: HashMap<u64, u32> = HashMap::new();
        let mut waiting: HashMap<u32, (u64, UnboundedSender<Message>)> = HashMap::new();
        let tick = |every| {
            let mut beat = interval(every);
            beat.set_missed_tick_behavior(MissedTickBehavior::Delay);
            beat
        };
        let (mut beat, mut relay_beat) = (tick(BEAT), tick(self.relay_beat));
        let (mut heard, mut relay_heard) = (Instant::now(), Instant::now());
        loop {
            let (frame, from_relay) = tokio::select! {
                frame = read_if(&mut self.line.data, self.limits) => {
                    heard = Instant::now();
                    (frame?, false)
                }
                frame = read_if(&mut self.relay, self.limits) => {
                    relay_heard = Instant::now();
                    (frame?, true)
                }
                order = ordered.recv() => {
                    match order.ok_or_else(|| anyhow!("it isn't wanted anymore"))? {
                        Order::Open(key, to) => match streams.open() {
                            Ok((id, packet)) => {
                                ids.insert(key, id);
                                waiting.insert(id, (key, to));
                                self.send(&packet).await?;
                            }
                            // Whoever asked hears that it is over, as `to` ends here.
                            Err(err) => log::warn!("the other computer wasn't asked: {err:#}"),
                        },
                        Order::Say(key, message) => {
                            if let Some(id) = ids.get(&key) {
                                for packet in streams.say(*id, &message)? {
                                    self.send(&packet).await?;
                                }
                            }
                        }
                        Order::Close(key) => {
                            if let Some(id) = ids.remove(&key) {
                                waiting.remove(&id);
                                if let Some(packet) = streams.close(id) {
                                    self.send(&packet).await?;
                                }
                            }
                        }
                    }
                    continue;
                }
                _ = beat.tick() => {
                    if let Some(data) = &mut self.line.data {
                        ensure!(heard.elapsed() < SILENCE, "it was silent for too long");
                        write(data, "ping", nonce(), self.limits).await?;
                    }
                    continue;
                }
                _ = relay_beat.tick() => {
                    if let Some(relay) = &mut self.relay {
                        ensure!(relay_heard.elapsed() < self.relay_beat * 3, Refusal::Lost);
                        write(relay, "ping", nonce(), self.limits).await?;
                    }
                    continue;
                }
            };
            match frame.kind.as_str() {
                "ping" => {
                    let back = json!({ "nonce": frame.text("nonce").unwrap_or_default() });
                    let on = if from_relay { &mut self.relay } else { &mut self.line.data };
                    write(on.as_mut().context("no socket")?, "pong", back, self.limits).await?;
                    continue;
                }
                "pong" => continue,
                // About another connection, such as one that this took the place of.
                _ if from_relay && frame.text("connectionId").is_some_and(|id| id != self.id) => continue,
                "relay" => ensure!(from_relay == self.line.data.is_none(), "it came the wrong way"),
                other if from_relay => {
                    is_for(&frame, &self.own)?;
                    log::debug!("the relay said {other}");
                    continue;
                }
                other => bail!("the other end said {other}"),
            }
            is_for(&frame, &self.own)?;
            match streams.receive(&self.line.unpack(&self.id, &frame)?)? {
                Some(Event::Said(id, message)) => {
                    if let Some((_, to)) = waiting.get(&id) {
                        let _ = to.send(message);
                    }
                }
                Some(Event::Closed(id)) => {
                    if let Some((key, _)) = waiting.remove(&id) {
                        ids.remove(&key);
                    }
                }
                Some(Event::Opened(_)) | None => {}
            }
        }
    }

    async fn send(&mut self, packet: &[u8]) -> Result<()> {
        let payload = self.line.pack(&self.id, &self.own.peer.device_id, packet)?;
        let on = self.line.data.as_mut().or(self.relay.as_mut()).context("no socket")?;
        write(on, "relay", payload, self.limits).await
    }
}

fn nonce() -> Value {
    json!({ "nonce": uuid::Uuid::now_v7().to_string() })
}

fn noise(own: &Binding, id: &str) -> Result<Noise> {
    Noise::new(&Ends {
        role: Role::Client,
        connection: id,
        own_id: &own.local.device_id,
        own_secret: &decode_bytes(&own.local.private_key)?,
        peer_id: &own.peer.device_id,
        peer_key: &decode_bytes(&own.peer.identity_key)?,
    })
}

/// Connects whichever way is there first. `near` is where it said that it can be reached.
pub(super) async fn call(own: &Binding, near: &[String], fresh: Arc<Fresh>) -> Result<Call, Unreached> {
    let direct = nearby(own, near, TRY_WITHIN);
    let relayed = async {
        if !near.is_empty() {
            sleep(HEAD_START).await;
        }
        over_relay(fresh).await
    };
    tokio::pin!(direct, relayed);
    let mut no_way_near = near.is_empty();
    let mut why = None;
    loop {
        tokio::select! {
            found = &mut direct, if !no_way_near => match (found, why) {
                (Some(call), _) => return Ok(call),
                (None, Some(why)) => return Err(why),
                (None, None) => no_way_near = true,
            },
            met = &mut relayed, if why.is_none() => match met {
                Ok(call) => return Ok(call),
                Err(err) => {
                    log::info!("the relay leads nowhere: {err:#}");
                    let known = err.downcast_ref::<Unreached>().copied();
                    let refused = err.downcast_ref::<Refusal>().copied();
                    let reason = known.unwrap_or(match refused {
                        Some(Refusal::Revoked | Refusal::Unauthorized | Refusal::Unpaired) => Unreached::Unpaired,
                        // It knows no server the other computer is connected to.
                        Some(Refusal::Refused(409)) => Unreached::Away,
                        Some(refused) => Unreached::Relay(refused),
                        None => Unreached::Away,
                    });
                    if no_way_near {
                        return Err(reason);
                    }
                    why = Some(reason);
                }
            },
        }
    }
}

/// The first of these addresses at which the paired computer answers.
pub(super) async fn nearby(own: &Binding, near: &[String], within: Duration) -> Option<Call> {
    let mut tries = JoinSet::new();
    for address in near.iter().take(MOST_ADDRESSES) {
        let (own, address) = (own.clone(), address.clone());
        tries.spawn(async move { timeout(within, at(own, &address)).await });
    }
    while let Some(tried) = tries.join_next().await {
        match tried {
            Ok(Ok(Ok(call))) => return Some(call),
            Ok(Ok(Err(err))) => log::debug!("not there: {err:#}"),
            Ok(Err(_)) | Err(_) => {}
        }
    }
    None
}

async fn at(own: Binding, address: &str) -> Result<Call> {
    let stream = TcpStream::connect(address).await?;
    stream.set_nodelay(true)?;
    let (stream, config) = (MaybeTlsStream::Plain(stream), Some(socket_config()));
    let (mut socket, _) = client_async_with_config(format!("ws://{address}"), stream, config).await?;
    let (id, limits) = (uuid::Uuid::now_v7().to_string(), Limits::default());
    let mut noise = noise(&own, &id)?;
    let hello = json!({
        "connectionId": id,
        "hostDeviceId": own.peer.device_id,
        "clientDeviceId": own.local.device_id,
        "data": encode_bytes(&noise.greet()?),
    });
    write(&mut socket, "direct.hello", hello, limits).await?;
    let ready = read(&mut socket, limits).await?;
    let ours = ready.kind == "direct.ready" && ready.text("connectionId") == Some(&id);
    ensure!(ours, "it answered with {}", ready.kind);
    noise.meet(&decode_bytes(ready.text("data").unwrap_or_default())?)?;
    let line = Line::new(noise, Some(socket));
    Ok(Call { id, own, line, limits, relay: None, relay_beat: BEAT })
}

async fn over_relay(fresh: Arc<Fresh>) -> Result<Call> {
    match try_relay(&fresh, false).await {
        Err(err) if matches!(err.downcast_ref(), Some(Refusal::Expired)) => try_relay(&fresh, true).await,
        done => done,
    }
}

async fn try_relay(fresh: &Arc<Fresh>, renew: bool) -> Result<Call> {
    let asked = fresh.clone();
    let own = blocking(move || asked(renew)).await??;
    let to = own.peer.device_id.clone();
    let mut relay = open(&gateway(&own, Some(&to)).await?).await?;
    let Greeted { limits, beat, attaches } = greet_relay(&mut relay, &own, "client", renew).await?;
    let ask = json!({ "hostDeviceId": to, "preferredTransports": ["relay"] });
    write(&mut relay, "connect.request", ask, limits).await?;
    let accepted = timeout(ACCEPT_LIMIT, next_of(&mut relay, limits, "connect.accepted", None));
    let accepted = accepted.await.map_err(|_| Unreached::Away)??;
    let id = accepted.text("connectionId").ok_or(Refusal::Nonsense)?.to_string();

    let meet = async {
        let about = |mut payload: Value| {
            payload["connectionId"] = json!(id);
            payload["targetDeviceId"] = json!(to);
            payload
        };
        let chosen = about(json!({ "transport": "relay" }));
        write(&mut relay, "transport.selected", chosen, limits).await?;
        let data = if attaches { attach(&id, &own, &accepted, limits).await? } else { None };
        let mut noise = noise(&own, &id)?;
        let first = about(json!({ "step": 1, "data": encode_bytes(&noise.greet()?) }));
        write(&mut relay, "secure.handshake", first, limits).await?;
        let reply = next_of(&mut relay, limits, "secure.handshake", Some(&id)).await?;
        is_for(&reply, &own)?;
        noise.meet(&decode_bytes(reply.text("data").unwrap_or_default())?)?;
        Ok::<_, anyhow::Error>(Line::new(noise, data))
    };
    let line = timeout(GREETING_LIMIT, meet).await.map_err(|_| Unreached::Away)??;
    Ok(Call { id, own, line, limits, relay: Some(relay), relay_beat: beat })
}

/// The next frame of this kind, unless the relay says first that there won't be one.
async fn next_of(relay: &mut Socket, limits: Limits, kind: &str, about: Option<&str>) -> Result<Frame> {
    loop {
        let frame = read(relay, limits).await?;
        let code = frame.text("code").unwrap_or_default();
        match frame.kind.as_str() {
            "ping" => {
                let back = json!({ "nonce": frame.text("nonce").unwrap_or_default() });
                write(relay, "pong", back, limits).await?;
            }
            "error" | "connect.rejected" => match code {
                "MEMBERSHIP_REQUIRED" => bail!(Unreached::Unpaired),
                "DEVICE_REVOKED" => bail!(Refusal::Revoked),
                "TOKEN_EXPIRED" | "AUTH_INVALID" => bail!(Refusal::Expired),
                "RATE_LIMITED" => bail!(Refusal::Busy),
                _ => bail!(Unreached::Away),
            },
            other if other == kind && (about.is_none() || frame.text("connectionId") == about) => {
                return Ok(frame);
            }
            _ => {}
        }
    }
}

//! Pairing this computer with another device through a DSH relay (`dsh-pairing-v1`).
//!
//! The computer that is to be worked with makes an offer, which a phone scans and another computer
//! is given as text. That device then shows eight digits, and only once they are entered at the
//! first do both get credentials. Each pairing has keys of its own and one direction, so one can be
//! undone without the others.

use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use anyhow::{Result, anyhow, bail, ensure};
use hmac::{Hmac, KeyInit, Mac};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use ureq::Agent;

use super::noise::new_key;
use super::wire::{decode_bytes, encode_bytes};
use crate::herdr::RpcError;
use crate::system::i18n::{Lang, Trouble};

/// The version of the protocol's client, not of Karas.
pub(super) const CLIENT_VERSION: &str = "1.0.0";
const SESSIONS: &str = "/api/v1/device-pairing/sessions";
const RESOLVE: &str = "/api/v1/device-pairing/resolve";
const USED: Trouble = Trouble("the code was used or ran out", "配对码已使用或过期");
const REQUEST_LIMIT: Duration = Duration::from_secs(10);
const MOST_BYTES: u64 = 32_768;
const LONGEST_OFFER_MS: i64 = 240_000;
const POLL: Duration = Duration::from_secs(1);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Peer {
    pub device_id: String,
    pub identity_key: String,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Identity {
    pub device_id: String,
    pub identity_key: String,
    pub private_key: String,
}

impl Identity {
    fn new() -> Result<Self> {
        let (secret, key) = new_key()?;
        Ok(Self {
            device_id: uuid::Uuid::now_v7().to_string(),
            identity_key: encode_bytes(&key),
            private_key: encode_bytes(&secret),
        })
    }

    fn peer(&self) -> Peer {
        Peer { device_id: self.device_id.clone(), identity_key: self.identity_key.clone() }
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Tokens {
    pub access_token: String,
    pub access_token_expires_at: i64,
    pub refresh_token: String,
    pub refresh_token_expires_at: i64,
}

/// What this computer keeps of one pairing.
#[derive(Clone, Serialize, Deserialize)]
pub struct Binding {
    pub server: String,
    pub local: Identity,
    pub peer: Peer,
    pub tokens: Tokens,
}

/// What the phone scans. Nothing in it is secret for longer than the offer lasts.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Invite {
    pub server: String,
    pub ticket: String,
    pub host: Peer,
    pub expires_at: i64,
}

impl Invite {
    pub fn code(&self) -> String {
        encode_bytes(&serde_json::to_vec(self).expect("an invite is JSON"))
    }

    /// Whether this is meant to be a code, and not the address of a computer. A code is JSON, so it
    /// begins like this.
    pub fn is_like(text: &str) -> bool {
        text.trim().starts_with("eyJ")
    }

    /// What someone copied at the other computer. Its relay is asked nothing if it isn't a code.
    pub fn read(code: &str) -> Result<Self> {
        let refuse = || anyhow!(Trouble("not a pairing code", "配对码无效"));
        let plain: String = code.chars().filter(|c| !c.is_whitespace()).collect();
        let bytes = decode_bytes(&plain).map_err(|_| refuse())?;
        let invite: Self = serde_json::from_slice(&bytes).map_err(|_| refuse())?;
        let is_key = |key: &str| decode_bytes(key).is_ok_and(|key| key.len() == 32);
        let whole = is_key(&invite.ticket) && is_key(&invite.host.identity_key);
        let same = relay_origin(&invite.server).is_ok_and(|origin| origin == invite.server);
        ensure!(whole && same && !invite.host.device_id.is_empty(), refuse());
        ensure!(invite.expires_at > now_ms(), EXPIRED);
        ensure!(invite.expires_at <= now_ms() + LONGEST_OFFER_MS, WRONG_CLOCK);
        Ok(invite)
    }
}

/// Why a relay didn't do what it was asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// It couldn't be reached, or not right now.
    Lost,
    /// It was asked too often. It takes five offers a minute.
    Busy,
    /// This computer's access was taken back.
    Revoked,
    /// It doesn't take the credentials.
    Unauthorized,
    /// The access token is over. Another one can be had.
    Expired,
    /// The two devices aren't paired anymore.
    Unpaired,
    Refused(u16),
    /// It answered something else than a DSH relay does.
    Nonsense,
}

impl Refusal {
    fn zh(self) -> String {
        match self {
            Self::Lost => "连不上中继".into(),
            Self::Busy => "请求中继太频繁，请过一分钟再试".into(),
            Self::Revoked => "中继收回了这台电脑的访问权限".into(),
            Self::Unauthorized => "中继不接受这台电脑的凭证".into(),
            Self::Expired => "这台电脑的访问权限已过期".into(),
            Self::Unpaired => "配对已失效".into(),
            Self::Refused(status) => format!("中继拒绝了请求（{status}）"),
            Self::Nonsense => "对方的回应不像 DSH 中继".into(),
        }
    }
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::Lost => f.write_str("the relay can't be reached"),
            Self::Busy => f.write_str("the relay was asked too often, try again in a minute"),
            Self::Revoked => f.write_str("the relay took back this computer's access"),
            Self::Unauthorized => f.write_str("the relay doesn't accept this computer's credentials"),
            Self::Expired => f.write_str("this computer's access has run out"),
            Self::Unpaired => f.write_str("the devices aren't paired anymore"),
            Self::Refused(status) => write!(f, "the relay refused the request ({status})"),
            Self::Nonsense => f.write_str("this doesn't answer like a DSH relay"),
        }
    }
}

impl std::error::Error for Refusal {}

pub const EXPIRED: Trouble = Trouble("the code ran out", "配对码已过期");
const CANCELLED: Trouble = Trouble("pairing was cancelled", "配对已取消");
const WRONG_CLOCK: Trouble =
    Trouble("the clock of this computer or of the relay is wrong", "这台电脑或中继的时间不对");

/// Tells the user why pairing failed, as a sentence of its own.
pub fn explain(err: &anyhow::Error, lang: Lang) -> String {
    let trouble = err.downcast_ref::<Trouble>();
    if lang == Lang::Zh {
        if let Some(Trouble(_, zh)) = trouble {
            return zh.to_string();
        }
        if let Some(why) = err.downcast_ref::<Refusal>() {
            return why.zh();
        }
    }
    // Which method of herdr-core it was says nothing to who reads it.
    let told = || err.downcast_ref::<RpcError>().map(|err| err.message.clone());
    let text = trouble.map(Trouble::to_string).or_else(told).unwrap_or_else(|| format!("{err:#}"));
    let mut rest = text.chars();
    rest.next().map(|first| first.to_uppercase().chain(rest).collect()).unwrap_or_default()
}

/// The address of a relay, without a path. Only one on this computer may do without TLS.
pub fn relay_origin(input: &str) -> Result<String> {
    let text = input.trim().trim_end_matches('/').to_ascii_lowercase();
    let refuse = || {
        anyhow!(Trouble(
            "not the address of a relay, such as https://relay.example.com",
            "中继地址不对，应类似 https://relay.example.com"
        ))
    };
    let (scheme, host) = text.split_once("://").ok_or_else(refuse)?;
    let odd = |c: char| c.is_whitespace() || c.is_control() || "/\\?#@".contains(c);
    ensure!(!host.is_empty() && host.len() < 2048 && !host.contains(odd), refuse());
    let name = match host.strip_prefix('[') {
        Some(v6) => v6.split(']').next().unwrap_or_default(),
        None => host.split(':').next().unwrap_or_default(),
    };
    let here = matches!(name, "localhost" | "127.0.0.1" | "::1");
    ensure!(!name.is_empty() && (scheme == "https" || scheme == "http" && here), refuse());
    Ok(text)
}

pub(super) enum Ask<'a> {
    Get,
    Post(&'a str),
    Delete,
}

/// Asks the relay something. `path` starts with a slash.
pub(super) fn ask(
    server: &str,
    path: &str,
    ask: Ask,
    headers: &[(&str, &str)],
) -> Result<Value, Refusal> {
    let agent: Agent = Agent::config_builder()
        .timeout_global(Some(REQUEST_LIMIT))
        // Credentials go to the relay that was agreed on, and nowhere it points to.
        .max_redirects(0)
        .max_redirects_will_error(false)
        .http_status_as_error(false)
        .build()
        .into();
    let url = format!("{server}{path}");
    let answer = match ask {
        Ask::Post(body) => {
            let mut request = agent.post(&url).header("content-type", "application/json");
            for (name, value) in headers {
                request = request.header(*name, *value);
            }
            request.send(body)
        }
        Ask::Get | Ask::Delete => {
            let get = matches!(ask, Ask::Get);
            let mut request = if get { agent.get(&url) } else { agent.delete(&url) };
            for (name, value) in headers {
                request = request.header(*name, *value);
            }
            request.call()
        }
    };
    let mut answer = answer.map_err(|_| Refusal::Lost)?;
    let status = answer.status().as_u16();
    let text = answer.body_mut().with_config().limit(MOST_BYTES).read_to_string();
    let value: Option<Value> = text.ok().and_then(|text| serde_json::from_str(&text).ok());
    match status {
        200..=299 => value.ok_or(Refusal::Nonsense),
        401 | 403 => Err(refused_auth(value.as_ref())),
        429 => Err(Refusal::Busy),
        500.. => Err(Refusal::Lost),
        _ => Err(Refusal::Refused(status)),
    }
}

/// A proxy on the way can answer 401 or 403 too. Only what the relay itself says for good may end
/// a pairing.
fn refused_auth(answer: Option<&Value>) -> Refusal {
    let Some(error) = answer.map(|a| &a["error"]) else { return Refusal::Lost };
    let signed = error["requestId"].as_str().is_some_and(|id| !id.trim().is_empty());
    if !signed || error["retryable"] != false {
        return Refusal::Lost;
    }
    match error["code"].as_str() {
        Some("DEVICE_REVOKED") => Refusal::Revoked,
        Some("AUTH_INVALID") => Refusal::Unauthorized,
        Some("TOKEN_EXPIRED") => Refusal::Expired,
        Some("MEMBERSHIP_REQUIRED") => Refusal::Unpaired,
        _ => Refusal::Lost,
    }
}

fn read<T: for<'a> Deserialize<'a>>(value: Value) -> Result<T, Refusal> {
    // What it said stays out of messages and logs.
    serde_json::from_value(value).map_err(|_| Refusal::Nonsense)
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Device {
    #[serde(flatten)]
    peer: Peer,
    role: String,
}

impl Device {
    fn is(&self, role: &str, peer: &Peer) -> bool {
        self.role == role && self.peer == *peer
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Session {
    v: u8,
    session_id: String,
    host: Device,
    scan_secret: String,
    server_public_key: String,
    expires_at: i64,
}

impl Session {
    /// The channel of `own` to the relay, if this is the pairing with `host`.
    fn channel(self, side: &'static str, server: &str, host: &Peer, own: &Identity) -> Result<Channel> {
        let now = now_ms();
        ensure!(self.v == 1 && self.host.is("host", host), Refusal::Nonsense);
        ensure!(self.expires_at > now && self.expires_at <= now + LONGEST_OFFER_MS, WRONG_CLOCK);
        for key in [&self.scan_secret, &self.server_public_key] {
            ensure!(decode_bytes(key).is_ok_and(|key| key.len() == 32), Refusal::Nonsense);
        }
        // It becomes a part of paths.
        ensure!(uuid::Uuid::parse_str(&self.session_id).is_ok(), Refusal::Nonsense);
        Ok(Channel {
            side,
            server: server.to_string(),
            session: self.session_id,
            relay_key: self.server_public_key,
            secret: own.private_key.clone(),
            expires_at: self.expires_at,
        })
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Status {
    session_id: String,
    expires_at: i64,
    state: String,
    failure_reason: Option<String>,
    host: Device,
    mobile: Device,
    submission_id: Option<String>,
    attempt_consumed: bool,
    credentials: Option<Credentials>,
}

impl Status {
    /// Whether the device that shows the digits is paired. Fails if it won't be anymore.
    fn is_joined(&self) -> Result<bool> {
        match self.state.as_str() {
            "completed" => Ok(true),
            "claimed" | "approved" => Ok(false),
            "cancelled" => bail!(Trouble("cancelled on the other computer", "对方已取消")),
            "failed" if self.failure_reason.as_deref() == Some("verification_failed") => {
                bail!(Trouble("the digits didn't match", "数字不一致"))
            }
            _ => self.is_settled(),
        }
    }

    /// Whether the phone is paired. Fails if it won't be anymore.
    fn is_settled(&self) -> Result<bool> {
        match self.state.as_str() {
            "completed" => Ok(true),
            "approved" => Ok(false),
            "cancelled" => bail!(Trouble("cancelled on the other device", "对方已取消")),
            "expired" => bail!(EXPIRED),
            "failed" => match self.failure_reason.as_deref() {
                Some("verification_failed") => bail!(Trouble("the digits didn't match", "数字不一致")),
                Some(reason) if reason.ends_with("_LIMIT_REACHED") => {
                    bail!(Trouble("the relay is full", "中继设备已满"))
                }
                _ => bail!(Trouble("pairing failed at the relay", "中继配对失败")),
            },
            _ => bail!(Refusal::Nonsense),
        }
    }
}

#[derive(Deserialize)]
struct Credentials {
    device: Device,
    tokens: Tokens,
}

/// The account of a relay someone runs for themselves. Such a relay only pairs devices of which one
/// is known to the account. It is used once and not kept.
pub struct SignIn {
    pub account: String,
    pub password: String,
}

impl SignIn {
    fn register(&self, server: &str, device: &Value) -> Result<()> {
        let Self { account, password } = self;
        let login = json!({ "email": account, "password": password }).to_string();
        let session = match ask(server, "/api/v1/auth/login", Ask::Post(&login), &[]) {
            Err(Refusal::Unauthorized) => bail!(Trouble(
                "the relay doesn't know this account and password",
                "中继的账号或密码不对"
            )),
            answer => answer?,
        };
        let token = session["token"].as_str().ok_or(Refusal::Nonsense)?;
        let bearer = format!("Bearer {token}");
        let body = json!({ "v": 1, "device": device }).to_string();
        let registered =
            ask(server, "/api/v1/devices/register", Ask::Post(&body), &[("Authorization", &bearer)]);
        let out = ask(server, "/api/v1/auth/logout", Ask::Post("{}"), &[("Authorization", &bearer)]);
        if out.is_err() {
            log::info!("the relay didn't sign out, which it does by itself in a while");
        }
        registered?;
        Ok(())
    }
}

/// An offer to pair, until it is confirmed, cancelled or over.
pub struct Offer {
    pub invite: Invite,
    identity: Identity,
    channel: Channel,
}

/// How one end of a pairing talks to the relay until it has credentials: what it says is signed
/// with the key it pairs with.
struct Channel {
    /// `host` or `mobile`.
    side: &'static str,
    server: String,
    session: String,
    relay_key: String,
    secret: String,
    expires_at: i64,
}

impl Channel {
    /// Asks once more if the answer got lost. The same signed bytes don't count as another try.
    fn signed(&self, action: &str, body: &str) -> Result<Value> {
        ensure!(now_ms() < self.expires_at, EXPIRED);
        let answer = match self.sign_and_ask(action, body) {
            Err(Refusal::Lost) => self.sign_and_ask(action, body),
            answer => answer,
        };
        Ok(answer?)
    }

    fn sign_and_ask(&self, action: &str, body: &str) -> Result<Value, Refusal> {
        let path = match action {
            "claim" => format!("{SESSIONS}/{}/claim", self.session),
            _ => format!("{SESSIONS}/{}/{}/{action}", self.session, self.side),
        };
        let proof = self.proof(&path, body).ok_or(Refusal::Nonsense)?;
        ask(&self.server, &path, Ask::Post(body), &[("X-DSH-Pairing-Proof", &proof)])
    }

    fn is_of(&self, status: &Status) -> bool {
        status.session_id == self.session && status.expires_at == self.expires_at
    }

    fn cancel(&self) {
        if now_ms() < self.expires_at && self.sign_and_ask("cancel", "{}").is_err() {
            log::info!("a pairing wasn't cancelled and runs out by itself");
        }
    }

    /// Shows the relay that a request comes from whoever has the key the pairing began with.
    fn proof(&self, path: &str, body: &str) -> Option<String> {
        let key = |text: &str| <[u8; 32]>::try_from(decode_bytes(text).ok()?).ok();
        let shared = x25519_dalek::x25519(key(&self.secret)?, key(&self.relay_key)?);
        // HKDF, whose first block is all that is needed.
        let extracted = hmac(self.session.as_bytes(), &shared);
        let signing = hmac(&extracted, format!("dsh-pairing-v1/{}\x01", self.side).as_bytes());
        let digest: String = Sha256::digest(body).iter().map(|b| format!("{b:02x}")).collect();
        Some(encode_bytes(&hmac(&signing, format!("POST\n{path}\n{digest}").as_bytes())))
    }
}

impl Offer {
    /// `name` is what the relay calls this computer.
    pub fn make(server: &str, name: &str, sign_in: Option<&SignIn>) -> Result<Self> {
        let server = relay_origin(server)?;
        let identity = Identity::new()?;
        let device = descriptor(&identity, "host", name);
        if let Some(sign_in) = sign_in {
            sign_in.register(&server, &device)?;
        }
        let body = json!({ "v": 1, "device": device }).to_string();
        let session: Session = read(ask(&server, SESSIONS, Ask::Post(&body), &[])?)?;
        let host = identity.peer();
        let (ticket, expires_at) = (session.scan_secret.clone(), session.expires_at);
        let channel = session.channel("host", &server, &host, &identity)?;
        Ok(Self { invite: Invite { server, ticket, host, expires_at }, identity, channel })
    }

    /// Whether a phone has scanned it, and now shows its digits.
    pub fn is_scanned(&self) -> bool {
        self.status().is_ok_and(|status| status.state == "claimed")
    }

    /// Pairs with the phone that shows `digits`. The relay lets this be tried once, so a wrong
    /// number takes another offer.
    pub fn confirm(&self, digits: &str, cancelled: &AtomicBool) -> Result<Binding> {
        ensure!(
            digits.len() == 8 && digits.bytes().all(|b| b.is_ascii_digit()),
            Trouble("enter the eight digits the phone shows", "请输入手机上显示的八位数字")
        );
        // Whoever scanned it is settled before the digits are given away.
        let first = self.status()?;
        ensure!(
            first.state == "claimed" && !first.attempt_consumed && first.submission_id.is_none(),
            Trouble("this code was used already", "这个二维码已经用过")
        );
        let phone = first.mobile.peer;
        let submission = uuid::Uuid::now_v7().to_string();
        let body = json!({ "submissionId": submission, "verificationCode": digits }).to_string();
        let mut status = self.read_status(self.channel.signed("confirm", &body)?)?;
        loop {
            ensure!(
                status.mobile.is("client", &phone),
                Trouble("another phone took the place of the first", "扫码的手机中途换成了另一台")
            );
            let settled = status.is_settled()?;
            let ours = status.submission_id.as_deref() == Some(&submission);
            ensure!(ours, Trouble("the relay lost the confirmation", "中继丢失了这次确认"));
            if settled {
                let given = status.credentials.ok_or(Refusal::Nonsense)?;
                ensure!(given.device.is("host", &self.identity.peer()), Refusal::Nonsense);
                let (server, local) = (self.invite.server.clone(), self.identity.clone());
                return Ok(Binding { server, local, peer: phone, tokens: usable(given.tokens)? });
            }
            ensure!(!cancelled.load(Ordering::Relaxed), CANCELLED);
            std::thread::sleep(POLL);
            status = self.status()?;
        }
    }

    pub fn cancel(&self) {
        self.channel.cancel();
    }

    fn status(&self) -> Result<Status> {
        self.read_status(self.channel.signed("status", "{}")?)
    }

    fn read_status(&self, value: Value) -> Result<Status> {
        let status: Status = read(value)?;
        let same = self.channel.is_of(&status);
        let (host, phone) = (self.identity.peer(), &status.mobile);
        let other = phone.role == "client"
            && phone.peer.device_id != host.device_id
            && phone.peer.identity_key != host.identity_key;
        ensure!(same && other && status.host.is("host", &host), Refusal::Nonsense);
        Ok(status)
    }
}

/// What this computer does with a code from another that it is to work with.
pub struct Join {
    /// What to enter at the other computer.
    pub digits: String,
    pub expires_at: i64,
    host: Peer,
    identity: Identity,
    channel: Channel,
}

impl Join {
    /// Takes the code. `name` is what the relay calls this computer.
    pub fn claim(code: &str, name: &str) -> Result<Self> {
        let Invite { server, ticket, host, expires_at } = Invite::read(code)?;
        let body = json!({ "ticket": ticket }).to_string();
        let session: Session = match ask(&server, RESOLVE, Ask::Post(&body), &[]) {
            Err(Refusal::Refused(404)) => bail!(USED),
            answer => read(answer?)?,
        };
        ensure!(session.scan_secret == ticket && session.expires_at == expires_at, Refusal::Nonsense);
        let identity = Identity::new()?;
        let channel = session.channel("mobile", &server, &host, &identity)?;
        let device = descriptor(&identity, "client", name);
        let body = json!({ "scanSecret": ticket, "device": device }).to_string();
        let claimed = match channel.signed("claim", &body) {
            Err(err) if matches!(err.downcast_ref(), Some(Refusal::Refused(409))) => bail!(USED),
            claimed => claimed?,
        };
        let digits = claimed["verificationCode"].as_str().unwrap_or_default().to_string();
        let whole = digits.len() == 8 && digits.bytes().all(|b| b.is_ascii_digit());
        ensure!(whole && claimed["state"] == "claimed", Refusal::Nonsense);
        Ok(Self { digits, expires_at, host, identity, channel })
    }

    /// The pairing, once the digits were entered at the other computer. Fails if they won't be.
    pub fn look(&self) -> Result<Option<Binding>> {
        let status: Status = read(self.channel.signed("status", "{}")?)?;
        let own = self.identity.peer();
        ensure!(
            self.channel.is_of(&status)
                && status.host.is("host", &self.host)
                && status.mobile.is("client", &own),
            Refusal::Nonsense
        );
        if !status.is_joined()? {
            return Ok(None);
        }
        let given = status.credentials.ok_or(Refusal::Nonsense)?;
        ensure!(given.device.is("client", &own), Refusal::Nonsense);
        Ok(Some(Binding {
            server: self.channel.server.clone(),
            local: self.identity.clone(),
            peer: self.host.clone(),
            tokens: usable(given.tokens)?,
        }))
    }

    pub fn cancel(&self) {
        self.channel.cancel();
    }
}

fn descriptor(identity: &Identity, role: &str, name: &str) -> Value {
    json!({
        "deviceId": identity.device_id,
        "identityKey": identity.identity_key,
        "role": role,
        "name": name,
        "platform": "desktop",
        "clientVersion": CLIENT_VERSION,
    })
}

fn hmac(key: &[u8], message: &[u8]) -> [u8; 32] {
    let mut mac = Hmac::<Sha256>::new_from_slice(key).expect("a key of any length");
    mac.update(message);
    mac.finalize().into_bytes().into()
}

fn usable(tokens: Tokens) -> Result<Tokens> {
    let now = now_ms();
    let fits = |token: &str| (16..=8192).contains(&token.len());
    ensure!(fits(&tokens.access_token) && fits(&tokens.refresh_token), Refusal::Nonsense);
    ensure!(
        tokens.access_token_expires_at > now && tokens.refresh_token_expires_at > now,
        Trouble("the relay's credentials have run out", "中继给的凭证已经过期")
    );
    Ok(tokens)
}

/// New credentials for the ones that run out. The old ones are of no use after that, so these have
/// to be kept before anything else is done.
pub fn refresh(binding: &Binding) -> Result<Tokens> {
    let Tokens { refresh_token, refresh_token_expires_at, .. } = &binding.tokens;
    if *refresh_token_expires_at <= now_ms() {
        bail!(Refusal::Unauthorized);
    }
    let body = json!({ "deviceId": binding.local.device_id, "refreshToken": refresh_token });
    let answer = ask(&binding.server, "/api/v1/auth/refresh", Ask::Post(&body.to_string()), &[])?;
    let tokens = usable(read(answer)?)?;
    ensure!(tokens.refresh_token != *refresh_token, Refusal::Nonsense);
    Ok(tokens)
}

/// Tells the relay that the two may not connect anymore, whichever of them this is.
pub fn forget(binding: &Binding) -> Result<(), Refusal> {
    let soon = now_ms() + 10_000;
    let fresh = (binding.tokens.access_token_expires_at < soon).then(|| refresh(binding));
    let tokens = match fresh {
        None => binding.tokens.clone(),
        Some(Ok(tokens)) => tokens,
        Some(Err(err)) => return Err(err.downcast().unwrap_or(Refusal::Lost)),
    };
    let path = format!("/api/v1/device-memberships/{}", binding.peer.device_id);
    let bearer = format!("Bearer {}", tokens.access_token);
    ask(&binding.server, &path, Ask::Delete, &[("Authorization", &bearer)])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reason_is_told_without_what_was_called() {
        let (method, kind) = ("machine.add".to_string(), "failed".to_string());
        let err = RpcError { method, kind, message: "no route to host".into() };
        assert_eq!(explain(&err.into(), Lang::En), "No route to host");
    }

    #[test]
    fn secrets_only_go_to_relays_with_tls_or_on_this_computer() {
        for (input, origin) in [
            (" https://Relay.example.com/ ", "https://relay.example.com"),
            ("https://relay.example.com:8443", "https://relay.example.com:8443"),
            ("http://localhost:8080", "http://localhost:8080"),
            ("http://[::1]:80", "http://[::1]:80"),
        ] {
            assert_eq!(relay_origin(input).unwrap(), origin);
        }
        for input in [
            "relay.example.com",
            "http://relay.example.com",
            "http://localhost.example.com",
            "https://user@relay.example.com",
            "https://relay.example.com/path",
            "https://relay.example.com?a",
            "wss://relay.example.com",
            "https://",
        ] {
            assert!(relay_origin(input).is_err(), "{input}");
        }
    }

    #[test]
    fn only_the_relays_own_word_ends_a_pairing() {
        let said = |code: &str, retryable: bool| {
            json!({ "error": { "code": code, "message": "m", "requestId": "r", "retryable": retryable } })
        };
        assert_eq!(refused_auth(Some(&said("DEVICE_REVOKED", false))), Refusal::Revoked);
        assert_eq!(refused_auth(Some(&said("TOKEN_EXPIRED", false))), Refusal::Expired);
        assert_eq!(refused_auth(Some(&said("MEMBERSHIP_REQUIRED", false))), Refusal::Unpaired);
        for other in [said("DEVICE_REVOKED", true), json!({ "error": "forbidden" }), json!(null)] {
            assert_eq!(refused_auth(Some(&other)), Refusal::Lost);
        }
        assert_eq!(refused_auth(None), Refusal::Lost);
    }

    #[test]
    fn pairing_goes_on_only_while_the_relay_works_on_it() {
        let device = |role: &str| json!({ "deviceId": role, "identityKey": role, "role": role });
        let settled = |state: &str, reason: Value| {
            let status = json!({
                "sessionId": "s", "expiresAt": 1, "state": state, "failureReason": reason,
                "host": device("host"), "mobile": device("client"), "submissionId": "i",
                "attemptConsumed": true, "credentials": null,
            });
            read::<Status>(status).unwrap().is_settled().map_err(|err| err.to_string())
        };
        assert_eq!(settled("completed", Value::Null), Ok(true));
        assert_eq!(settled("approved", Value::Null), Ok(false));
        let wrong = settled("failed", json!("verification_failed"));
        assert_eq!(wrong, Err("the digits didn't match".into()));
        for ended in ["failed", "cancelled", "expired", "claimed", "something new"] {
            assert!(settled(ended, Value::Null).is_err(), "{ended}");
        }
    }
}

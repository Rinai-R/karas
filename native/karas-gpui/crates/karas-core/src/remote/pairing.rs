//! Pairing this computer with a phone through a DSH relay (`dsh-pairing-v1`).
//!
//! The computer makes an offer, which the phone scans. The phone then shows eight digits, and only
//! once they are entered here do both get credentials. Each pairing has keys of its own, so one
//! can be undone without the others.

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
use crate::i18n::Lang;

/// The version of the protocol's client, not of Karas.
pub(super) const CLIENT_VERSION: &str = "1.0.0";
const SESSIONS: &str = "/api/v1/device-pairing/sessions";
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
            Self::Refused(status) => write!(f, "the relay refused the request ({status})"),
            Self::Nonsense => f.write_str("this doesn't answer like a DSH relay"),
        }
    }
}

impl std::error::Error for Refusal {}

/// What went wrong while pairing, in English and Chinese.
#[derive(Debug, Clone, Copy)]
pub struct Trouble(pub(super) &'static str, pub(super) &'static str);

pub const EXPIRED: Trouble = Trouble("the code ran out", "二维码已过期");

impl fmt::Display for Trouble {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(self.0)
    }
}

impl std::error::Error for Trouble {}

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
    let text = trouble.map_or_else(|| format!("{err:#}"), Trouble::to_string);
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
    /// Whether the phone is paired. Fails if it won't be anymore.
    fn is_settled(&self) -> Result<bool> {
        match self.state.as_str() {
            "completed" => Ok(true),
            "approved" => Ok(false),
            "cancelled" => bail!(Trouble("pairing was cancelled on the phone", "手机上取消了配对")),
            "expired" => bail!(EXPIRED),
            "failed" => match self.failure_reason.as_deref() {
                Some("verification_failed") => bail!(Trouble(
                    "these weren't the digits the phone shows",
                    "数字和手机上显示的不一致"
                )),
                Some(reason) if reason.ends_with("_LIMIT_REACHED") => {
                    bail!(Trouble("the relay takes no more devices", "中继的设备数量已满"))
                }
                _ => bail!(Trouble("the relay didn't pair the phone", "中继没有完成配对")),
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
    session: String,
    relay_key: String,
}

impl Offer {
    /// `name` is what the relay calls this computer.
    pub fn make(server: &str, name: &str, sign_in: Option<&SignIn>) -> Result<Self> {
        let server = relay_origin(server)?;
        let identity = Identity::new()?;
        let device = descriptor(&identity, name);
        if let Some(sign_in) = sign_in {
            sign_in.register(&server, &device)?;
        }
        let body = json!({ "v": 1, "device": device }).to_string();
        let session: Session = read(ask(&server, SESSIONS, Ask::Post(&body), &[])?)?;
        let host = identity.peer();
        let now = now_ms();
        ensure!(session.v == 1 && session.host.is("host", &host), Refusal::Nonsense);
        ensure!(
            session.expires_at > now && session.expires_at <= now + LONGEST_OFFER_MS,
            Trouble(
                "the clock of this computer or of the relay is wrong",
                "这台电脑或中继的时间不对"
            )
        );
        for key in [&session.scan_secret, &session.server_public_key] {
            ensure!(decode_bytes(key).is_ok_and(|key| key.len() == 32), Refusal::Nonsense);
        }
        // It becomes a part of paths.
        ensure!(uuid::Uuid::parse_str(&session.session_id).is_ok(), Refusal::Nonsense);
        let (ticket, expires_at) = (session.scan_secret, session.expires_at);
        Ok(Self {
            invite: Invite { server, ticket, host, expires_at },
            identity,
            session: session.session_id,
            relay_key: session.server_public_key,
        })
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
        let mut status = self.read_status(self.signed("confirm", &body)?)?;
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
            ensure!(!cancelled.load(Ordering::Relaxed), Trouble("pairing was cancelled", "配对已取消"));
            std::thread::sleep(POLL);
            status = self.status()?;
        }
    }

    pub fn cancel(&self) {
        if now_ms() < self.invite.expires_at && self.sign_and_ask("cancel", "{}").is_err() {
            log::info!("a pairing offer wasn't cancelled and runs out by itself");
        }
    }

    fn status(&self) -> Result<Status> {
        self.read_status(self.signed("status", "{}")?)
    }

    fn read_status(&self, value: Value) -> Result<Status> {
        let status: Status = read(value)?;
        let same = status.session_id == self.session && status.expires_at == self.invite.expires_at;
        let (host, phone) = (self.identity.peer(), &status.mobile);
        let other = phone.role == "client"
            && phone.peer.device_id != host.device_id
            && phone.peer.identity_key != host.identity_key;
        ensure!(same && other && status.host.is("host", &host), Refusal::Nonsense);
        Ok(status)
    }

    /// Asks once more if the answer got lost. The same signed bytes don't count as another try.
    fn signed(&self, action: &str, body: &str) -> Result<Value> {
        ensure!(now_ms() < self.invite.expires_at, EXPIRED);
        let answer = match self.sign_and_ask(action, body) {
            Err(Refusal::Lost) => self.sign_and_ask(action, body),
            answer => answer,
        };
        Ok(answer?)
    }

    fn sign_and_ask(&self, action: &str, body: &str) -> Result<Value, Refusal> {
        let path = format!("{SESSIONS}/{}/host/{action}", self.session);
        let proof = proof(&self.identity.private_key, &self.relay_key, &self.session, &path, body)
            .ok_or(Refusal::Nonsense)?;
        ask(&self.invite.server, &path, Ask::Post(body), &[("X-DSH-Pairing-Proof", &proof)])
    }
}

fn descriptor(identity: &Identity, name: &str) -> Value {
    json!({
        "deviceId": identity.device_id,
        "identityKey": identity.identity_key,
        "role": "host",
        "name": name,
        "platform": "desktop",
        "clientVersion": CLIENT_VERSION,
    })
}

/// Shows the relay that a request comes from whoever has the key the offer was made with.
fn proof(secret: &str, relay_key: &str, session: &str, path: &str, body: &str) -> Option<String> {
    let key = |text: &str| <[u8; 32]>::try_from(decode_bytes(text).ok()?).ok();
    let shared = x25519_dalek::x25519(key(secret)?, key(relay_key)?);
    // HKDF, whose first block is all that is needed.
    let extracted = hmac(session.as_bytes(), &shared);
    let signing = hmac(&extracted, b"dsh-pairing-v1/host\x01");
    let digest: String = Sha256::digest(body).iter().map(|b| format!("{b:02x}")).collect();
    Some(encode_bytes(&hmac(&signing, format!("POST\n{path}\n{digest}").as_bytes())))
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

/// Tells the relay that the phone may not connect anymore.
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
        assert_eq!(wrong, Err("these weren't the digits the phone shows".into()));
        for ended in ["failed", "cancelled", "expired", "claimed", "something new"] {
            assert!(settled(ended, Value::Null).is_err(), "{ended}");
        }
    }
}

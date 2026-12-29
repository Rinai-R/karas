//! Phones on the same network connect to this computer without a relay between them.
//!
//! The greeting is the one of a relayed connection, so only a paired phone gets an answer, and what
//! follows is encrypted between both ends the same way. The phone learns where to connect to from
//! this computer, each time it says hello.

use std::collections::HashSet;
use std::ffi::CStr;
use std::net::{Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result, ensure};
use serde_json::json;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{Semaphore, watch};
use tokio::time::timeout;
use tokio_tungstenite::{MaybeTlsStream, accept_async_with_config};

use super::link::{Connection, Host, Line, Socket, read, socket_config, write};
use super::noise::{Ends, Noise, Role};
use super::pairing::Binding;
use super::wire::{Limits, decode_bytes, encode_bytes};

/// Tried first, so that phones find it again after a restart.
const PORT: u16 = 47_821;
/// How long someone may take to show that they are paired.
const GREETING_LIMIT: Duration = Duration::from_secs(10);
/// How many may be about to at once. They can be anyone on the network.
const MOST_STRANGERS: usize = 16;

/// A pairing someone may connect under.
pub(super) struct Known {
    pub binding: Binding,
    pub host: Arc<dyn Host>,
    /// Its other end is dropped once the pairing is over.
    pub until: watch::Receiver<()>,
}

/// Finds the pairing between these two devices, computer first, if there still is one.
pub(super) type Find = dyn Fn(&str, &str) -> Option<Known> + Send + Sync;

pub(super) fn listen() -> Result<std::net::TcpListener> {
    let at = |port| std::net::TcpListener::bind(SocketAddr::from((Ipv4Addr::UNSPECIFIED, port)));
    let listener = at(PORT).or_else(|_| at(0)).context("no port to listen on")?;
    listener.set_nonblocking(true)?;
    Ok(listener)
}

pub(super) async fn serve(listener: std::net::TcpListener, find: Arc<Find>) -> Result<()> {
    let listener = TcpListener::from_std(listener)?;
    let strangers = Arc::new(Semaphore::new(MOST_STRANGERS));
    loop {
        let stream = match listener.accept().await {
            Ok((stream, _)) => stream,
            Err(err) => {
                // Such as too many open files, which may pass.
                log::warn!("a phone couldn't connect directly: {err}");
                tokio::time::sleep(Duration::from_secs(1)).await;
                continue;
            }
        };
        let Ok(stranger) = strangers.clone().try_acquire_owned() else { continue };
        let find = find.clone();
        tokio::spawn(async move {
            let met = timeout(GREETING_LIMIT, meet(stream, &*find)).await;
            drop(stranger);
            match met {
                Ok(Ok((connection, line, mut until))) => tokio::select! {
                    () = connection.run_direct(line) => {}
                    _ = until.changed() => {}
                },
                Ok(Err(err)) => log::info!("someone didn't get in directly: {err:#}"),
                Err(_) => log::info!("someone connected directly and didn't say who they are"),
            }
        });
    }
}

async fn meet(stream: TcpStream, find: &Find) -> Result<(Connection, Line, watch::Receiver<()>)> {
    stream.set_nodelay(true)?;
    let limits = Limits::default();
    let stream = MaybeTlsStream::Plain(stream);
    let mut socket: Socket = accept_async_with_config(stream, Some(socket_config())).await?;
    let hello = read(&mut socket, limits).await?;
    ensure!(hello.kind == "direct.hello", "it began with {}", hello.kind);
    let said = |name: &str| hello.text(name).with_context(|| format!("it gave no {name}"));
    let id = said("connectionId")?.to_string();
    let found = find(said("hostDeviceId")?, said("clientDeviceId")?);
    let Known { binding, host, until } = found.context("it isn't paired")?;
    let mut noise = Noise::new(&Ends {
        role: Role::Host,
        connection: &id,
        own_id: &binding.local.device_id,
        own_secret: &decode_bytes(&binding.local.private_key)?,
        peer_id: &binding.peer.device_id,
        peer_key: &decode_bytes(&binding.peer.identity_key)?,
    })?;
    noise.meet(&decode_bytes(said("data")?)?)?;
    let answer = json!({ "connectionId": id, "data": encode_bytes(&noise.greet()?) });
    write(&mut socket, "direct.ready", answer, limits).await?;
    Ok((Connection::direct(id, binding, host), Line::new(noise, Some(socket)), until))
}

/// Where phones on the networks this computer is in can reach it.
pub(super) fn addresses(port: u16) -> Vec<String> {
    let mut seen = HashSet::new();
    let own = own_addresses().into_iter().filter(|ip| is_near(*ip) && seen.insert(*ip));
    own.map(|ip| SocketAddr::from((ip, port)).to_string()).collect()
}

/// In a private network, or one that Tailscale makes. A public address isn't told to anyone.
fn is_near(ip: Ipv4Addr) -> bool {
    let [a, b, ..] = ip.octets();
    ip.is_private() || a == 100 && (64..128).contains(&b)
}

fn own_addresses() -> Vec<Ipv4Addr> {
    let mut found = Vec::new();
    let mut list: *mut libc::ifaddrs = std::ptr::null_mut();
    // SAFETY: on success `list` is a linked list that stays valid until `freeifaddrs`, and an
    // address of the family AF_INET is a `sockaddr_in`.
    unsafe {
        if libc::getifaddrs(&mut list) != 0 {
            log::warn!("this computer's addresses aren't known: {}", std::io::Error::last_os_error());
            return found;
        }
        let mut at = list;
        while let Some(entry) = at.as_ref() {
            at = entry.ifa_next;
            let up = entry.ifa_flags & libc::IFF_UP as u32 != 0;
            // Networks of virtual machines and containers lead no phone here.
            let bridge = CStr::from_ptr(entry.ifa_name).to_bytes().starts_with(b"bridge");
            if !up || bridge || entry.ifa_addr.is_null() {
                continue;
            }
            if i32::from((*entry.ifa_addr).sa_family) == libc::AF_INET {
                let address = &*entry.ifa_addr.cast::<libc::sockaddr_in>();
                found.push(Ipv4Addr::from(u32::from_be(address.sin_addr.s_addr)));
            }
        }
        libc::freeifaddrs(list);
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_near_addresses_are_told() {
        let near = |ip: &str| is_near(ip.parse().unwrap());
        for ip in ["192.168.1.8", "10.0.0.2", "172.16.4.1", "100.84.2.6"] {
            assert!(near(ip), "{ip}");
        }
        for ip in ["127.0.0.1", "8.8.8.8", "100.128.0.1", "169.254.1.1"] {
            assert!(!near(ip), "{ip}");
        }
    }
}

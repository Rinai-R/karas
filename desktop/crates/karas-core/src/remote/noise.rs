//! What two paired devices say to each other is encrypted between them, so the relay that carries
//! it can't read or change it. Each knows the other's key from when they were paired.

use anyhow::{Result, bail, ensure};
use snow::{Builder, HandshakeState, TransportState};

const PATTERN: &str = "Noise_IK_25519_ChaChaPoly_SHA256";
/// The most bytes one encrypted packet can have.
const MAX_PACKET: usize = 65_535;
const TAG: usize = 16;

/// A new secret and the key that belongs to it.
pub fn new_key() -> Result<(Vec<u8>, Vec<u8>)> {
    let pair = Builder::new(PATTERN.parse()?).generate_keypair()?;
    Ok((pair.private, pair.public))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// The computer that is worked with.
    Host,
    /// The device it is worked with from. It speaks first.
    Client,
}

/// One end of a connection: its own key and what it expects of the other.
pub struct Ends<'a> {
    pub role: Role,
    pub connection: &'a str,
    pub own_id: &'a str,
    pub own_secret: &'a [u8],
    pub peer_id: &'a str,
    pub peer_key: &'a [u8],
}

enum State {
    Greeting(Box<HandshakeState>),
    Ready(TransportState),
    /// Something was wrong once. Nothing more is taken from or sent to the other end.
    Broken,
}

pub struct Noise {
    state: State,
    peer_key: Vec<u8>,
}

impl Noise {
    pub fn new(ends: &Ends) -> Result<Self> {
        let Ends { role, connection, own_id, own_secret, peer_id, peer_key } = *ends;
        for name in [connection, own_id, peer_id] {
            ensure!(!name.is_empty() && !name.contains('\0'), "not a usable name: {name:?}");
        }
        ensure!(own_secret.len() == 32 && peer_key.len() == 32, "a key has 32 bytes");
        let (host, client) = match role {
            Role::Host => (own_id, peer_id),
            Role::Client => (peer_id, own_id),
        };
        // A greeting taken from another connection doesn't fit this one.
        let about = format!("DSH-REMOTE\0v=1\0connection={connection}\0host={host}\0client={client}");
        let builder = Builder::new(PATTERN.parse()?)
            .local_private_key(own_secret)?
            .prologue(about.as_bytes())?;
        let state = match role {
            Role::Host => builder.build_responder()?,
            Role::Client => builder.remote_public_key(peer_key)?.build_initiator()?,
        };
        Ok(Self { state: State::Greeting(Box::new(state)), peer_key: peer_key.to_vec() })
    }

    /// This end's part of the greeting.
    pub fn greet(&mut self) -> Result<Vec<u8>> {
        let mut state = self.greeting()?;
        ensure!(state.is_my_turn(), "the other end greets first");
        let mut packet = vec![0; 256];
        let len = state.write_message(&[], &mut packet)?;
        packet.truncate(len);
        self.go_on(state)?;
        Ok(packet)
    }

    /// Takes the other end's part, and makes sure it is the device this one was paired with.
    pub fn meet(&mut self, packet: &[u8]) -> Result<()> {
        let mut state = self.greeting()?;
        ensure!(!state.is_my_turn(), "a greeting came out of turn");
        let mut said = vec![0; packet.len()];
        let len = state.read_message(packet, &mut said)?;
        ensure!(len == 0, "a greeting says nothing else");
        ensure!(
            state.get_remote_static() == Some(self.peer_key.as_slice()),
            "this isn't the device it was paired with"
        );
        self.go_on(state)
    }

    pub fn encrypt(&mut self, plain: &[u8]) -> Result<Vec<u8>> {
        ensure!(plain.len() + TAG <= MAX_PACKET, "a packet is too large");
        let mut packet = vec![0; plain.len() + TAG];
        self.transport(|state| state.write_message(plain, &mut packet))?;
        Ok(packet)
    }

    /// Fails for a packet that was changed, left out, repeated or put in another order.
    pub fn decrypt(&mut self, packet: &[u8]) -> Result<Vec<u8>> {
        ensure!((TAG..=MAX_PACKET).contains(&packet.len()), "not an encrypted packet");
        let mut plain = vec![0; packet.len()];
        let len = self.transport(|state| state.read_message(packet, &mut plain))?;
        plain.truncate(len);
        Ok(plain)
    }

    /// The greeting so far. It is gone if what follows fails.
    fn greeting(&mut self) -> Result<Box<HandshakeState>> {
        match std::mem::replace(&mut self.state, State::Broken) {
            State::Greeting(state) => Ok(state),
            _ => bail!("no greeting is due"),
        }
    }

    fn go_on(&mut self, state: Box<HandshakeState>) -> Result<()> {
        self.state = if state.is_handshake_finished() {
            State::Ready(state.into_transport_mode()?)
        } else {
            State::Greeting(state)
        };
        Ok(())
    }

    fn transport(
        &mut self,
        run: impl FnOnce(&mut TransportState) -> Result<usize, snow::Error>,
    ) -> Result<usize> {
        let State::Ready(state) = &mut self.state else { bail!("the devices haven't met yet") };
        let done = run(state);
        if done.is_err() {
            self.state = State::Broken;
        }
        Ok(done?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Device {
        id: &'static str,
        secret: Vec<u8>,
        key: Vec<u8>,
    }

    fn device(id: &'static str) -> Device {
        let pair = Builder::new(PATTERN.parse().unwrap()).generate_keypair().unwrap();
        Device { id, secret: pair.private, key: pair.public }
    }

    fn end(role: Role, connection: &str, own: &Device, peer: &Device) -> Noise {
        Noise::new(&Ends {
            role,
            connection,
            own_id: own.id,
            own_secret: &own.secret,
            peer_id: peer.id,
            peer_key: &peer.key,
        })
        .unwrap()
    }

    #[test]
    fn paired_devices_understand_each_other_and_notice_any_change() {
        let (mac, phone) = (device("mac"), device("phone"));
        let mut host = end(Role::Host, "c", &mac, &phone);
        let mut client = end(Role::Client, "c", &phone, &mac);
        assert!(host.encrypt(b"early").is_err());
        host.meet(&client.greet().unwrap()).unwrap();
        client.meet(&host.greet().unwrap()).unwrap();

        let packet = host.encrypt("你好".as_bytes()).unwrap();
        assert_eq!(client.decrypt(&packet).unwrap(), "你好".as_bytes());
        let mut changed = client.encrypt(b"yes").unwrap();
        changed[0] ^= 1;
        assert!(host.decrypt(&changed).is_err());
        assert!(client.decrypt(&packet).is_err(), "it was said twice");
        assert!(client.encrypt(b"more").is_err(), "it goes on after that");
    }

    #[test]
    fn only_the_paired_device_on_this_connection_gets_in() {
        let (mac, phone, other) = (device("mac"), device("phone"), device("phone"));
        let host = || end(Role::Host, "c", &mac, &phone);
        // Another key under the same name, and a greeting from another connection.
        assert!(host().meet(&end(Role::Client, "c", &other, &mac).greet().unwrap()).is_err());
        assert!(host().meet(&end(Role::Client, "d", &phone, &mac).greet().unwrap()).is_err());
        let mut waiting = host();
        assert!(waiting.greet().is_err() && waiting.greet().is_err());
    }
}

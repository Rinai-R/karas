//! The JSON frames spoken with a DSH relay, version 1 of its protocol.

use std::fmt;

use anyhow::{Context, Result, ensure};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::de::{self, Deserialize, Deserializer, MapAccess, SeqAccess, Visitor};
use serde_json::{Map, Value, json};

pub type Payload = Map<String, Value>;

/// The largest frames either side takes, in bytes. The relay may ask for less.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    pub control: usize,
    pub relay: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self { control: 65_536, relay: 1_048_576 }
    }
}

impl Limits {
    fn check(&self, kind: &str, size: usize) -> Result<()> {
        let most = if kind == "relay" { self.relay } else { self.control };
        ensure!(size <= most, "a {kind} frame of {size} bytes is too large");
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Frame {
    pub kind: String,
    pub payload: Payload,
}

impl Frame {
    pub fn text(&self, field: &str) -> Option<&str> {
        self.payload.get(field)?.as_str().filter(|text| !text.is_empty())
    }
}

pub fn encode_bytes(bytes: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(bytes)
}

pub fn decode_bytes(text: &str) -> Result<Vec<u8>> {
    URL_SAFE_NO_PAD.decode(text).context("not unpadded base64url")
}

pub fn encode(kind: &str, payload: Value, limits: Limits) -> Result<String> {
    let frame = json!({
        "v": 1,
        "id": uuid::Uuid::now_v7().to_string(),
        "type": kind,
        "timestamp": chrono::Utc::now().timestamp_millis(),
        "payload": payload,
    });
    let text = frame.to_string();
    limits.check(kind, text.len())?;
    Ok(text)
}

pub fn decode(text: &str, limits: Limits) -> Result<Frame> {
    ensure!(text.len() <= limits.control.max(limits.relay), "a frame is too large");
    let Unique(Value::Object(mut frame)) = serde_json::from_str(text)? else {
        anyhow::bail!("a frame is an object");
    };
    ensure!(frame.len() == 5 && frame.get("v") == Some(&json!(1)), "not a frame of version 1");
    let named = |field: &str| frame.get(field).and_then(Value::as_str).is_some_and(|t| !t.is_empty());
    let dated = frame.get("timestamp").and_then(Value::as_i64).is_some_and(|at| at > 0);
    ensure!(named("id") && named("type") && dated, "a frame lacks its head");
    let (Some(Value::String(kind)), Some(Value::Object(payload))) =
        (frame.remove("type"), frame.remove("payload"))
    else {
        anyhow::bail!("a frame lacks its payload");
    };
    limits.check(&kind, text.len())?;
    Ok(Frame { kind, payload })
}

/// JSON in which no object names a field twice. Readers differ in which of the two they believe,
/// so one could be shown another device than the next.
struct Unique(Value);

impl<'de> Deserialize<'de> for Unique {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Reader;

        impl<'de> Visitor<'de> for Reader {
            type Value = Unique;

            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("JSON")
            }

            fn visit_unit<E>(self) -> Result<Unique, E> {
                Ok(Unique(Value::Null))
            }

            fn visit_bool<E>(self, v: bool) -> Result<Unique, E> {
                Ok(Unique(v.into()))
            }

            fn visit_i64<E>(self, v: i64) -> Result<Unique, E> {
                Ok(Unique(v.into()))
            }

            fn visit_u64<E>(self, v: u64) -> Result<Unique, E> {
                Ok(Unique(v.into()))
            }

            fn visit_f64<E>(self, v: f64) -> Result<Unique, E> {
                Ok(Unique(v.into()))
            }

            fn visit_str<E>(self, v: &str) -> Result<Unique, E> {
                Ok(Unique(v.into()))
            }

            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Unique, A::Error> {
                let mut items = Vec::new();
                while let Some(Unique(item)) = seq.next_element()? {
                    items.push(item);
                }
                Ok(Unique(items.into()))
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Unique, A::Error> {
                let mut fields = Map::new();
                while let Some((name, Unique(value))) = map.next_entry::<String, _>()? {
                    if fields.insert(name, value).is_some() {
                        return Err(de::Error::custom("a field is there twice"));
                    }
                }
                Ok(Unique(fields.into()))
            }
        }

        deserializer.deserialize_any(Reader)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_that_could_be_read_in_two_ways_are_refused() {
        let limits = Limits::default();
        let text = encode("ping", json!({ "nonce": "n" }), limits).unwrap();
        let frame = decode(&text, limits).unwrap();
        assert_eq!((frame.kind.as_str(), frame.text("nonce")), ("ping", Some("n")));

        let head = r#""v":1,"id":"a","timestamp":1,"type":"ping""#;
        assert!(decode(&format!(r#"{{{head},"payload":{{}}}}"#), limits).is_ok());
        for payload in [
            r#""payload":{"to":"a","to":"b"}"#,
            // The same name, spelled with an escape.
            r#""payload":{"to":"a","\u0074o":"b"}"#,
            r#""payload":{"in":[{"to":1,"to":2}]}"#,
            r#""payload":{},"payload":{}"#,
            r#""payload":{},"more":1"#,
            r#""payload":[]"#,
        ] {
            assert!(decode(&format!("{{{head},{payload}}}"), limits).is_err(), "{payload}");
        }
        let small = Limits { control: 40, ..limits };
        assert!(decode(&text, small).is_err() && encode("ping", json!({}), small).is_err());
    }
}

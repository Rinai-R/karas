use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use anyhow::{Context, bail};
use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use image::imageops::FilterType;
use image::{GenericImageView, ImageFormat};
use serde::{Deserialize, Deserializer, Serialize};
use uuid::Uuid;

use crate::config::{karas_config_dir, write_file_atomic};

pub const BOT_COLORS: &[&str] = &[
    "#6aa6ff", "#58c98a", "#e5b567", "#f07178", "#c792ea", "#7fdbca", "#6b7280",
];

pub const BOT_PRESETS: &[(&str, &str, &str)] = &[
    ("bot", "🤖", "#3b4252"),
    ("spark", "✨", "#4c3b6b"),
    ("bolt", "⚡", "#6b542b"),
    ("brain", "🧠", "#2b5b5e"),
    ("fox", "🦊", "#6e422c"),
    ("cat", "🐱", "#52445e"),
    ("octo", "🐙", "#3d4c6e"),
    ("target", "🎯", "#633842"),
];

fn null_as_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Default + Deserialize<'de>,
{
    Ok(Option::<T>::deserialize(deserializer)?.unwrap_or_default())
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct KarasBot {
    pub id: String,
    pub name: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub base_prompt: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub mascot: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub avatar: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub color: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub image: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct KarasProfileSession {
    pub id: String,
    pub title: String,
    pub workspace: String,
    pub owner: String,
    pub home: bool,
    pub agent: String,
    pub model: String,
    pub effort: String,
    pub base_prompt: String,
    pub archived: bool,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub dock_of: String,
    pub address: String,
    pub created: i64,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub source: String,
    pub local_only: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct KarasWorkspaceFile {
    pub id: String,
    #[serde(default, deserialize_with = "null_as_default")]
    pub workspaces: Vec<serde_json::Value>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub bots: Vec<KarasBot>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub sessions: Vec<KarasProfileSession>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BotPartition {
    pub home_pane_by_bot: HashMap<String, String>,
    pub worker_panes_by_bot: HashMap<String, Vec<String>>,
    pub owned_panes: HashSet<String>,
}

pub fn workspace_path() -> PathBuf {
    karas_config_dir().join("workspace.json")
}

pub fn load_workspace() -> (KarasWorkspaceFile, Option<SystemTime>) {
    load_workspace_in(&karas_config_dir())
}

fn load_workspace_in(dir: &Path) -> (KarasWorkspaceFile, Option<SystemTime>) {
    let path = dir.join("workspace.json");
    let Ok(raw) = fs::read(&path) else {
        return (KarasWorkspaceFile::default(), None);
    };
    let Ok(wf) = serde_json::from_slice::<KarasWorkspaceFile>(&raw) else {
        return (KarasWorkspaceFile::default(), None);
    };
    let mtime = fs::metadata(&path).ok().and_then(|m| m.modified().ok());
    (wf, mtime)
}

pub fn save_workspace(wf: &KarasWorkspaceFile) -> anyhow::Result<Option<SystemTime>> {
    save_workspace_in(&karas_config_dir(), wf)
}

fn save_workspace_in(dir: &Path, wf: &KarasWorkspaceFile) -> anyhow::Result<Option<SystemTime>> {
    let bytes = if wf.id.is_empty() {
        let mut owned = wf.clone();
        owned.id = Uuid::new_v4().to_string();
        serde_json::to_vec_pretty(&owned).context("failed to serialize KarasWorkspaceFile")?
    } else {
        serde_json::to_vec_pretty(wf).context("failed to serialize KarasWorkspaceFile")?
    };
    write_file_atomic(dir, "workspace.json", &bytes)
}

/// Decodes a local image file, center-crops it to a square, resizes it to
/// `192x192` using Lanczos3, encodes as PNG, and returns a `data:image/png;base64,...` URL.
pub fn encode_avatar_file(path: &Path) -> anyhow::Result<String> {
    let raw = fs::read(path).with_context(|| format!("failed to read {}", path.display()))?;
    let img = image::load_from_memory(&raw)
        .with_context(|| format!("failed to decode image {}", path.display()))?;
    let (width, height) = img.dimensions();
    if width == 0 || height == 0 {
        bail!("image {} has zero dimensions", path.display());
    }

    let side = width.min(height);
    let ox = (width - side) / 2;
    let oy = (height - side) / 2;
    let cropped = img.crop_imm(ox, oy, side, side);
    let resized = cropped.resize_exact(192, 192, FilterType::Lanczos3);

    let mut png_bytes = Vec::new();
    resized
        .write_to(&mut Cursor::new(&mut png_bytes), ImageFormat::Png)
        .context("failed to encode avatar PNG")?;

    Ok(format!(
        "data:image/png;base64,{}",
        BASE64_STANDARD.encode(&png_bytes)
    ))
}

/// Decodes a `data:image/...;base64,...` URL into raw image bytes.
pub fn decode_data_url(url: &str) -> Option<Vec<u8>> {
    if !url.starts_with("data:image/") {
        return None;
    }
    let (_, b64) = url.split_once(";base64,")?;
    BASE64_STANDARD.decode(b64).ok()
}

/// Partitions live panes into per-bot home panes, per-bot worker panes, and
/// the full set of bot-owned pane IDs.
///
/// - When multiple live panes are bound with `home: true` for the same bot,
///   the session with the newest `created` timestamp is selected as home.
/// - Only sessions with `home: false` are placed into `worker_panes_by_bot`.
/// - Every live pane matched to a bot session (including superseded `home: true`
///   panes) is included in `owned_panes` so it does not leak into unassigned chats.
pub fn partition_bot_panes(
    wf: &KarasWorkspaceFile,
    live_pane_ids_and_addrs: &[(String, String)],
) -> BotPartition {
    #[derive(Clone, Copy)]
    struct Binding<'a> {
        owner: &'a str,
        home: bool,
        created: i64,
    }

    let mut bind_by_key: HashMap<String, Binding<'_>> = HashMap::new();
    for session in &wf.sessions {
        if session.owner.is_empty() || session.address.is_empty() {
            continue;
        }
        let binding = Binding {
            owner: session.owner.as_str(),
            home: session.home,
            created: session.created,
        };
        let bare = session
            .address
            .strip_prefix("hc:")
            .unwrap_or(session.address.as_str());
        let prefixed = format!("hc:{bare}");

        for key in [prefixed, bare.to_string()] {
            match bind_by_key.get(&key) {
                Some(prev) if binding.created < prev.created => {}
                _ => {
                    bind_by_key.insert(key, binding);
                }
            }
        }
    }

    let mut partition = BotPartition::default();
    let mut home_created: HashMap<&str, i64> = HashMap::new();

    for (pane_id, pane_addr) in live_pane_ids_and_addrs {
        let binding = bind_by_key.get(pane_id.as_str()).or_else(|| {
            if pane_addr.is_empty() {
                None
            } else {
                bind_by_key.get(pane_addr.as_str())
            }
        });

        let Some(&b) = binding else {
            continue;
        };

        if !partition.owned_panes.insert(pane_id.clone()) {
            continue;
        }

        if b.home {
            let replace = match home_created.get(b.owner) {
                Some(&prev_created) => b.created >= prev_created,
                None => true,
            };
            if replace {
                home_created.insert(b.owner, b.created);
                partition
                    .home_pane_by_bot
                    .insert(b.owner.to_string(), pane_id.clone());
            }
        } else {
            partition
                .worker_panes_by_bot
                .entry(b.owner.to_string())
                .or_default()
                .push(pane_id.clone());
        }
    }

    partition
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(label: &str) -> PathBuf {
        std::env::temp_dir().join(format!("karas-core-ws-{label}-{}", Uuid::new_v4()))
    }

    #[test]
    fn workspace_round_trip_and_null_slice_compat() {
        let dir = temp_dir("roundtrip");
        let (empty, mtime) = load_workspace_in(&dir);
        assert!(empty.id.is_empty());
        assert!(mtime.is_none());

        let wf = KarasWorkspaceFile {
            id: String::new(),
            workspaces: vec![serde_json::json!({"id": "ws-1", "label": "karas"})],
            bots: vec![KarasBot {
                id: "bot-1".to_string(),
                name: "Scout".to_string(),
                base_prompt: "Be concise".to_string(),
                mascot: "fox".to_string(),
                avatar: String::new(),
                color: BOT_COLORS[0].to_string(),
                image: String::new(),
            }],
            sessions: vec![KarasProfileSession {
                id: "sess-1".to_string(),
                title: "Scout".to_string(),
                workspace: "karas".to_string(),
                owner: "bot-1".to_string(),
                home: true,
                agent: "omp".to_string(),
                address: "pane-a".to_string(),
                created: 1_700_000_000_000,
                local_only: true,
                ..Default::default()
            }],
        };

        let saved_mtime = save_workspace_in(&dir, &wf).expect("save workspace");
        assert!(saved_mtime.is_some());

        let (loaded, loaded_mtime) = load_workspace_in(&dir);
        assert!(loaded_mtime.is_some());
        assert!(!loaded.id.is_empty(), "empty id should be populated with UUID");
        assert_eq!(loaded.bots, wf.bots);
        assert_eq!(loaded.sessions, wf.sessions);
        assert_eq!(loaded.workspaces, wf.workspaces);

        // Verify compatibility with Go-serialized null slices.
        let null_json = r#"{"id":"ws-go","workspaces":null,"bots":null,"sessions":null}"#;
        let parsed: KarasWorkspaceFile =
            serde_json::from_str(null_json).expect("null arrays should deserialize to empty Vec");
        assert_eq!(parsed.id, "ws-go");
        assert!(parsed.workspaces.is_empty());
        assert!(parsed.bots.is_empty());
        assert!(parsed.sessions.is_empty());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn avatar_encode_and_decode_crops_and_resizes_to_192_square() {
        let dir = temp_dir("avatar");
        fs::create_dir_all(&dir).unwrap();
        let img_path = dir.join("wide.png");

        let wide = image::RgbaImage::from_pixel(320, 160, image::Rgba([0x6a, 0xa6, 0xff, 0xff]));
        wide.save(&img_path).expect("write test png");

        let data_url = encode_avatar_file(&img_path).expect("encode avatar");
        assert!(data_url.starts_with("data:image/png;base64,"));

        let bytes = decode_data_url(&data_url).expect("decode data URL");
        let decoded = image::load_from_memory(&bytes).expect("decode output png");
        assert_eq!(decoded.dimensions(), (192, 192));

        assert!(decode_data_url("https://example.com/a.png").is_none());
        assert!(decode_data_url("data:text/plain;base64,aGk=").is_none());
        assert!(decode_data_url("data:image/png;base64,!!!invalid!!!").is_none());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn partition_bot_panes_picks_newest_home_and_only_non_home_workers() {
        let wf = KarasWorkspaceFile {
            id: "ws-1".to_string(),
            workspaces: vec![],
            bots: vec![],
            sessions: vec![
                // Older home session for bot-a
                KarasProfileSession {
                    id: "s1".to_string(),
                    owner: "bot-a".to_string(),
                    home: true,
                    address: "addr-home-old".to_string(),
                    created: 100,
                    ..Default::default()
                },
                // Newer home session for bot-a (must win home; older must NOT become worker)
                KarasProfileSession {
                    id: "s2".to_string(),
                    owner: "bot-a".to_string(),
                    home: true,
                    address: "addr-home-new".to_string(),
                    created: 200,
                    ..Default::default()
                },
                // Worker session for bot-a
                KarasProfileSession {
                    id: "s3".to_string(),
                    owner: "bot-a".to_string(),
                    home: false,
                    address: "addr-worker-1".to_string(),
                    created: 150,
                    ..Default::default()
                },
                // Worker session for bot-b matched via pane_addr
                KarasProfileSession {
                    id: "s4".to_string(),
                    owner: "bot-b".to_string(),
                    home: false,
                    address: "hc:addr-worker-b".to_string(),
                    created: 300,
                    ..Default::default()
                },
                // Dead session not present in live panes
                KarasProfileSession {
                    id: "s5".to_string(),
                    owner: "bot-a".to_string(),
                    home: true,
                    address: "addr-dead".to_string(),
                    created: 999,
                    ..Default::default()
                },
            ],
        };

        let live = vec![
            ("hc:addr-home-old".to_string(), "addr-home-old".to_string()),
            ("hc:addr-home-new".to_string(), "addr-home-new".to_string()),
            ("hc:addr-worker-1".to_string(), "addr-worker-1".to_string()),
            ("custom-pane-id".to_string(), "addr-worker-b".to_string()),
            ("hc:unowned-chat".to_string(), "unowned-chat".to_string()),
        ];

        let part = partition_bot_panes(&wf, &live);

        assert_eq!(
            part.home_pane_by_bot.get("bot-a").map(String::as_str),
            Some("hc:addr-home-new")
        );
        assert!(!part.home_pane_by_bot.contains_key("bot-b"));

        assert_eq!(
            part.worker_panes_by_bot.get("bot-a"),
            Some(&vec!["hc:addr-worker-1".to_string()])
        );
        assert_eq!(
            part.worker_panes_by_bot.get("bot-b"),
            Some(&vec!["custom-pane-id".to_string()])
        );

        assert!(part.owned_panes.contains("hc:addr-home-old"));
        assert!(part.owned_panes.contains("hc:addr-home-new"));
        assert!(part.owned_panes.contains("hc:addr-worker-1"));
        assert!(part.owned_panes.contains("custom-pane-id"));
        assert!(!part.owned_panes.contains("hc:unowned-chat"));
        assert_eq!(part.owned_panes.len(), 4);
    }

    #[test]
    fn bot_constants_match_expected_counts() {
        assert_eq!(BOT_COLORS.len(), 7);
        assert_eq!(BOT_PRESETS.len(), 8);
    }
}

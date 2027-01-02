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

use crate::herdr::{HerdrPane, HerdrSnapshot, HerdrWorkspace};
use crate::sessions::archive::{Ask, Kept};
use crate::system::config::{karas_config_dir, read_dated, write_file_atomic};

/// The colors to choose from for the tile behind a bot's animal, the default first.
pub const BOT_COLORS: &[&str] = &[
    "#b3dbf4", "#ffffff", "#c9b8e8", "#f4c4cf", "#f8cfa8", "#f6e3a1", "#c5dfb5", "#b5e3d8",
    "#8fa3b8", "#3a3f4b", "#1f2126",
];

/// The animals to choose from as a bot's picture. Bots store these names, so they never change.
pub const BOT_MASCOTS: &[&str] = &[
    "A1", "B1", "D1", "E1", "F1", "G1", "H1", "H2", "I1", "J1", "K2", "L2", "M1", "N1", "O1", "P3",
    "Q1", "R3", "T1",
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

impl KarasBot {
    /// The uploaded picture, as a data URL.
    pub fn photo(&self) -> Option<&str> {
        [&self.avatar, &self.image]
            .into_iter()
            .map(String::as_str)
            .find(|s| s.starts_with("data:image/"))
    }

    /// What stands for it without a picture or an animal: an emoji it was given earlier, or else
    /// its initial.
    pub fn glyph(&self) -> String {
        [&self.image, &self.mascot]
            .into_iter()
            .find(|s| !s.is_ascii() && s.chars().count() <= 4)
            .cloned()
            .or_else(|| Some(self.name.chars().next()?.to_uppercase().to_string()))
            .unwrap_or_else(|| "B".to_string())
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct KarasProfileSession {
    pub id: String,
    pub title: String,
    pub workspace: String,
    pub owner: String,
    pub home: bool,
    /// A trigger woke the bot in it: it is the bot itself, not one of its workers, though it isn't
    /// its main session.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub woken: bool,
    pub agent: String,
    pub model: String,
    pub effort: String,
    pub base_prompt: String,
    pub archived: bool,
    /// What starts it again while it is archived.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kept: Option<Kept>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub dock_of: String,
    pub address: String,
    /// Its terminals before it was archived. What it started there still names them.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub was: Vec<String>,
    pub created: i64,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub source: String,
    pub local_only: bool,
}

impl KarasProfileSession {
    /// The record of a session that was just started for a bot: its main one, or a worker's.
    pub fn of_bot(bot: &str, base_prompt: &str, home: bool, address: &str) -> Self {
        Self {
            id: format!("s-{}", Uuid::new_v4()),
            title: if home { "Home" } else { "Worker" }.to_string(),
            owner: bot.to_string(),
            home,
            agent: "omp".to_string(),
            base_prompt: base_prompt.to_string(),
            address: address.to_string(),
            created: chrono::Utc::now().timestamp_millis(),
            source: "karas-gpui".to_string(),
            ..Default::default()
        }
    }
}

/// A group of sessions in the sidebar.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct KarasWorkspace {
    pub name: String,
    /// Sessions running in this folder belong to it by themselves. Can be empty.
    pub path: String,
    /// What else was written there, e.g. by an earlier Karas.
    #[serde(flatten)]
    pub rest: serde_json::Map<String, serde_json::Value>,
}

impl KarasWorkspace {
    pub fn new(name: &str, path: &str) -> Self {
        Self { name: name.to_string(), path: path.to_string(), ..Default::default() }
    }
}

/// The workspace defined for `folder`.
pub(crate) fn workspace_at<'a>(defined: &'a [KarasWorkspace], folder: &str) -> Option<&'a KarasWorkspace> {
    let bare = |folder: &'a str| folder.trim_end_matches('/');
    let folder = folder.trim_end_matches('/');
    defined.iter().find(|w| !w.name.is_empty() && !w.path.is_empty() && bare(&w.path) == folder)
}

/// Puts every session in its workspace: the one its terminal is labelled with, else the one
/// defined for its folder, else where herdr has it. Defined ones come first, in their order.
pub fn arrange_workspaces(snapshot: &mut HerdrSnapshot, defined: &[KarasWorkspace]) {
    for pane in &mut snapshot.panes {
        if !pane.workspace_tag.is_empty() {
            pane.workspace_label = pane.workspace_tag.clone();
        } else if let Some(own) = workspace_at(defined, &pane.cwd) {
            pane.workspace_label = own.name.clone();
        }
    }
    let defined = defined.iter().map(|w| (&w.name, &w.path));
    // Without a folder, new sessions in it start where others do.
    let none = String::new();
    let used = snapshot.panes.iter().map(|p| {
        (&p.workspace_label, if p.machine().is_none() { &p.cwd } else { &none })
    });
    let mut seen = HashSet::new();
    snapshot.workspaces = defined
        .chain(used)
        .filter(|(name, _)| !name.is_empty() && seen.insert(*name))
        .map(|(name, folder)| HerdrWorkspace {
            id: format!("karas:{name}"),
            label: name.clone(),
            folder: folder.clone(),
        })
        .collect();
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct KarasWorkspaceFile {
    pub id: String,
    #[serde(default, deserialize_with = "null_as_default")]
    pub workspaces: Vec<KarasWorkspace>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub bots: Vec<KarasBot>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub sessions: Vec<KarasProfileSession>,
    /// Sessions an agent asked to have archived.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub asks: Vec<Ask>,
}

impl KarasWorkspaceFile {
    /// Lists what was just started as the main session of its bot. If the bot got another one since
    /// `begun`, or has one among `live`, it goes under the bot: of two main ones only one is shown.
    pub fn add_main(&mut self, mut started: KarasProfileSession, begun: i64, live: &[HerdrPane]) {
        let is_other = |s: &&KarasProfileSession| s.home && s.owner == started.owner && s.address != started.address;
        let is_there = |s: &KarasProfileSession| s.created >= begun || live.iter().any(|p| p.address == s.address);
        if self.sessions.iter().filter(is_other).any(is_there) {
            started.home = false;
            started.title = "Worker".to_string();
        }
        self.sessions.push(started);
    }

    /// Where the bot's main sessions were started, the latest first.
    pub fn homes_of(&self, bot: &str) -> Vec<&str> {
        let mut homes: Vec<_> = self.sessions.iter().filter(|s| s.home && s.owner == bot).collect();
        homes.sort_by_key(|s| std::cmp::Reverse(s.created));
        homes.into_iter().map(|s| s.address.strip_prefix("hc:").unwrap_or(&s.address)).collect()
    }

    /// The bot whose main session is at `address`.
    pub fn bot_at(&self, address: &str) -> Option<&KarasBot> {
        self.bots.iter().find(|b| !address.is_empty() && self.homes_of(&b.id).contains(&address))
    }

    /// The bot that is at work itself at `address`, in its main session or because a trigger woke it.
    pub fn bot_itself_at(&self, address: &str) -> Option<&KarasBot> {
        self.bot_at(address).or_else(|| {
            let woken = self.sessions.iter().find(|s| {
                s.woken && s.address.strip_prefix("hc:").unwrap_or(&s.address) == address
            })?;
            self.bots.iter().find(|b| b.id == woken.owner)
        })
    }

    /// Removes a bot. Its sessions stay, among the chats: without a bot they would show nowhere.
    pub fn remove_bot(&mut self, bot: &str) {
        self.bots.retain(|b| b.id != bot);
        for session in self.sessions.iter_mut().filter(|s| s.owner == bot) {
            session.owner.clear();
            (session.home, session.woken) = (false, false);
        }
    }

    /// Files the session at `address` under a bot, as one of its workers, or with `None` back
    /// among the chats.
    pub fn assign_session(&mut self, address: &str, title: &str, agent: &str, bot_id: Option<&str>) {
        let bare = address.strip_prefix("hc:").unwrap_or(address);
        let owner = bot_id.unwrap_or_default();
        let mut known = false;
        // Every record of the address: an older one left with its bot would claim it back.
        for s in &mut self.sessions {
            if s.address.strip_prefix("hc:").unwrap_or(&s.address) == bare {
                s.owner = owner.to_string();
                (s.home, s.woken) = (false, false);
                known = true;
            }
        }
        // Also without a bot, or the one that started the session would get it back.
        if !known {
            self.sessions.push(KarasProfileSession {
                id: format!("s-{}", Uuid::new_v4()),
                title: title.to_string(),
                owner: owner.to_string(),
                agent: agent.to_string(),
                address: bare.to_string(),
                created: chrono::Utc::now().timestamp_millis(),
                source: "karas-gpui".to_string(),
                ..Default::default()
            });
        }
    }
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

/// The file and when it was last changed; an empty one if there is none yet.
pub fn load_workspace() -> anyhow::Result<(KarasWorkspaceFile, Option<SystemTime>)> {
    load_workspace_in(&karas_config_dir())
}

fn load_workspace_in(dir: &Path) -> anyhow::Result<(KarasWorkspaceFile, Option<SystemTime>)> {
    let path = dir.join("workspace.json");
    let Ok((raw, mtime)) = read_dated(&path) else {
        return Ok((KarasWorkspaceFile::default(), None));
    };
    let wf = serde_json::from_slice(&raw)
        .with_context(|| format!("{} can't be read", path.display()))?;
    Ok((wf, mtime))
}

/// Applies `change` to the file as it is now, one process at a time: the app and the agents in
/// its sessions both write it. Leaves a file that can't be read alone.
pub fn update_workspace<R>(
    change: impl FnOnce(&mut KarasWorkspaceFile) -> anyhow::Result<R>,
) -> anyhow::Result<(KarasWorkspaceFile, Option<SystemTime>, R)> {
    update_workspace_in(&karas_config_dir(), change)
}

fn update_workspace_in<R>(
    dir: &Path,
    change: impl FnOnce(&mut KarasWorkspaceFile) -> anyhow::Result<R>,
) -> anyhow::Result<(KarasWorkspaceFile, Option<SystemTime>, R)> {
    fs::create_dir_all(dir)?;
    // Held until it is dropped at the end.
    let lock = fs::File::create(dir.join("workspace.lock"))?;
    lock.lock()?;
    let (before, mtime) = load_workspace_in(dir)?;
    let mut wf = before.clone();
    let result = change(&mut wf)?;
    if wf == before {
        return Ok((wf, mtime, result));
    }
    if wf.id.is_empty() {
        wf.id = Uuid::new_v4().to_string();
    }
    let bytes = serde_json::to_vec_pretty(&wf).context("failed to serialize workspace.json")?;
    let mtime = write_file_atomic(dir, "workspace.json", &bytes)?;
    Ok((wf, mtime, result))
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
/// - A session without a record belongs where the one that started it does. A record always
///   counts, also one without an owner: the user put it back among the chats.
/// - Every live pane that belongs to a bot (including superseded `home: true`
///   panes) is included in `owned_panes` so it does not leak into unassigned chats.
pub fn partition_bot_panes<'a>(
    wf: &KarasWorkspaceFile,
    live: impl IntoIterator<Item = &'a HerdrPane>,
) -> BotPartition {
    let mut records: HashMap<&str, &KarasProfileSession> = HashMap::new();
    for session in wf.sessions.iter().filter(|s| !s.address.is_empty()) {
        let address = session.address.strip_prefix("hc:").unwrap_or(&session.address);
        if records.get(address).is_none_or(|known| session.created >= known.created) {
            records.insert(address, session);
        }
    }
    for session in &wf.sessions {
        for address in &session.was {
            records.entry(address).or_insert(session);
        }
    }

    let kept = wf.sessions.iter().filter_map(|s| Some((s.kept()?.session.as_str(), s)));
    let waking: HashMap<&str, &KarasProfileSession> = kept.filter(|(id, _)| !id.is_empty()).collect();

    let mut partition = BotPartition::default();
    let mut home_created: HashMap<&str, i64> = HashMap::new();

    for pane in live {
        // One that was put away left its address, which the core may give again. While it is woken
        // its new one isn't written down yet.
        let own = records.get(pane.address.as_str()).filter(|r| r.kept().is_none() || r.is_still(pane));
        let own = own.or_else(|| waking.get(pane.session_id.as_str()));
        let from = || pane.started_by.iter().find_map(|address| records.get(address.as_str()));
        let Some(record) = own.or_else(from).filter(|r| !r.owner.is_empty()) else {
            continue;
        };
        if !partition.owned_panes.insert(pane.id.clone()) {
            continue;
        }

        let owner = record.owner.as_str();
        if own.is_some() && record.home {
            if home_created.get(owner).is_none_or(|created| record.created >= *created) {
                home_created.insert(owner, record.created);
                partition.home_pane_by_bot.insert(owner.to_string(), pane.id.clone());
            }
        } else {
            let workers = partition.worker_panes_by_bot.entry(owner.to_string()).or_default();
            workers.push(pane.id.clone());
        }
    }

    partition
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pane(address: &str, started_by: &[&str]) -> HerdrPane {
        HerdrPane {
            id: format!("hc:{address}"),
            address: address.to_string(),
            started_by: started_by.iter().map(|a| a.to_string()).collect(),
            ..Default::default()
        }
    }

    fn temp_dir(label: &str) -> PathBuf {
        std::env::temp_dir().join(format!("karas-core-ws-{label}-{}", Uuid::new_v4()))
    }

    #[test]
    fn of_two_main_sessions_started_at_once_one_goes_under_the_bot() {
        let main = |address: &str, created: i64| {
            KarasProfileSession { created, ..KarasProfileSession::of_bot("a", "", true, address) }
        };
        let homes = |before: &str, created: i64, live: &[HerdrPane]| {
            let mut file = KarasWorkspaceFile { sessions: vec![main(before, created)], ..Default::default() };
            file.add_main(main("t2", 200), 100, live);
            file.sessions.iter().filter(|s| s.home).count()
        };
        assert_eq!(homes("t1", 150, &[]), 1);
        assert_eq!(homes("t1", 50, &[pane("t1", &[])]), 1);
        // One that is over is no reason, nor is one whose address the core has given again.
        assert_eq!(homes("t1", 50, &[pane("t3", &[])]), 2);
        assert_eq!(homes("t2", 50, &[pane("t2", &[])]), 2);
    }

    #[test]
    fn workspace_round_trip_and_null_slice_compat() {
        let dir = temp_dir("roundtrip");
        let (empty, mtime) = load_workspace_in(&dir).unwrap();
        assert!(empty.id.is_empty());
        assert!(mtime.is_none());

        let wf = KarasWorkspaceFile {
            id: String::new(),
            workspaces: vec![
                serde_json::from_str(r#"{"name":"karas","path":"/k","localOnly":true}"#).unwrap(),
            ],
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
            asks: vec![],
        };

        let (_, saved_mtime, ()) = update_workspace_in(&dir, |file| {
            *file = wf.clone();
            Ok(())
        })
        .expect("save workspace");
        assert!(saved_mtime.is_some());

        let (loaded, loaded_mtime) = load_workspace_in(&dir).unwrap();
        assert!(loaded_mtime.is_some());
        assert!(!loaded.id.is_empty(), "empty id should be populated with UUID");
        assert_eq!(loaded.bots, wf.bots);
        assert_eq!(loaded.sessions, wf.sessions);
        assert_eq!(loaded.workspaces, wf.workspaces);
        assert_eq!(loaded.workspaces[0].rest["localOnly"], true);

        // A file broken by a bad edit is not replaced by an empty one.
        fs::write(dir.join("workspace.json"), "{ broken").unwrap();
        assert!(update_workspace_in(&dir, |file| Ok(file.bots.clear())).is_err());
        assert_eq!(fs::read_to_string(dir.join("workspace.json")).unwrap(), "{ broken");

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
            asks: vec![],
        };

        let live = [
            pane("addr-home-old", &[]),
            pane("addr-home-new", &[]),
            pane("addr-worker-1", &[]),
            pane("addr-worker-b", &[]),
            pane("unowned-chat", &[]),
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
            Some(&vec!["hc:addr-worker-b".to_string()])
        );

        assert!(part.owned_panes.contains("hc:addr-home-old"));
        assert!(part.owned_panes.contains("hc:addr-home-new"));
        assert!(part.owned_panes.contains("hc:addr-worker-1"));
        assert!(part.owned_panes.contains("hc:addr-worker-b"));
        assert!(!part.owned_panes.contains("hc:unowned-chat"));
        assert_eq!(part.owned_panes.len(), 4);
    }

    #[test]
    fn assigned_session_changes_bots_and_goes_back_to_chats() {
        let home = |id: &str, created| KarasProfileSession {
            id: id.to_string(),
            owner: "bot-a".to_string(),
            home: true,
            address: "t1".to_string(),
            created,
            ..Default::default()
        };
        let mut wf = KarasWorkspaceFile {
            sessions: vec![home("old", 1), home("new", 2)],
            ..Default::default()
        };
        let live = [pane("t1", &[]), pane("t2", &[])];

        wf.assign_session("t1", "", "omp", Some("bot-b"));
        wf.assign_session("hc:t2", "Chat", "omp", Some("bot-b"));
        let part = partition_bot_panes(&wf, &live);
        assert!(part.home_pane_by_bot.is_empty());
        assert_eq!(part.worker_panes_by_bot["bot-b"], ["hc:t1", "hc:t2"]);
        assert_eq!(wf.sessions.len(), 3);

        wf.assign_session("t1", "", "omp", None);
        let part = partition_bot_panes(&wf, &live);
        assert_eq!(part.worker_panes_by_bot["bot-b"], ["hc:t2"]);
        assert!(!part.owned_panes.contains("hc:t1"));
    }

    #[test]
    fn what_a_bot_starts_is_its_own_until_someone_says_otherwise() {
        let mut wf = KarasWorkspaceFile {
            bots: vec![KarasBot { id: "a".into(), ..Default::default() }],
            sessions: vec![KarasProfileSession::of_bot("a", "", true, "t1")],
            ..Default::default()
        };
        let live = [
            pane("t1", &[]),
            pane("t2", &["t1"]),
            pane("box/t1", &["t1"]),
            pane("t4", &["t3", "t1"]),
            pane("t5", &["t9"]),
        ];
        let workers = |wf: &KarasWorkspaceFile| {
            partition_bot_panes(wf, &live).worker_panes_by_bot.remove("a").unwrap_or_default()
        };
        assert_eq!(workers(&wf), ["hc:t2", "hc:box/t1", "hc:t4"]);
        assert_eq!(partition_bot_panes(&wf, &live).home_pane_by_bot["a"], "hc:t1");

        wf.assign_session("t2", "", "omp", None);
        wf.assign_session("t4", "", "omp", Some("b"));
        assert_eq!(workers(&wf), ["hc:box/t1"]);
        wf.assign_session("t2", "", "omp", Some("a"));
        assert_eq!(workers(&wf), ["hc:t2", "hc:box/t1"]);

        // A session a trigger woke the bot in is the bot's own until the user puts it elsewhere.
        let mut woken = KarasProfileSession::of_bot("a", "", false, "hc:t5");
        woken.woken = true;
        wf.sessions.push(woken);
        let itself = |wf: &KarasWorkspaceFile, at: &str| wf.bot_itself_at(at).is_some();
        assert!(itself(&wf, "t1") && itself(&wf, "t5") && !itself(&wf, "t2") && wf.bot_at("t5").is_none());
        wf.assign_session("t5", "", "omp", Some("a"));
        assert!(!itself(&wf, "t5"));

        // Without the bot they are all chats, not a missing bot's.
        wf.remove_bot("a");
        assert!(!partition_bot_panes(&wf, &live).owned_panes.contains("hc:box/t1"));
    }
}

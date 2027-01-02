//! What was handed out to other computers, until its session is over. Kept in `jobs.json`, as the
//! session may well outlive the line to it, and Karas.

use std::fs::{self, File};
use std::io::ErrorKind;
use std::path::PathBuf;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::herdr::HerdrPane;
use crate::system::config::write_file_atomic;

const FILE: &str = "jobs.json";

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Job {
    pub id: String,
    /// The id of the computer, and what it was called then.
    pub computer: String,
    pub name: String,
    /// The session on this computer that gave the order. Empty if a person did.
    pub boss: String,
    /// How its task begins.
    pub task: String,
    /// Its session there. Empty as long as it isn't known whether it was started.
    pub session: String,
    pub started_ms: i64,
    /// What its boss was told of it last.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub heard: String,
    /// Which of its answers that was, as [`mark_of`] has it.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub answer: String,
    /// Its boss was told that the computer is cut off.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub off: bool,
}

/// Tells one answer from another.
pub(super) fn mark_of(said: &str) -> String {
    let hash = Sha256::digest(said.trim());
    hash[..8].iter().map(|byte| format!("{byte:02x}")).collect()
}

#[derive(Debug, Clone)]
pub struct Jobs(PathBuf);

impl Jobs {
    /// Those kept in `folder`.
    pub fn new(folder: PathBuf) -> Self {
        Self(folder)
    }

    pub fn folder(&self) -> &PathBuf {
        &self.0
    }

    pub fn all(&self) -> Result<Vec<Job>> {
        match fs::read(self.0.join(FILE)) {
            Ok(bytes) => serde_json::from_slice(&bytes).with_context(|| format!("{FILE} can't be read")),
            Err(err) if err.kind() == ErrorKind::NotFound => Ok(Vec::new()),
            Err(err) => Err(err).with_context(|| format!("{FILE} can't be read")),
        }
    }

    /// Notes who on this computer had the sessions on others started, whose own computer can't know.
    pub fn mark_bosses(&self, panes: &mut [HerdrPane]) {
        if panes.iter().all(|pane| pane.job.is_empty()) {
            return;
        }
        let jobs = self.all().inspect_err(|err| log::warn!("who started what elsewhere isn't known: {err:#}"));
        let jobs = jobs.unwrap_or_default();
        for pane in panes.iter_mut().filter(|pane| !pane.job.is_empty() && pane.started_by.is_empty()) {
            let boss = jobs.iter().find(|job| job.id == pane.job).map(|job| &job.boss);
            pane.started_by.extend(boss.filter(|boss| !boss.is_empty()).cloned());
        }
    }

    /// Changes them while nobody else does.
    pub fn change<R>(&self, change: impl FnOnce(&mut Vec<Job>) -> R) -> Result<R> {
        fs::create_dir_all(&self.0)?;
        // Held until it is dropped at the end.
        let lock = File::create(self.0.join("jobs.lock"))?;
        lock.lock()?;
        let before = self.all()?;
        let mut jobs = before.clone();
        let result = change(&mut jobs);
        if jobs != before {
            write_file_atomic(&self.0, FILE, &serde_json::to_vec_pretty(&jobs)?)?;
        }
        Ok(result)
    }

    /// Puts `job` in the place of the one with its id.
    pub(super) fn keep(&self, job: &Job) -> Result<()> {
        self.change(|jobs| match jobs.iter_mut().find(|known| known.id == job.id) {
            Some(known) => known.clone_from(job),
            None => jobs.push(job.clone()),
        })
    }

    pub(super) fn drop(&self, id: &str) -> Result<()> {
        self.change(|jobs| jobs.retain(|job| job.id != id))
    }
}

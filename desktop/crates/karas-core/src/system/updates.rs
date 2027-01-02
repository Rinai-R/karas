//! New versions of Karas, from its releases on GitHub. One is fetched while Karas runs, and takes
//! the place of the app on disk when that quits.

use std::process::Command;
use std::time::Duration;

use serde_json::Value;

use crate::herdr::core_setup::run;
pub use crate::platform::{Fetched, Installed};

const RELEASES: &str = "https://api.github.com/repos/Rinai-R/karas/releases";
const ASK_LIMIT: Duration = Duration::from_secs(20);
pub(crate) const DOWNLOAD_LIMIT: Duration = Duration::from_secs(600);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    pub version: String,
    /// Where people can read about it and download it.
    pub page: String,
    pub(crate) archive: String,
}

/// The latest release, if it is newer than this Karas.
pub fn newer() -> Result<Option<Release>, String> {
    let releases = std::env::var("KARAS_RELEASES_URL").unwrap_or_else(|_| RELEASES.to_string());
    let mut ask = curl(ASK_LIMIT);
    ask.args(["-H", "Accept: application/vnd.github+json", &format!("{releases}/latest")]);
    let said = run(ask, ASK_LIMIT)?;
    let said = serde_json::from_str(&said).map_err(|err| format!("the release can't be read: {err}"))?;
    let release = release_of(&said, std::env::consts::ARCH).ok_or("the release has no app for this Mac")?;
    Ok(is_newer(&release.version, crate::version()).then_some(release))
}

pub(crate) fn curl(limit: Duration) -> Command {
    let mut curl = Command::new("/usr/bin/curl");
    curl.args(["-fsSL", "--retry", "2", "--max-time", &limit.as_secs().to_string()]);
    curl
}

fn release_of(said: &Value, arch: &str) -> Option<Release> {
    // As `uname -m` has it, which names the archives.
    let arch = if arch == "aarch64" { "arm64" } else { arch };
    let name = format!("Karas-macOS-{arch}.zip");
    let archive = said["assets"].as_array()?.iter().find(|asset| asset["name"] == *name)?;
    Some(Release {
        version: said["tag_name"].as_str()?.trim_start_matches('v').to_string(),
        page: said["html_url"].as_str()?.to_string(),
        archive: archive["browser_download_url"].as_str()?.to_string(),
    })
}

fn is_newer(version: &str, than: &str) -> bool {
    let numbers = |version: &str| {
        version.split('.').map(|part| part.parse().ok()).collect::<Option<Vec<u32>>>()
    };
    numbers(version).zip(numbers(than)).is_some_and(|(a, b)| a > b)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_release_is_newer_by_its_numbers_and_has_an_app_for_this_mac() {
        assert!(is_newer("0.10.0", "0.9.3") && is_newer("1.0", "0.9.3"));
        for old in ["0.9.3", "0.9.2", "0.10.0-beta", "", "next"] {
            assert!(!is_newer(old, "0.9.3"), "{old}");
        }
        let said = json!({
            "tag_name": "v0.4.0",
            "html_url": "https://page",
            "assets": [
                { "name": "Karas-macOS-arm64.dmg", "browser_download_url": "https://dmg" },
                { "name": "Karas-macOS-arm64.zip", "browser_download_url": "https://zip" },
            ],
        });
        let release = release_of(&said, "aarch64").unwrap();
        assert_eq!((release.version.as_str(), release.archive.as_str()), ("0.4.0", "https://zip"));
        assert_eq!(release_of(&said, "x86_64"), None);
    }
}

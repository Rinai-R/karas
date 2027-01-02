//! New versions of Karas, from its releases on GitHub. One is fetched while Karas runs, and takes
//! the place of the app on disk when that quits.

use std::process::Command;
use std::time::Duration;

use serde_json::Value;

use crate::herdr::core_setup::run;
pub use crate::platform::{Fetched, Installed};

const RELEASES: &str = "https://api.github.com/repos/Rinai-R/karas/releases";
const ASK_LIMIT: Duration = Duration::from_secs(20);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    pub version: String,
    /// Where people can read about it and download it.
    pub page: String,
    /// What to download for this computer.
    pub archive: String,
}

/// Whether this Karas can only say that there is a newer one. One built from source doesn't look.
pub const ONLY_TELLS: bool = crate::STABLE && !cfg!(target_os = "macos");

/// The latest release, if it is newer than this Karas.
pub fn newer() -> Result<Option<Release>, String> {
    let releases = std::env::var("KARAS_RELEASES_URL").unwrap_or_else(|_| RELEASES.to_string());
    let mut ask = curl(ASK_LIMIT);
    ask.args(["-H", "Accept: application/vnd.github+json", &format!("{releases}/latest")]);
    let said = run(ask, ASK_LIMIT)?;
    let said = serde_json::from_str(&said).map_err(|err| format!("the release can't be read: {err}"))?;
    let release = release_of(&said, std::env::consts::OS, std::env::consts::ARCH).ok_or("the release has no app for this computer")?;
    Ok(is_newer(&release.version, crate::version()).then_some(release))
}

pub(crate) fn curl(limit: Duration) -> Command {
    let mut curl = crate::platform::command(crate::platform::CURL);
    curl.args(["-fsSL", "--retry", "2", "--max-time", &limit.as_secs().to_string()]);
    curl
}

fn release_of(said: &Value, system: &str, arch: &str) -> Option<Release> {
    let name = match (system, arch) {
        // As `uname -m` has it there.
        ("macos", "aarch64") => "Karas-macOS-arm64.zip".to_string(),
        ("macos", _) => format!("Karas-macOS-{arch}.zip"),
        ("windows", _) => format!("Karas-Windows-{arch}.exe"),
        _ => format!("Karas-Linux-{arch}.AppImage"),
    };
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
    fn a_release_is_newer_by_its_numbers_and_has_an_app_for_this_computer() {
        assert!(is_newer("0.10.0", "0.9.3") && is_newer("1.0", "0.9.3"));
        for old in ["0.9.3", "0.9.2", "0.10.0-beta", "", "next"] {
            assert!(!is_newer(old, "0.9.3"), "{old}");
        }
        let said = json!({
            "tag_name": "v0.4.0",
            "html_url": "https://page",
            "assets": [
                { "name": "Karas-Linux-aarch64.AppImage", "browser_download_url": "https://image" },
                { "name": "Karas-Windows-x86_64.exe", "browser_download_url": "https://exe" },
                { "name": "Karas-macOS-arm64.dmg", "browser_download_url": "https://dmg" },
                { "name": "Karas-macOS-arm64.zip", "browser_download_url": "https://zip" },
            ],
        });
        let of = |system, arch| release_of(&said, system, arch).map(|r| (r.version, r.archive));
        for (system, arch, archive) in [
            ("macos", "aarch64", "https://zip"),
            ("windows", "x86_64", "https://exe"),
            ("linux", "aarch64", "https://image"),
        ] {
            assert_eq!(of(system, arch), Some(("0.4.0".to_string(), archive.to_string())));
        }
        assert_eq!((of("macos", "x86_64"), of("linux", "x86_64")), (None, None));
    }
}

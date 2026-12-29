//! New versions of Karas, from its releases on GitHub. An installed one takes the place of the
//! app on disk; the one that runs goes on until it is opened again.

use std::ffi::CString;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use serde_json::Value;

use crate::core_setup::run;

const RELEASES: &str = "https://api.github.com/repos/Rinai-R/karas/releases";
const ASK_LIMIT: Duration = Duration::from_secs(20);
const DOWNLOAD_LIMIT: Duration = Duration::from_secs(600);
const LOCAL_LIMIT: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    pub version: String,
    /// Where people can read about it and download it.
    pub page: String,
    archive: String,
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

fn curl(limit: Duration) -> Command {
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

/// The app this program runs from, if a newer one may take its place.
#[derive(Debug, Clone)]
pub struct Installed {
    app: PathBuf,
    /// What a program has to fulfil to count as the same app: its name and who signed it.
    requirement: String,
}

impl Installed {
    /// `None` for a development build, and for one that wasn't signed with a certificate: nothing
    /// tells whether a download comes from the same people.
    pub fn this() -> Option<Self> {
        let exe = std::env::current_exe().ok()?;
        let app = exe.ancestors().nth(3).filter(|app| app.extension().is_some_and(|e| e == "app"))?;
        let mut ask = Command::new("/usr/bin/codesign");
        ask.args(["-d", "-r-"]).arg(app);
        let said = run(ask, LOCAL_LIMIT).ok()?;
        let requirement = said.lines().find_map(|line| line.strip_prefix("designated => "))?;
        (crate::STABLE && requirement.contains("certificate"))
            .then(|| Self { app: app.to_path_buf(), requirement: requirement.to_string() })
    }

    /// Downloads a release and puts it where this app is.
    pub fn replace_with(&self, release: &Release) -> Result<(), String> {
        let beside = self.app.parent().ok_or("the app is nowhere")?;
        // On the same disk, so the two can trade places.
        let folder = Folder(beside.join(format!(".karas-update-{}", std::process::id())));
        std::fs::create_dir(&folder.0)
            .map_err(|err| format!("nothing can be put into {}: {err}", beside.display()))?;
        let archive = folder.0.join("Karas.zip");
        let mut download = curl(DOWNLOAD_LIMIT);
        download.arg("-o").arg(&archive).arg(&release.archive);
        run(download, DOWNLOAD_LIMIT)?;
        let mut unpack = Command::new("/usr/bin/ditto");
        unpack.args(["-x", "-k"]).arg(&archive).arg(&folder.0);
        run(unpack, LOCAL_LIMIT)?;

        let new = folder.0.join("Karas.app");
        self.check(&new, &release.version)?;
        trade(&new, &self.app).map_err(|err| format!("the app can't be replaced: {err}"))
    }

    /// Whether `new` is this app, in the version it is said to be.
    fn check(&self, new: &Path, version: &str) -> Result<(), String> {
        let mut verify = Command::new("/usr/bin/codesign");
        verify.args(["--verify", "--strict", &format!("-R={}", self.requirement)]).arg(new);
        run(verify, LOCAL_LIMIT).map_err(|why| format!("the download isn't from Karas: {why}"))?;
        let mut ask = Command::new("/usr/bin/plutil");
        ask.args(["-extract", "CFBundleShortVersionString", "raw"]).arg(new.join("Contents/Info.plist"));
        let said = run(ask, LOCAL_LIMIT)?;
        // An older one, signed as well, could be passed off as new.
        if said.trim() != version {
            return Err(format!("the download is version {}, not {version}", said.trim()));
        }
        Ok(())
    }
}

/// A folder that goes when this does, with all that is in it.
struct Folder(PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        if let Err(err) = std::fs::remove_dir_all(&self.0) {
            log::warn!("{} is left behind: {err}", self.0.display());
        }
    }
}

/// Swaps two folders in one step, so there is an app at every moment.
fn trade(a: &Path, b: &Path) -> std::io::Result<()> {
    let (a, b) = (CString::new(a.as_os_str().as_bytes())?, CString::new(b.as_os_str().as_bytes())?);
    // SAFETY: both paths end in a zero byte and outlive the call.
    match unsafe { libc::renamex_np(a.as_ptr(), b.as_ptr(), libc::RENAME_SWAP) } {
        0 => Ok(()),
        _ => Err(std::io::Error::last_os_error()),
    }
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
            "assets": [{ "name": "Karas-macOS-arm64.zip", "browser_download_url": "https://zip" }],
        });
        let release = release_of(&said, "aarch64").unwrap();
        assert_eq!((release.version.as_str(), release.archive.as_str()), ("0.4.0", "https://zip"));
        assert_eq!(release_of(&said, "x86_64"), None);
    }

    /// An app in `folder` that says it is `id`, signed without a certificate.
    fn app(folder: &Path, id: &str, version: &str) -> PathBuf {
        let app = folder.join("Karas.app");
        std::fs::create_dir_all(app.join("Contents/MacOS")).unwrap();
        std::fs::copy("/usr/bin/true", app.join("Contents/MacOS/Karas")).unwrap();
        let plist = format!(
            "<plist version=\"1.0\"><dict><key>CFBundleExecutable</key><string>Karas</string>\
             <key>CFBundleIdentifier</key><string>{id}</string>\
             <key>CFBundleShortVersionString</key><string>{version}</string></dict></plist>"
        );
        std::fs::write(app.join("Contents/Info.plist"), plist).unwrap();
        let mut sign = Command::new("/usr/bin/codesign");
        run({ sign.args(["-f", "-s", "-"]).arg(&app); sign }, LOCAL_LIMIT).unwrap();
        app
    }

    #[test]
    fn only_the_same_app_in_the_promised_version_takes_its_place() {
        let home = std::env::temp_dir().join(format!("karas-updates-{}", uuid::Uuid::new_v4()));
        let folder = Folder(home.clone());
        let installed = Installed {
            app: app(&home.join("Applications"), "karas", "0.3.0"),
            requirement: "identifier \"karas\"".to_string(),
        };
        let release = |id: &str, version: &str| {
            let name = format!("{id}-{version}");
            let archive = home.join(format!("{name}.zip"));
            let mut pack = Command::new("/usr/bin/ditto");
            pack.args(["-c", "-k", "--keepParent"]).arg(app(&home.join(name), id, version)).arg(&archive);
            run(pack, LOCAL_LIMIT).unwrap();
            Release {
                version: "0.4.0".into(),
                page: String::new(),
                archive: format!("file://{}", archive.display()),
            }
        };
        let version = || {
            let plist = std::fs::read_to_string(installed.app.join("Contents/Info.plist")).unwrap();
            if plist.contains("0.4.0") { "0.4.0" } else { "0.3.0" }
        };
        let other = installed.replace_with(&release("other", "0.4.0")).unwrap_err();
        assert!(other.contains("isn't from Karas"), "{other}");
        let old = installed.replace_with(&release("karas", "0.2.0")).unwrap_err();
        assert!(old.contains("version 0.2.0"), "{old}");
        assert_eq!(version(), "0.3.0");

        installed.replace_with(&release("karas", "0.4.0")).unwrap();
        assert_eq!(version(), "0.4.0");
        let left = std::fs::read_dir(home.join("Applications")).unwrap().count();
        assert_eq!(left, 1, "only the app itself stays");
        drop(folder);
    }
}

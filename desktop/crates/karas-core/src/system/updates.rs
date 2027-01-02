//! New versions of Karas, from its releases on GitHub. One is fetched while Karas runs, and takes
//! the place of the app on disk when that quits.

use std::ffi::CString;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use serde_json::Value;

use crate::herdr::core_setup::{has_ended, run};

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

/// Where apps belong.
pub fn applications() -> PathBuf {
    std::env::var_os("KARAS_APPLICATIONS").map_or_else(|| "/Applications".into(), PathBuf::from)
}

pub fn may_write_in(folder: &Path) -> bool {
    // SAFETY: the path ends in a zero byte and outlives the call.
    CString::new(folder.as_os_str().as_bytes())
        .is_ok_and(|folder| unsafe { libc::access(folder.as_ptr(), libc::W_OK) } == 0)
}

/// Why the app wasn't copied.
#[derive(Debug, PartialEq, Eq)]
pub enum NotCopied {
    /// There is one already, in this version. It is empty if that one doesn't tell.
    Taken(String),
    /// The one that is there is open. macOS opens no file dialog for it once its files are gone.
    Open,
    Failed(String),
}

/// The app this program runs from, if a newer one may take its place.
#[derive(Debug, Clone)]
pub struct Installed {
    app: PathBuf,
    /// What a program has to fulfil to count as the same app: its name and who signed it.
    requirement: String,
}

/// What the folders are called that new versions wait in, followed by the process that fetched it.
const FOLDER: &str = ".karas-update-";

impl Installed {
    pub fn new(app: PathBuf, requirement: String) -> Self {
        Self { app, requirement }
    }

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
            .then(|| Self::new(app.to_path_buf(), requirement.to_string()))
    }

    /// Whether nothing can ever take its place where it is: on a disk image, or in the read-only
    /// place that macOS runs a download from until somebody moves it.
    pub fn is_stuck(&self) -> bool {
        let Ok(app) = CString::new(self.app.as_os_str().as_bytes()) else { return false };
        let mut disk = std::mem::MaybeUninit::<libc::statfs>::uninit();
        // SAFETY: the path ends in a zero byte, and `disk` is only read once it was filled in.
        unsafe {
            libc::statfs(app.as_ptr(), disk.as_mut_ptr()) == 0
                && disk.assume_init().f_flags & libc::MNT_RDONLY as u32 != 0
        }
    }

    /// Copies the app into `folder`, and returns where it is there. What is there already only goes
    /// if it is to `replace` that.
    pub fn copy_to(&self, folder: &Path, replace: bool) -> Result<PathBuf, NotCopied> {
        let there = folder.join("Karas.app");
        let is_taken = there.symlink_metadata().is_ok();
        if is_taken && !replace {
            return Err(NotCopied::Taken(version_of(&there).unwrap_or_default()));
        }
        let mut look = Command::new("/usr/bin/pgrep");
        look.arg("-xf").arg(there.join("Contents/MacOS/Karas"));
        if is_taken && run(look, LOCAL_LIMIT).is_ok() {
            return Err(NotCopied::Open);
        }
        self.copy_over(folder, &there, is_taken).map_err(NotCopied::Failed)?;
        Ok(there)
    }

    fn copy_over(&self, folder: &Path, there: &Path, is_taken: bool) -> Result<(), String> {
        let (_waits, new) = self.make_room(folder)?;
        let mut copy = Command::new("/usr/bin/ditto");
        copy.arg(&self.app).arg(&new);
        run(copy, LOCAL_LIMIT)?;
        self.check(&new, &version_of(&self.app)?)?;
        // Still marked as a download, macOS would run the copy from a read-only place again. The
        // user has allowed this very app already. `ditto --noqtn` leaves the mark.
        let mut unmark = Command::new("/usr/bin/xattr");
        unmark.args(["-dr", "com.apple.quarantine"]).arg(&new);
        run(unmark, LOCAL_LIMIT)?;
        let put = if is_taken { trade(&new, there) } else { std::fs::rename(&new, there) };
        put.map_err(|err| format!("nothing can be put into {}: {err}", folder.display()))
    }

    /// Makes a folder in `beside` for a new app to wait in, on the same disk so that the two can
    /// trade places, and says where the app goes.
    fn make_room(&self, beside: &Path) -> Result<(Folder, PathBuf), String> {
        remove_left_behind(beside);
        let folder = Folder(beside.join(format!("{FOLDER}{}", std::process::id())));
        std::fs::create_dir(&folder.0)
            .map_err(|err| format!("nothing can be put into {}: {err}", beside.display()))?;
        let new = folder.0.join("Karas.app");
        Ok((folder, new))
    }

    /// Downloads a release and checks it. The app stays as it is.
    pub fn fetch(&self, release: &Release) -> Result<Fetched, String> {
        let (folder, new) = self.make_room(self.app.parent().ok_or("the app is nowhere")?)?;
        let archive = folder.0.join("Karas.zip");
        let mut download = curl(DOWNLOAD_LIMIT);
        download.arg("-o").arg(&archive).arg(&release.archive);
        run(download, DOWNLOAD_LIMIT)?;
        let mut unpack = Command::new("/usr/bin/ditto");
        unpack.args(["-x", "-k"]).arg(&archive).arg(&folder.0);
        run(unpack, LOCAL_LIMIT)?;

        self.check(&new, &release.version)?;
        let instead_of = version_of(&self.app)?;
        let version = release.version.clone();
        Ok(Fetched { version, instead_of, app: self.app.clone(), new, _folder: folder })
    }

    /// Whether `new` is this app, in the version it is said to be.
    fn check(&self, new: &Path, version: &str) -> Result<(), String> {
        let mut verify = Command::new("/usr/bin/codesign");
        verify.args(["--verify", "--strict", &format!("-R={}", self.requirement)]).arg(new);
        run(verify, LOCAL_LIMIT).map_err(|why| format!("the new app isn't from Karas: {why}"))?;
        // An older one, signed as well, could be passed off as new.
        let said = version_of(new)?;
        if said != version {
            return Err(format!("the new app is version {said}, not {version}"));
        }
        Ok(())
    }
}

/// A newer version of the app that waits beside it, for as long as this is there.
///
/// It can't take its place while the app runs: once the files a program was started from are gone,
/// macOS opens no file dialog for it anymore, and blocks it for some ten seconds at an attempt.
pub struct Fetched {
    pub version: String,
    instead_of: String,
    app: PathBuf,
    new: PathBuf,
    _folder: Folder,
}

impl Fetched {
    /// Puts it where the app is, and removes that. For when the app quits.
    pub fn put_in_place(self) -> Result<(), String> {
        // Somebody may have installed another one by hand, maybe a newer one.
        let there = version_of(&self.app)?;
        if there != self.instead_of {
            return Err(format!("version {there} was installed meanwhile"));
        }
        trade(&self.new, &self.app).map_err(|err| format!("the app can't be replaced: {err}"))
    }
}

fn version_of(app: &Path) -> Result<String, String> {
    let mut ask = Command::new("/usr/bin/plutil");
    ask.args(["-extract", "CFBundleShortVersionString", "raw"]).arg(app.join("Contents/Info.plist"));
    Ok(run(ask, LOCAL_LIMIT)?.trim().to_string())
}

/// Removes what a Karas fetched that was ended before it could do so itself.
fn remove_left_behind(beside: &Path) {
    for entry in std::fs::read_dir(beside).into_iter().flatten().flatten() {
        let name = entry.file_name();
        let owner = name.to_str().and_then(|name| name.strip_prefix(FOLDER)?.parse().ok());
        // This one fetches again only once nothing of its own waits.
        if owner.is_some_and(|pid: i32| has_ended(pid) || pid.unsigned_abs() == std::process::id()) {
            drop(Folder(entry.path()));
        }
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
            "assets": [
                { "name": "Karas-macOS-arm64.dmg", "browser_download_url": "https://dmg" },
                { "name": "Karas-macOS-arm64.zip", "browser_download_url": "https://zip" },
            ],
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
    fn only_the_same_app_in_the_promised_version_takes_its_place_and_only_when_told_to() {
        let home = std::env::temp_dir().join(format!("karas-updates-{}", uuid::Uuid::new_v4()));
        let folder = Folder(home.clone());
        let installed = Installed::new(
            app(&home.join("Applications"), "karas", "0.3.0"),
            "identifier \"karas\"".to_string(),
        );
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
        let version = || version_of(&installed.app).unwrap();
        let left = || std::fs::read_dir(home.join("Applications")).unwrap().count();
        let refused = |release: Release| installed.fetch(&release).err().unwrap();
        let other = refused(release("other", "0.4.0"));
        assert!(other.contains("isn't from Karas"), "{other}");
        let old = refused(release("karas", "0.2.0"));
        assert!(old.contains("version 0.2.0"), "{old}");
        assert_eq!((version().as_str(), left()), ("0.3.0", 1));

        // What a Karas left that was killed. No process has this number.
        std::fs::create_dir(home.join("Applications/.karas-update-99999999")).unwrap();
        let new = release("karas", "0.4.0");
        let fetched = installed.fetch(&new).unwrap();
        assert_eq!((version().as_str(), left()), ("0.3.0", 2), "the app that runs is left alone");
        fetched.put_in_place().unwrap();
        assert_eq!((version().as_str(), left()), ("0.4.0", 1), "only the app itself stays");

        let fetched = installed.fetch(&new).unwrap();
        app(&home.join("Applications"), "karas", "0.5.0");
        assert!(fetched.put_in_place().unwrap_err().contains("0.5.0 was installed meanwhile"));
        assert_eq!((version().as_str(), left()), ("0.5.0", 1));

        let elsewhere = home.join("Elsewhere");
        std::fs::create_dir(&elsewhere).unwrap();
        let other = Installed::new(installed.app.clone(), "identifier \"other\"".to_string());
        let refused = other.copy_to(&elsewhere, false);
        assert!(matches!(&refused, Err(NotCopied::Failed(why)) if why.contains("isn't from Karas")), "{refused:?}");
        assert_eq!(std::fs::read_dir(&elsewhere).unwrap().count(), 0, "what was refused is left behind");
        drop(folder);
    }
}

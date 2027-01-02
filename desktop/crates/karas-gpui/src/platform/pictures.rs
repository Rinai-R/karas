//! Pictures that only the system can read.

use std::path::Path;

/// Writes the picture at `from` to `to` as PNG, and tells whether that worked. macOS reads HEIC and
/// AVIF itself.
#[cfg(target_os = "macos")]
pub fn write_as_png(from: &Path, to: &Path) -> bool {
    let mut sips = std::process::Command::new("/usr/bin/sips");
    sips.args(["-s", "format", "png"]).arg(from).arg("--out").arg(to);
    sips.output().is_ok_and(|out| out.status.success())
}

/// Other systems may or may not have something for it.
#[cfg(not(target_os = "macos"))]
pub fn write_as_png(_: &Path, _: &Path) -> bool {
    false
}

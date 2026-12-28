//! Self update: read the version.txt of the github release, pull the setup exe
//! when it is newer, and hand the install over to it.

use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::Sender;

use crate::app::WorkerMsg;

/// What the release workflow publishes next to the setup. A plain file download
/// has no hourly quota, unlike the api, so it can be asked on every start.
const VERSION_TXT: &str =
    "https://github.com/Cheesestrap/Cheesestrap/releases/download/release/version.txt";
/// The setup, under the same name in every release.
const SETUP: &str = "Cheesestrap-Setup.exe";
const DOWNLOADS: &str = "https://github.com/Cheesestrap/Cheesestrap/releases/download/release";

/// The running version, straight out of Cargo.toml.
pub fn current() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// The self update replaces our own exe, which only works from the installed
/// copy. A loose exe sitting in a downloads folder would get the setup run on
/// it and end up with a second copy under program files while the one the user
/// launched stayed old, so we just skip instead.
pub fn can_self_update() -> bool {
    let Some(dir) = crate::roblox::app_base_dir() else {
        return false;
    };
    dir.join("unins000.exe").exists() || dir.join("unins000.dat").exists()
}

#[derive(Clone)]
pub struct Release {
    pub version: String,
    pub asset_name: String,
    pub asset_url: String,
    pub size: u64,
    /// lowercase hex, checked before the setup is allowed to run
    pub sha256: String,
}

/// Reads `2.0.0`, and nothing that only looks similar.
fn parts(version: &str) -> Option<[u64; 3]> {
    let mut nums = version.split('.').map(|p| {
        let digits = !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit());
        digits.then(|| p.parse().ok()).flatten()
    });
    let all = [nums.next()??, nums.next()??, nums.next()??];
    nums.next().is_none().then_some(all)
}

/// Compares number by number, as plain text `2.10.0` would lose to `2.9.0`.
fn newer(candidate: &str, base: &str) -> bool {
    parts(candidate) > parts(base)
}

/// Reads version.txt, `key=value` per line:
///
/// ```text
/// app=2.0.0
/// version=9999-2-0-0
/// file=Cheesestrap-Setup.exe
/// size=7949423
/// sha256=81ae...
/// ```
///
/// `version` is only there for the builds from before 2.0.0. They were numbered
/// by date and look for something higher in that form, without it they would
/// never update again.
///
/// Strict on purpose. Whatever this returns gets downloaded and run as admin.
fn parse_version_txt(text: &str) -> Option<Release> {
    let get = |key: &str| {
        text.lines()
            .filter_map(|l| l.split_once('='))
            .find(|(k, _)| k.trim() == key)
            .map(|(_, v)| v.trim().to_string())
    };
    let version = get("app")?;
    let asset_name = get("file")?;
    parts(&version)?;
    // the file name ends up in a path, so nothing but our own setup will do
    if asset_name != SETUP {
        return None;
    }
    Some(Release {
        version,
        asset_url: format!("{DOWNLOADS}/{asset_name}"),
        asset_name,
        size: get("size")?.parse().ok()?,
        sha256: get("sha256").and_then(|h| clean_sha256(&h))?,
    })
}

fn clean_sha256(hash: &str) -> Option<String> {
    (hash.len() == 64 && hash.chars().all(|c| c.is_ascii_hexdigit()))
        .then(|| hash.to_ascii_lowercase())
}

/// `Ok(None)` means we are already on the newest release.
pub fn check() -> Result<Option<Release>, String> {
    let text = crate::net::client()
        .get(VERSION_TXT)
        .send()
        .and_then(|res| res.error_for_status())
        .and_then(|res| res.text())
        .map_err(|e| format!("could not reach github: {e}"))?;
    let rel = parse_version_txt(&text).ok_or("version.txt makes no sense.")?;
    Ok(newer(&rel.version, current()).then_some(rel))
}

/// Streams the setup into our own folder, reporting progress the same way the
/// roblox download does so the bar behaves identically for both.
///
/// Not the temp folder: the setup runs as admin, and there any program could
/// swap it after the checksum was looked at.
pub fn download(release: &Release, tx: &Sender<WorkerMsg>) -> Result<PathBuf, String> {
    tx.send(WorkerMsg::Log(format!(
        "downloading Cheesestrap {} ({} MB)...",
        release.version,
        release.size / 1_048_576
    )))
    .ok();

    let setup = crate::roblox::installer_path(&release.asset_name)?;
    let size = release.size;
    crate::net::download_to(&release.asset_url, &setup, tx, 0, size, size)?;
    if file_sha256(&setup)? != release.sha256 {
        let _ = std::fs::remove_file(&setup);
        return Err("the setup does not match its checksum.".to_string());
    }
    Ok(setup)
}

fn file_sha256(path: &Path) -> Result<String, String> {
    use sha2::{Digest, Sha256};
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    Ok(Sha256::digest(&bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}

/// Runs the setup after we are out of the way.
///
/// The setup cannot overwrite a running exe, so a detached powershell waits for
/// our pid to go away and then starts it. Spawning it before we close keeps the
/// window on screen just long enough to show what happened.
///
/// `-Verb RunAs` is deliberate: the app normally already runs elevated, but if
/// that relaunch ever fails the setup would otherwise die on a consent prompt
/// nobody sees, leaving the user with no update and no clue.
pub fn spawn_setup(setup: &Path) -> Result<(), String> {
    let pid = std::process::id();
    // inno re-launches itself out of a temp folder, so this copy is free to
    // delete once the setup is done with it
    let path = setup.display().to_string().replace('\'', "''");
    let script = format!(
        "Wait-Process -Id {pid} -ErrorAction SilentlyContinue; \
         $p = Start-Process -FilePath '{path}' -Verb RunAs -PassThru \
         -ArgumentList '/VERYSILENT','/SUPPRESSMSGBOXES','/NORESTART'; \
         $p.WaitForExit(); \
         Remove-Item '{path}' -Force -ErrorAction SilentlyContinue"
    );
    Command::new("powershell")
        .args([
            "-NoProfile",
            "-WindowStyle",
            "Hidden",
            "-Command",
            &script,
        ])
        .creation_flags(crate::roblox::CREATE_NO_WINDOW)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("could not start the setup: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn later_versions_win() {
        assert!(newer("2.0.1", "2.0.0"));
        assert!(newer("2.10.0", "2.9.9"));
        assert!(newer("3.0.0", "2.99.99"));
        assert!(!newer("2.0.0", "2.0.0"));
        assert!(!newer("1.9.9", "2.0.0"));
        for bad in ["", "2.0", "2.0.0.1", "v2.0.0", "2..0", "+2.0.0", "2026-10-08-1415"] {
            assert_eq!(parts(bad), None, "{bad}");
        }
        assert!(parts(current()).is_some());
    }

    #[test]
    fn version_txt_is_read_strictly() {
        let hash = "AB".repeat(32);
        let good = format!(
            "app=2.1.0\r\nversion=9999-2-1-0\r\nfile=Cheesestrap-Setup.exe\r\nsize=42\r\nsha256={hash}\r\n"
        );
        let rel = parse_version_txt(&good).unwrap();
        assert_eq!(rel.version, "2.1.0");
        assert_eq!(rel.size, 42);
        assert_eq!(rel.sha256, "ab".repeat(32));
        assert!(rel.asset_url.ends_with("/release/Cheesestrap-Setup.exe"));

        // no hash, not a version, a path, a github error page
        assert!(parse_version_txt(&good.replace("sha256", "md5")).is_none());
        assert!(parse_version_txt(&good.replace("app=2", "app=v2")).is_none());
        assert!(parse_version_txt(&good.replace("file=", "file=..\\")).is_none());
        assert!(parse_version_txt("<html>Not Found</html>").is_none());
    }
}

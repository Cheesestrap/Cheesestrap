//! Self update: ask the github releases api whether a newer Cheesestrap is
//! out, pull its setup exe, and hand the install over to it.

use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::Sender;

use crate::app::WorkerMsg;

/// What the release workflow publishes next to the setup. A plain file download
/// has no hourly quota, unlike the api, so it can be asked on every start.
const VERSION_TXT: &str =
    "https://github.com/nenquen/cheesestrap/releases/download/release/version.txt";
/// The setup, under the same name in every release.
const SETUP: &str = "Cheesestrap-Setup.exe";
const DOWNLOADS: &str = "https://github.com/nenquen/cheesestrap/releases/download/release";

/// Only the fallback, for a release that carries no version.txt.
const API: &str = "https://api.github.com/repos/nenquen/cheesestrap/releases?per_page=10";

/// The running version.
///
/// Normally the date based stamp that `installer\stamp-version.ps1` puts in the
/// environment, so it is when this binary was built. Falls back to the crate
/// version for a plain `cargo build` with no stamp, which is only ever a local
/// dev build.
pub fn current() -> &'static str {
    option_env!("CHEESESTRAP_VERSION").unwrap_or(env!("CARGO_PKG_VERSION"))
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

/// Compares the number groups, so `2026-10-08-1415` beats `2026-10-07-0900`
/// and also beats `2026-10-08-0900`. A plain string compare gets that wrong
/// and would never offer the update.
pub fn newer(candidate: &str, base: &str) -> bool {
    let parse = |s: &str| -> Vec<u64> {
        s.trim()
            .trim_start_matches('v')
            .split(['.', '-'])
            .map(|p| p.parse::<u64>().unwrap_or(0))
            .collect()
    };
    let (a, b) = (parse(candidate), parse(base));
    for i in 0..a.len().max(b.len()) {
        let x = a.get(i).copied().unwrap_or(0);
        let y = b.get(i).copied().unwrap_or(0);
        if x != y {
            return x > y;
        }
    }
    false
}

/// Shows the stamp the way people write dates, `08-10-2026 14:36`.
///
/// The stored stamp stays `2026-10-08-1436` on purpose. Day first does not
/// survive a numeric compare of the parts, and every installed build compares it,
/// so reordering it would leave every build that is already installed unable to
/// tell that a newer one exists. Only the display is reordered.
pub fn pretty(version: &str) -> String {
    let parts: Vec<&str> = version.split('-').collect();
    if parts.len() != 4 || parts.iter().any(|p| p.is_empty() || !p.chars().all(|c| c.is_ascii_digit()))
    {
        return version.to_string();
    }
    if parts[3].len() != 4 {
        return version.to_string();
    }
    format!(
        "{}-{}-{} {}:{}",
        parts[2],
        parts[1],
        parts[0],
        &parts[3][..2],
        &parts[3][2..]
    )
}

fn header_num(res: &reqwest::blocking::Response, name: &str) -> Option<u64> {
    res.headers().get(name)?.to_str().ok()?.parse().ok()
}

/// Whether this looks like `2026-10-08-1415`.
fn is_stamp(version: &str) -> bool {
    let parts: Vec<&str> = version.split('-').collect();
    parts.len() == 4
        && parts
            .iter()
            .all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()))
}

/// Pulls the version out of a release title, `Cheesestrap 2026-10-08-1415`. The
/// tag is always just "release" and the setup has no version in its name.
fn version_from_title(title: &str) -> Option<String> {
    title
        .split_whitespace()
        .last()
        .filter(|v| is_stamp(v))
        .map(str::to_string)
}

/// Reads version.txt, `key=value` per line:
///
/// ```text
/// version=2026-10-08-1415
/// file=Cheesestrap-Setup.exe
/// size=7949423
/// sha256=81ae...
/// ```
///
/// Strict on purpose. Whatever this returns gets downloaded and run as admin.
fn parse_version_txt(text: &str) -> Option<Release> {
    let get = |key: &str| {
        text.lines()
            .filter_map(|l| l.split_once('='))
            .find(|(k, _)| k.trim() == key)
            .map(|(_, v)| v.trim().to_string())
    };
    let version = get("version")?;
    let asset_name = get("file")?;
    // the file name ends up in a path, so nothing but our own setup will do
    if !is_stamp(&version) || asset_name != SETUP {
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

fn fetch_version_txt() -> Option<Release> {
    let text = crate::net::client()
        .get(VERSION_TXT)
        .send()
        .ok()?
        .error_for_status()
        .ok()?
        .text()
        .ok()?;
    parse_version_txt(&text)
}

/// `Ok(None)` means we are already on the newest release.
pub fn check() -> Result<Option<Release>, String> {
    let best = match fetch_version_txt() {
        Some(rel) => rel,
        None => fetch_from_api()?,
    };
    Ok(newer(&best.version, current()).then_some(best))
}

/// The rate limit is unauthenticated, 60 requests an hour for the whole ip
/// address, so it is worth reading the headers back out. A silent 403 that we
/// treat as "no update" is how a version check quietly dies.
fn fetch_from_api() -> Result<Release, String> {
    let res = crate::net::client()
        .get(API)
        .header("accept", "application/vnd.github+json")
        .send()
        .map_err(|e| format!("could not reach github: {e}"))?;

    if !res.status().is_success() {
        if res.status().as_u16() == 403 && header_num(&res, "x-ratelimit-remaining") == Some(0) {
            let reset = header_num(&res, "x-ratelimit-reset").unwrap_or(0);
            let mins = reset.saturating_sub(unix_now()) / 60 + 1;
            return Err(format!("github rate limit reached, try again in {mins} min."));
        }
        return Err(format!("github answered {}", res.status()));
    }

    let v: serde_json::Value = res.json().map_err(|e| format!("bad release json: {e}"))?;
    let releases = v.as_array().ok_or("release list was not an array.")?;

    // Not /releases/latest on purpose. github decides "latest" by created_at,
    // and we keep amending the same release instead of making a new one, so its
    // created_at never moves. Taking the highest version across everything we
    // see does not care about ordering at all.
    let mut best: Option<Release> = None;
    for rel in releases.iter().filter_map(parse_release) {
        if best.as_ref().is_none_or(|b| newer(&rel.version, &b.version)) {
            best = Some(rel);
        }
    }
    best.ok_or_else(|| "no release with an installable exe.".to_string())
}

fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Pulls the setup asset and the version out of one release object.
fn parse_release(release: &serde_json::Value) -> Option<Release> {
    // drafts and prereleases are things being worked on, not things to ship
    if release["draft"].as_bool() == Some(true)
        || release["prerelease"].as_bool() == Some(true)
    {
        return None;
    }
    let assets = release["assets"].as_array()?;
    let pick = assets.iter().find(|a| a["name"].as_str() == Some(SETUP))?;
    let asset_name = pick["name"].as_str()?.to_string();
    let asset_url = pick["browser_download_url"].as_str()?.to_string();
    if asset_url.is_empty() {
        return None;
    }
    Some(Release {
        version: version_from_title(release["name"].as_str()?)?,
        asset_name,
        asset_url,
        size: pick["size"].as_u64().unwrap_or(0),
        sha256: pick["digest"]
            .as_str()
            .and_then(|d| d.strip_prefix("sha256:"))
            .and_then(clean_sha256)?,
    })
}

/// Streams the setup into our own folder, reporting progress the same way the
/// roblox download does so the bar behaves identically for both.
///
/// Not the temp folder: the setup runs as admin, and there any program could
/// swap it after the checksum was looked at.
pub fn download(release: &Release, tx: &Sender<WorkerMsg>) -> Result<PathBuf, String> {
    tx.send(WorkerMsg::Log(format!(
        "downloading Cheesestrap {} ({} MB)...",
        pretty(&release.version),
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
    fn later_builds_win() {
        assert!(newer("2026-10-08-1415", "2026-10-07-2359"));
        assert!(newer("2026-10-08-1415", "2026-10-08-0900"));
        assert!(newer("2026-11-01-0000", "2026-10-31-2359"));
        assert!(newer("2027-01-01-0000", "2026-12-31-2359"));
        // same minute is not newer
        assert!(!newer("2026-10-08-1415", "2026-10-08-1415"));
        assert!(!newer("2026-10-08-0900", "2026-10-08-1415"));
        // the day has to win over the time, this is the trap
        assert!(newer("2026-10-09-0001", "2026-10-08-2359"));
        // the crate version a plain cargo build falls back to still compares
        assert!(newer("2026-10-08-1415", "1.0.0"));
    }

    // Guards the reason the stamp stays iso. If it were day first, a build
    // that is already installed would read the newest file name as
    // 10 < 2026 and decide it was never offered an update.
    #[test]
    fn a_day_first_stamp_would_be_invisible_to_installed_builds() {
        let installed = "2026-10-08-1438";
        let day_first = "08-10-2026-1445"; // same day, seven minutes later
        assert!(!newer(day_first, installed), "day first cannot be shipped");
        assert!(newer("2026-10-08-1445", installed), "iso can");
    }

    #[test]
    fn version_txt_is_read_strictly() {
        let hash = "AB".repeat(32);
        let good = format!(
            "version=2026-10-08-1415\r\nfile=Cheesestrap-Setup.exe\r\nsize=42\r\nsha256={hash}\r\n"
        );
        let rel = parse_version_txt(&good).unwrap();
        assert_eq!(rel.version, "2026-10-08-1415");
        assert_eq!(rel.size, 42);
        assert_eq!(rel.sha256, "ab".repeat(32));
        assert!(rel.asset_url.ends_with("/release/Cheesestrap-Setup.exe"));

        // no hash, not a version, a path, a github error page
        assert!(parse_version_txt(&good.replace("sha256", "md5")).is_none());
        assert!(parse_version_txt(&good.replace("version=2026", "version=v2026")).is_none());
        assert!(parse_version_txt(&good.replace("file=", "file=..\\")).is_none());
        assert!(parse_version_txt("<html>Not Found</html>").is_none());
    }

    #[test]
    fn stamps_display_nicely() {
        // day first on screen, iso underneath
        assert_eq!(pretty("2026-10-08-1415"), "08-10-2026 14:15");
        assert_eq!(pretty("2026-01-02-0304"), "02-01-2026 03:04");
        // anything that is not a stamp is left alone
        assert_eq!(pretty("1.0.0"), "1.0.0");
        assert_eq!(pretty(""), "");
    }

    #[test]
    fn a_release_is_read_from_the_api() {
        let digest = format!("sha256:{}", "ab".repeat(32));
        let release = |title: &str, file: &str| {
            serde_json::json!({
                "name": title,
                "assets": [
                    { "name": "version.txt", "browser_download_url": "https://x/v" },
                    // how older releases named it, not ours to pick
                    {
                        "name": "Cheesestrap-Setup-2026-10-08-1415-x64.exe",
                        "browser_download_url": "https://x/old",
                    },
                    { "name": file, "browser_download_url": "https://x/s", "size": 7, "digest": digest },
                ],
            })
        };
        let rel = parse_release(&release("Cheesestrap 2026-10-08-1415", SETUP)).unwrap();
        assert_eq!(rel.version, "2026-10-08-1415");
        assert_eq!(rel.asset_url, "https://x/s");
        // without a checksum there is nothing to check the setup against
        let mut bare = release("Cheesestrap 2026-10-08-1415", SETUP);
        bare["assets"][2]["digest"] = serde_json::Value::Null;
        assert!(parse_release(&bare).is_none());
        assert!(parse_release(&release("Cheesestrap", SETUP)).is_none());
        assert!(parse_release(&release("Cheesestrap 1.0.10", SETUP)).is_none());
        assert!(parse_release(&release("Cheesestrap 2026-10-08-1415", "a.exe")).is_none());
    }
}
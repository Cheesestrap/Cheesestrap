//! Everything about mocktail, the open source program that runs roblox here:
//! https://github.com/komaruworld/mocktail
//!
//! Roblox has no linux version. Mocktail runs the android one, gets it by itself
//! and keeps it up to date. We look after mocktail.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::Sender;

use serde_json::Value;

use crate::app::WorkerMsg;
use crate::flags::Graphics;

const LATEST: &str = "https://api.github.com/repos/komaruworld/mocktail/releases/latest";
const DOWNLOADS: &str = "https://github.com/komaruworld/mocktail/releases/download/";

/// The same discord application the windows program uses.
const DISCORD_APP: &str = "1587049949118603326";

/// Our folder, `~/.local/share/cheesestrap` unless the system says otherwise.
pub fn base_dir() -> Result<PathBuf, String> {
    dirs::data_dir()
        .map(|d| d.join("cheesestrap"))
        .ok_or_else(|| "no home folder.".to_string())
}

fn dir() -> Result<PathBuf, String> {
    Ok(base_dir()?.join("mocktail"))
}

pub fn log_path() -> Result<PathBuf, String> {
    Ok(base_dir()?.join("mocktail.log"))
}

#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub version: String,
    url: String,
    size: u64,
    /// lowercase hex, checked before the file is allowed to run
    sha256: String,
}

/// Reads `1.0.5`, and nothing that only looks similar.
fn parts(version: &str) -> Option<Vec<u64>> {
    version
        .split('.')
        .map(|p| {
            let digits = !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit());
            digits.then(|| p.parse().ok()).flatten()
        })
        .collect()
}

/// Picks the file for this processor out of what github says about a release.
///
/// Strict on purpose, whatever this returns gets downloaded and run.
fn parse_release(json: &Value, arch: &str) -> Option<Release> {
    let version = json["tag_name"].as_str()?;
    parts(version)?;
    let name = format!("Mocktail-{version}-{arch}.AppImage");
    let asset = json["assets"].as_array()?.iter().find(|a| a["name"] == name.as_str())?;
    let sha256 = asset["digest"].as_str()?.strip_prefix("sha256:")?.to_ascii_lowercase();
    if sha256.len() != 64 || !sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    Some(Release {
        version: version.to_string(),
        url: format!("{DOWNLOADS}{version}/{name}"),
        size: asset["size"].as_u64()?,
        sha256,
    })
}

pub fn latest() -> Result<Release, String> {
    let json: Value = crate::net::client()
        .get(LATEST)
        .send()
        .and_then(|r| r.error_for_status())
        .and_then(|r| r.json())
        .map_err(|e| format!("could not reach github: {e}"))?;
    parse_release(&json, std::env::consts::ARCH)
        .ok_or_else(|| "there is no mocktail for this computer.".to_string())
}

fn path_of(dir: &Path, version: &str) -> PathBuf {
    dir.join(format!("Mocktail-{version}.AppImage"))
}

/// Every version in a folder, the newest one last.
fn versions_in(dir: &Path) -> Vec<String> {
    let mut found: Vec<String> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            let version = name.strip_prefix("Mocktail-")?.strip_suffix(".AppImage")?;
            parts(version).map(|_| version.to_string())
        })
        .collect();
    found.sort_by_key(|v| parts(v));
    found
}

pub fn installed() -> Option<String> {
    versions_in(&dir().ok()?).pop()
}

/// Downloads a release and drops the ones before it. The file only gets its real
/// name once it is complete, so a cut off one is never started.
pub fn install(release: &Release, tx: &Sender<WorkerMsg>) -> Result<(), String> {
    let dir = dir()?;
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let part = dir.join("download.part");
    crate::net::download(&release.url, &part, release.size, &release.sha256, tx)?;
    fs::set_permissions(&part, fs::Permissions::from_mode(0o755)).map_err(|e| e.to_string())?;
    fs::rename(&part, path_of(&dir, &release.version)).map_err(|e| e.to_string())?;
    for old in versions_in(&dir).iter().filter(|v| **v != release.version) {
        let _ = fs::remove_file(path_of(&dir, old));
    }
    Ok(())
}

/// Deletes mocktail and nothing else, roblox and the login belong to it and stay
/// where it put them.
pub fn remove() -> Result<(), String> {
    fs::remove_dir_all(dir()?).map_err(|e| e.to_string())
}

/// What mocktail is started with. All of it goes along with the start, so its own
/// config file stays the way it is.
fn command(program: &Path, link: Option<&str>, graphics: &Graphics, discord: bool) -> Command {
    let mut c = Command::new(program);
    if graphics.opengl {
        c.args(["--graphics", "opengl"]);
    }
    if let Some(link) = link {
        c.args(["--launch-uri", link]);
    }
    c.env("MOCKTAIL_CLIENT_SETTINGS_OVERRIDES_JSON", graphics.json())
        .env("MOCKTAIL_DISCORD_RPC_ENABLED", if discord { "1" } else { "0" })
        .env("MOCKTAIL_DISCORD_APPLICATION_ID", DISCORD_APP)
        // these would be about our own appimage
        .env_remove("APPIMAGE")
        .env_remove("APPDIR");
    if !Path::new("/dev/fuse").exists() {
        c.env("APPIMAGE_EXTRACT_AND_RUN", "1");
    }
    c
}

/// Starts roblox. It keeps running when we close.
pub fn launch(
    version: &str,
    link: Option<&str>,
    graphics: &Graphics,
    discord: bool,
) -> Result<Child, String> {
    let log = fs::File::create(log_path()?).map_err(|e| e.to_string())?;
    let err = log.try_clone().map_err(|e| e.to_string())?;
    command(&path_of(&dir()?, version), link, graphics, discord)
        .stdin(Stdio::null())
        .stdout(log)
        .stderr(err)
        // its own group, or closing a terminal we came from takes the game along
        .process_group(0)
        .spawn()
        .map_err(|e| e.to_string())
}

/// The last thing mocktail complained about, for when it closes right away.
pub fn last_error() -> Option<String> {
    let text = fs::read(log_path().ok()?).ok()?;
    let text = String::from_utf8_lossy(&text);
    let lines = || text.lines().rev().map(str::trim).filter(|l| !l.is_empty());
    lines()
        .find(|l| l.contains("[FATAL]") || l.starts_with("mocktail:"))
        .or_else(|| lines().next())
        .map(str::to_string)
}

pub fn open_folder() -> Result<(), String> {
    let dir = base_dir()?;
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Command::new("xdg-open")
        .arg(dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("xdg-open: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn release(tag: &str, digest: &str) -> Value {
        json!({ "tag_name": tag, "assets": [
            { "name": format!("Mocktail-{tag}-x86_64.AppImage.zsync"), "size": 1, "digest": digest },
            { "name": format!("Mocktail-{tag}-x86_64.AppImage"), "size": 42, "digest": digest },
        ]})
    }

    #[test]
    fn a_release_is_read_strictly() {
        let digest = format!("sha256:{}", "AB".repeat(32));
        let got = parse_release(&release("1.0.5", &digest), "x86_64").unwrap();
        assert_eq!(got.size, 42);
        assert_eq!(got.sha256, "ab".repeat(32));
        assert_eq!(got.url, format!("{DOWNLOADS}1.0.5/Mocktail-1.0.5-x86_64.AppImage"));

        assert!(parse_release(&release("1.0.5", &digest), "riscv64").is_none());
        assert!(parse_release(&release("1.0.5", "md5:1"), "x86_64").is_none());
        assert!(parse_release(&release("../../x", &digest), "x86_64").is_none());
        assert!(parse_release(&json!({ "message": "rate limit" }), "x86_64").is_none());
    }

    #[test]
    fn the_newest_version_is_used() {
        let dir = std::env::temp_dir().join(format!("cheesestrap-versions-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        for name in ["Mocktail-1.0.9.AppImage", "Mocktail-1.0.10.AppImage", "download.part", "Mocktail-x.AppImage"] {
            fs::write(dir.join(name), "").unwrap();
        }
        assert_eq!(versions_in(&dir), ["1.0.9", "1.0.10"]);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_choices_reach_mocktail() {
        let g = Graphics { msaa: Some(2), hide_grass: false, opengl: true };
        let c = command(Path::new("/x"), Some("roblox://placeId=1"), &g, false);
        let args: Vec<_> = c.get_args().collect();
        assert_eq!(args, ["--graphics", "opengl", "--launch-uri", "roblox://placeId=1"]);
        let env = |name: &str| {
            c.get_envs().find(|(k, _)| *k == name).and_then(|(_, v)| v?.to_str())
        };
        assert_eq!(env("MOCKTAIL_DISCORD_RPC_ENABLED"), Some("0"));
        assert_eq!(
            env("MOCKTAIL_CLIENT_SETTINGS_OVERRIDES_JSON"),
            Some(r#"{"FIntDebugForceMSAASamples":"2"}"#)
        );
        assert_eq!(command(Path::new("/x"), None, &Graphics::default(), true).get_args().count(), 0);
    }

    /// Needs the network and 160 MB, so only the build server asks for it.
    #[test]
    #[ignore]
    fn the_real_thing_downloads_and_starts() {
        let (tx, _rx) = std::sync::mpsc::channel();
        let rel = latest().unwrap();
        install(&rel, &tx).unwrap();
        assert_eq!(installed().as_deref(), Some(rel.version.as_str()));
        let out = command(&path_of(&dir().unwrap(), &rel.version), None, &Graphics::default(), false)
            .arg("--help")
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&out.stdout) + String::from_utf8_lossy(&out.stderr);
        println!("{text}");
        assert!(out.status.success(), "{:?}", out.status);
        assert!(text.contains("--launch-uri"));
        remove().unwrap();
        assert_eq!(installed(), None);
    }

    /// Puts a fake mocktail into the home folder, so only the build server asks
    /// for it.
    #[test]
    #[ignore]
    fn a_failed_start_says_why() {
        let path = path_of(&dir().unwrap(), "0.0.1");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let script = "#!/bin/sh\necho fine\necho '[FATAL] no vulkan' >&2\necho bye\nexit 1\n";
        fs::write(&path, script).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        let mut child = launch("0.0.1", None, &Graphics::default(), true).unwrap();
        assert!(!child.wait().unwrap().success());
        assert_eq!(last_error().as_deref(), Some("[FATAL] no vulkan"));
        remove().unwrap();
    }
}

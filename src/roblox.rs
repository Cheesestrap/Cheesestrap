use std::fs;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::sync::mpsc::Sender;

use crate::app::WorkerMsg;

const VERSION_API: &str =
    "https://clientsettingscdn.roblox.com/v2/client-version/WindowsPlayer";
const SETUP_CDN: &str = "https://setup.rbxcdn.com";

const APP_SETTINGS: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\r\n<Settings>\r\n\t<ContentFolder>content</ContentFolder>\r\n\t<BaseUrl>http://www.roblox.com</BaseUrl>\r\n</Settings>\r\n";

/// Keeps console tools from flashing a window, we are a gui process.
pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub fn app_base_dir() -> Option<PathBuf> {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
}

pub fn clients_dir() -> Option<PathBuf> {
    app_base_dir().map(|d| d.join("clients"))
}

pub fn installed_guids() -> Vec<String> {
    let mut out = Vec::new();
    let Some(dir) = clients_dir() else {
        return out;
    };
    let Ok(entries) = fs::read_dir(dir) else {
        return out;
    };
    for e in entries.flatten() {
        if let Some(name) = e.file_name().to_str() {
            if name.starts_with("version-") && e.path().join("RobloxPlayerBeta.exe").exists() {
                out.push(name.to_string());
            }
        }
    }
    out
}

/// The most recently installed client. Guids are hashes, so their order says
/// nothing about age and the folder time has to decide.
pub fn latest_installed() -> Option<String> {
    let dir = clients_dir()?;
    installed_guids()
        .into_iter()
        .max_by_key(|g| fs::metadata(dir.join(g)).and_then(|m| m.modified()).ok())
}

/// AppSettings.xml is written last, so without it the download was cut short.
pub fn client_ok(guid: &str) -> bool {
    let Some(dir) = clients_dir().map(|d| d.join(guid)) else {
        return false;
    };
    dir.join("RobloxPlayerBeta.exe").exists()
        && dir.join("content").exists()
        && dir.join("AppSettings.xml").exists()
}

pub fn player_exe(guid: &str) -> Option<PathBuf> {
    clients_dir().map(|d| d.join(guid).join("RobloxPlayerBeta.exe"))
}

pub fn fetch_latest_guid() -> Result<String, String> {
    let res: serde_json::Value = crate::net::client()
        .get(VERSION_API)
        .send()
        .map_err(|e| e.to_string())?
        .json()
        .map_err(|e| e.to_string())?;
    res.get("clientVersionUpload")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .ok_or_else(|| "bad version response".to_string())
}

struct Package {
    name: String,
    packed: u64,
}

fn fetch_manifest(guid: &str) -> Result<Vec<Package>, String> {
    let url = format!("{SETUP_CDN}/{guid}-rbxPkgManifest.txt");
    let text = crate::net::client()
        .get(&url)
        .send()
        .map_err(|e| e.to_string())?
        .error_for_status()
        .map_err(|e| e.to_string())?
        .text()
        .map_err(|e| e.to_string())?;
    let mut lines = text.lines();
    match lines.next() {
        Some("v0") => {}
        _ => return Err("bad package manifest".to_string()),
    }
    let rest: Vec<&str> = lines.collect();
    let mut out = Vec::new();
    for chunk in rest.chunks(4) {
        if chunk.len() < 4 {
            break;
        }
        let name = chunk[0].trim().to_string();
        let packed = chunk[2].trim().parse::<u64>().unwrap_or(0);
        out.push(Package { name, packed });
    }
    if out.is_empty() {
        return Err("empty package manifest".to_string());
    }
    Ok(out)
}

fn package_subdir(name: &str) -> Option<&'static str> {
    Some(match name {
        "RobloxApp.zip" | "Libraries.zip" | "redist.zip" | "WebView2.zip" => "",
        "shaders.zip" => "shaders",
        "ssl.zip" => "ssl",
        "content-avatar.zip" => "content/avatar",
        "content-configs.zip" => "content/configs",
        "content-fonts.zip" => "content/fonts",
        "content-sky.zip" => "content/sky",
        "content-sounds.zip" => "content/sounds",
        "content-textures2.zip" => "content/textures",
        "content-models.zip" => "content/models",
        "content-textures3.zip" => "PlatformContent/pc/textures",
        "content-terrain.zip" => "PlatformContent/pc/terrain",
        "content-platform-fonts.zip" => "PlatformContent/pc/fonts",
        "content-platform-dictionaries.zip" => {
            "PlatformContent/pc/shared_compression_dictionaries"
        }
        "extracontent-luapackages.zip" => "ExtraContent/LuaPackages",
        "extracontent-translations.zip" => "ExtraContent/translations",
        "extracontent-models.zip" => "ExtraContent/models",
        "extracontent-textures.zip" => "ExtraContent/textures",
        "extracontent-places.zip" => "ExtraContent/places",
        _ => return None,
    })
}

/// Holds the clients folder for one install at a time. A second play click on
/// the website starts a second process, which would otherwise wipe the folder the
/// first one is still filling. Released when the file is dropped.
fn lock_clients(tx: &Sender<WorkerMsg>) -> Result<fs::File, String> {
    const ERROR_SHARING_VIOLATION: i32 = 32;
    let dir = clients_dir().ok_or("no app folder")?;
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let mut told = false;
    loop {
        match fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .share_mode(0)
            .open(dir.join("install.lock"))
        {
            Ok(f) => return Ok(f),
            Err(e) if e.raw_os_error() == Some(ERROR_SHARING_VIOLATION) => {
                if !told {
                    told = true;
                    let _ = tx.send(WorkerMsg::Log(
                        "another cheesestrap is installing, waiting for it...".to_string(),
                    ));
                }
                std::thread::sleep(std::time::Duration::from_millis(500));
            }
            Err(e) => return Err(e.to_string()),
        }
    }
}

pub fn download_client(guid: &str, tx: &Sender<WorkerMsg>) -> Result<(), String> {
    let _lock = lock_clients(tx)?;
    // whoever held the lock may have just installed this very version
    if client_ok(guid) {
        return Ok(());
    }
    let pkgs: Vec<Package> = fetch_manifest(guid)?
        .into_iter()
        .filter(|p| !p.name.ends_with(".exe") && !p.name.contains("RuntimeInstaller"))
        .collect();
    if pkgs.is_empty() {
        return Err("empty package manifest".to_string());
    }
    let total: u64 = pkgs.iter().map(|p| p.packed).sum();
    let dir = clients_dir().ok_or("no local app data")?.join(guid);
    if dir.exists() {
        let _ = fs::remove_dir_all(&dir);
    }
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let res = download_all(guid, &pkgs, total, &dir, tx);
    if res.is_err() {
        let _ = fs::remove_dir_all(&dir);
    }
    res
}

fn download_all(
    guid: &str,
    pkgs: &[Package],
    total: u64,
    dir: &PathBuf,
    tx: &Sender<WorkerMsg>,
) -> Result<(), String> {
    let mut base: u64 = 0;
    for (i, pkg) in pkgs.iter().enumerate() {
        let _ = tx.send(WorkerMsg::Log(format!(
            "downloading {} ({}/{})...",
            pkg.name,
            i + 1,
            pkgs.len()
        )));
        let url = format!("{SETUP_CDN}/{guid}-{}", pkg.name);
        let tmp = std::env::temp_dir().join(format!("cheesestrap-{}.zip", pkg.name));
        crate::net::download_to(&url, &tmp, tx, base, total)?;
        let file = fs::File::open(&tmp).map_err(|e| e.to_string())?;
        let mut archive = zip::ZipArchive::new(file).map_err(|e| e.to_string())?;
        match package_subdir(&pkg.name) {
            Some("") | None => {
                archive.extract(dir).map_err(|e| e.to_string())?;
            }
            Some(sub) => {
                let target = dir.join(sub);
                fs::create_dir_all(&target).map_err(|e| e.to_string())?;
                archive.extract(&target).map_err(|e| e.to_string())?;
            }
        }
        let _ = fs::remove_file(&tmp);
        base += pkg.packed;
    }
    fs::write(dir.join("AppSettings.xml"), APP_SETTINGS).map_err(|e| e.to_string())?;
    Ok(())
}

/// Everything roblox keeps running that would hold its own files open.
const ROBLOX_PROCESSES: [&str; 5] = [
    "RobloxPlayerBeta.exe",
    "RobloxCrashHandler.exe",
    "RobloxPlayerLauncher.exe",
    "RobloxStudioBeta.exe",
    "RobloxStudioLauncherBeta.exe",
];

/// Removes roblox and reports line by line. One stuck folder does not stop the
/// rest, a half done uninstall that quits early is worse than one that says
/// what it could not get.
pub fn uninstall() -> Vec<String> {
    let mut done: Vec<String> = Vec::new();
    let mut kill = Command::new("taskkill");
    kill.arg("/F").creation_flags(CREATE_NO_WINDOW);
    for name in ROBLOX_PROCESSES {
        kill.args(["/IM", name]);
    }
    let _ = kill.output();

    let folders = [
        (clients_dir(), "our clients folder"),
        (roblox_appdata(), "roblox appdata folder"),
    ];
    for (dir, what) in folders {
        let Some(dir) = dir.filter(|d| d.exists()) else {
            continue;
        };
        done.push(match remove_dir_patiently(&dir) {
            Ok(()) => format!("removed: {what}."),
            Err(e) => format!("failed to remove {what}: {e}"),
        });
    }

    let entries = delete_roblox_registry();
    // that sweep takes our own website handler with it, put it back or the play
    // button stays dead until the next start
    register_protocols();
    for (n, what) in [
        (entries, "registry entries"),
        (delete_roblox_shortcuts(), "shortcut(s)"),
        (delete_roblox_temp(), "temp file(s)"),
    ] {
        if n > 0 {
            done.push(format!("removed: {n} {what}."));
        }
    }
    done.push("uninstall finished.".to_string());
    done
}

fn roblox_appdata() -> Option<PathBuf> {
    dirs::data_local_dir().map(|d| d.join("Roblox"))
}

/// A killed process lets go of its files a moment later, so one refusal does
/// not mean the folder is stuck.
fn remove_dir_patiently(dir: &Path) -> std::io::Result<()> {
    let mut tries = 0;
    loop {
        match fs::remove_dir_all(dir) {
            Ok(()) => return Ok(()),
            Err(_) if !dir.exists() => return Ok(()),
            Err(e) if tries >= 10 => return Err(e),
            Err(_) => tries += 1,
        }
        std::thread::sleep(std::time::Duration::from_millis(300));
    }
}

/// Roblox's own names only. Plenty of unrelated tools have roblox somewhere in
/// theirs, and those are not ours to delete.
fn is_official_name(name: &str) -> bool {
    let n = name.trim().to_ascii_lowercase();
    n == "roblox" || n.starts_with("roblox player") || n.starts_with("roblox studio")
}

fn delete_roblox_registry() -> usize {
    use winreg::enums::*;
    let mut n = 0usize;
    let hkcu = winreg::RegKey::predef(HKEY_CURRENT_USER);
    if hkcu
        .delete_subkey_all("SOFTWARE\\ROBLOX Corporation")
        .is_ok()
    {
        n += 1;
    }
    if let Ok(classes) = hkcu.open_subkey_with_flags("SOFTWARE\\Classes", KEY_READ) {
        let names: Vec<String> = classes
            .enum_keys()
            .filter_map(|r| r.ok())
            .filter(|k| k.to_ascii_lowercase().starts_with("roblox"))
            .collect();
        for k in names {
            if hkcu
                .delete_subkey_all(format!("SOFTWARE\\Classes\\{k}"))
                .is_ok()
            {
                n += 1;
            }
        }
    }
    for hive in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
        let hk = winreg::RegKey::predef(hive);
        let path = "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall";
        if let Ok(un) = hk.open_subkey_with_flags(path, KEY_READ) {
            let subs: Vec<String> =
                un.enum_keys().filter_map(|r| r.ok()).collect();
            for s in subs {
                let disp = un
                    .open_subkey(&s)
                    .ok()
                    .and_then(|k| k.get_value::<String, _>("DisplayName").ok())
                    .unwrap_or_default();
                if is_official_name(&disp)
                    && hk.delete_subkey_all(format!("{path}\\{s}")).is_ok()
                {
                    n += 1;
                }
            }
        }
    }
    n
}

fn delete_roblox_shortcuts() -> usize {
    let mut n = 0usize;
    // the start menu nests, on the desktop only the top level is looked at,
    // folders there belong to the user
    let start_menu =
        dirs::data_dir().map(|p| p.join("Microsoft\\Windows\\Start Menu\\Programs"));
    let mut stack: Vec<(PathBuf, bool)> = Vec::new();
    stack.extend(dirs::desktop_dir().map(|d| (d, false)));
    stack.extend(start_menu.map(|d| (d, true)));
    while let Some((dir, nested)) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for p in entries.flatten().map(|e| e.path()) {
            if p.is_dir() {
                if nested {
                    stack.push((p, true));
                }
                continue;
            }
            let link = p.extension().is_some_and(|x| x.eq_ignore_ascii_case("lnk"));
            let ours = p
                .file_stem()
                .and_then(|s| s.to_str())
                .is_some_and(is_official_name);
            if link && ours && fs::remove_file(&p).is_ok() {
                n += 1;
            }
        }
    }
    n
}

fn delete_roblox_temp() -> usize {
    let tmp = std::env::temp_dir();
    let Ok(entries) = fs::read_dir(&tmp) else {
        return 0;
    };
    let mut n = 0usize;
    for e in entries.flatten() {
        if let Some(name) = e.file_name().to_str() {
            let lower = name.to_ascii_lowercase();
            if lower.starts_with("roblox") || lower.starts_with("cheesestrap-") {
                let p = e.path();
                let ok = if p.is_dir() {
                    fs::remove_dir_all(&p).is_ok()
                } else {
                    fs::remove_file(&p).is_ok()
                };
                if ok {
                    n += 1;
                }
            }
        }
    }
    n
}

pub fn edgewebview_dirs() -> Vec<PathBuf> {
    let mut out = Vec::new();
    for var in ["ProgramFiles(x86)", "ProgramW6432"] {
        if let Ok(pf) = std::env::var(var) {
            let dir = PathBuf::from(pf).join("Microsoft").join("EdgeWebView");
            if !out.contains(&dir) {
                out.push(dir);
            }
        }
    }
    out
}

/// Registry key edge update uses to advertise the webview2 runtime, without
/// the leading SOFTWARE so the 32 bit view can be spliced in front of it.
const WV2_CLIENT_KEY: &str =
    "Microsoft\\EdgeUpdate\\Clients\\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}";

/// Every place the runtime can register itself.
pub fn wv2_client_keys() -> Vec<(winreg::HKEY, String)> {
    use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
    vec![
        (HKEY_LOCAL_MACHINE, format!("SOFTWARE\\{WV2_CLIENT_KEY}")),
        // the x64 runtime drops itself in the 32 bit view, so the plain
        // SOFTWARE\\ path finds nothing on most machines
        (
            HKEY_LOCAL_MACHINE,
            format!("SOFTWARE\\WOW6432Node\\{WV2_CLIENT_KEY}"),
        ),
        (HKEY_CURRENT_USER, format!("SOFTWARE\\{WV2_CLIENT_KEY}")),
    ]
}

/// What state the webview2 runtime is in on this machine.
pub enum Webview2State {
    /// The runtime is there and the files behind it exist.
    Ok(String),
    /// Nothing registered, the player has never had webview2 on this box.
    Missing,
    /// Registered but the folder it points at is gone. Edge updates have done
    /// this: the files move to EdgeCore while the stale key stays behind, and
    /// roblox trusts the key, finds no runtime, and shows the install dialog.
    Broken {
        version: String,
        location: String,
    },
}

/// Whether a registered location really holds the runtime. The key names the
/// `Application` folder, the files sit one level down in a version folder.
pub fn wv2_files_exist(location: &str, version: &str) -> bool {
    const EXE: &str = "msedgewebview2.exe";
    if location.is_empty() {
        return false;
    }
    let dir = Path::new(location);
    dir.join(EXE).exists() || (!version.is_empty() && dir.join(version).join(EXE).exists())
}

/// Reads the runtime state. `HKLM` is checked through the 32 bit view too since
/// that is where a per machine install of the x64 runtime registers itself.
pub fn webview2_state() -> Webview2State {
    use winreg::RegKey;

    let mut found: Option<(String, String)> = None;
    for (hive, path) in wv2_client_keys() {
        let Ok(key) = RegKey::predef(hive).open_subkey(&path) else {
            continue;
        };
        let version = key.get_value::<String, _>("pv").unwrap_or_default();
        let location = key.get_value::<String, _>("location").unwrap_or_default();
        if version.is_empty() && location.is_empty() {
            continue;
        }
        // a key whose location actually holds the runtime wins outright
        if wv2_files_exist(&location, &version) {
            return Webview2State::Ok(version);
        }
        found = Some((version, location));
    }

    match found {
        Some((version, location)) => {
            // no key pointed at real files, but edgecore may still have them
            if let Some(p) = find_edgecore_runtime() {
                return Webview2State::Ok(p);
            }
            Webview2State::Broken {
                version,
                location,
            }
        }
        None => Webview2State::Missing,
    }
}

/// Newer edge builds stash the shared binaries under EdgeCore/<version>, which
/// is where the payload ended up on a box whose EdgeWebView folder got removed.
fn find_edgecore_runtime() -> Option<String> {
    for base in edgewebview_dirs() {
        let core = base
            .parent()
            .map(|p| p.join("EdgeCore"))
            .unwrap_or_else(|| base.clone());
        let Ok(entries) = fs::read_dir(core) else {
            continue;
        };
        for e in entries.flatten() {
            let exe = e.path().join("msedgewebview2.exe");
            if exe.exists() {
                return e.file_name().to_str().map(|s| s.to_string());
            }
        }
    }
    None
}

const WV2_BOOTSTRAP: &str = "https://go.microsoft.com/fwlink/p/?LinkId=2124703";

/// Downloads the evergreen webview2 runtime and installs it silently.
///
/// Returns the log lines it produced. The installer is signed by Microsoft and
/// this needs admin, which the app already elevates for.
pub fn install_webview2_runtime(tx: &Sender<WorkerMsg>) -> Result<Vec<String>, String> {
    tx.send(WorkerMsg::Log(
        "downloading the webview2 runtime installer...".to_string(),
    ))
    .ok();

    let tmp = std::env::temp_dir().join("cheesestrap-webview2-runtime.exe");
    let bytes = crate::net::client()
        .get(WV2_BOOTSTRAP)
        .send()
        .map_err(|e| format!("could not reach microsoft: {e}"))?
        .error_for_status()
        .map_err(|e| format!("download failed: {e}"))?
        .bytes()
        .map_err(|e| format!("download failed: {e}"))?;
    fs::write(&tmp, &bytes).map_err(|e| format!("could not write the installer: {e}"))?;

    tx.send(WorkerMsg::Log(format!(
        "running the installer ({} MB)...",
        bytes.len() / 1_048_576
    )))
    .ok();

    // --silent hides the UI, --system-level puts the runtime in for everyone
    let out = Command::new(&tmp)
        .args(["/silent", "/install"])
        .output()
        .map_err(|e| format!("could not start the installer: {e}"))?;
    let _ = fs::remove_file(&tmp);

    let log = String::from_utf8_lossy(&out.stdout).to_string();
    let mut lines: Vec<String> = log
        .lines()
        .map(|l| l.trim().to_string())
        .filter(|l| !l.is_empty())
        .collect();

    if !out.status.success() {
        lines.push(format!("installer exited with {}", out.status));
    }
    match webview2_state() {
        Webview2State::Ok(v) => {
            let msg = if v.is_empty() {
                "webview2 runtime installed.".to_string()
            } else {
                format!("webview2 runtime installed, version {v}.")
            };
            tx.send(WorkerMsg::Log(msg.clone())).ok();
            lines.push(msg);
            Ok(lines)
        }
        _ => {
            // the bootstrapper may have handed off to an msiexec that outlived
            // us, so say so instead of claiming a hard failure
            lines.push("installer finished, runtime still not detected yet.".to_string());
            Ok(lines)
        }
    }
}

/// Whether uninstall has anything to do, our own clients or the official ones.
pub fn anything_installed() -> bool {
    !installed_guids().is_empty() || roblox_appdata().is_some_and(|d| d.exists())
}

pub fn loader_dll_path(guid: &str) -> Option<PathBuf> {
    clients_dir().map(|d| d.join(guid).join("WebView2Loader.dll"))
}

/// Makes sure WebView2Loader.dll sits next to the player exe.
/// Repairs older installs that missed it.
pub fn ensure_loader_dll(guid: &str, tx: &Sender<WorkerMsg>) -> Result<(), String> {
    if loader_dll_path(guid).is_some_and(|p| p.exists()) {
        return Ok(());
    }
    let pkgs = fetch_manifest(guid)?;
    let Some(pkg) = pkgs.into_iter().find(|p| p.name == "WebView2.zip") else {
        return Ok(());
    };
    let _ = tx.send(WorkerMsg::Log("fetching webview2 loader...".to_string()));
    let dir = clients_dir().ok_or("no local app data")?.join(guid);
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let url = format!("{SETUP_CDN}/{guid}-{}", pkg.name);
    let tmp = std::env::temp_dir().join("cheesestrap-webview2dll.zip");
    crate::net::download_to(&url, &tmp, tx, 0, pkg.packed)?;
    let file = fs::File::open(&tmp).map_err(|e| e.to_string())?;
    let mut archive = zip::ZipArchive::new(file).map_err(|e| e.to_string())?;
    archive.extract(&dir).map_err(|e| e.to_string())?;
    let _ = fs::remove_file(&tmp);
    Ok(())
}

pub fn launch(guid: &str, extra_args: &str) -> Result<Child, String> {
    launch_with(guid, &["--app"], extra_args)
}

pub fn launch_with_url(guid: &str, url: &str) -> Result<Child, String> {
    launch_with(guid, &[url], "")
}

fn launch_with(guid: &str, base_args: &[&str], extra_args: &str) -> Result<Child, String> {
    let exe = player_exe(guid).ok_or("player exe not found")?;
    let mut cmd = Command::new(&exe);
    if let Some(dir) = exe.parent() {
        cmd.current_dir(dir);
    }
    for a in base_args {
        cmd.arg(a);
    }
    for a in extra_args.split_whitespace() {
        cmd.arg(a);
    }
    cmd.spawn().map_err(|e| e.to_string())
}

/// Registers roblox:// and roblox-player:// protocols to this exe,
/// so the website play button launches through us.
pub fn register_protocols() {
    use winreg::enums::*;
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let cmd = format!("\"{}\" -player \"%1\"", exe.to_string_lossy());
    let hkcu = winreg::RegKey::predef(HKEY_CURRENT_USER);
    for proto in ["roblox", "roblox-player"] {
        let base = format!("SOFTWARE\\Classes\\{proto}");
        let Ok((key, _)) = hkcu.create_subkey(&base) else {
            continue;
        };
        let _ = key.set_value("", &format!("URL:{proto} Protocol"));
        let _ = key.set_value("URL Protocol", &"");
        if let Ok((cmdkey, _)) = hkcu.create_subkey(format!("{base}\\shell\\open\\command"))
        {
            let cur: String = cmdkey.get_value("").unwrap_or_default();
            if cur != cmd {
                let _ = cmdkey.set_value("", &cmd);
            }
        }
    }
}

/// Extracts a roblox-player: or roblox: launch url from our args, if any.
pub fn protocol_url_from_args() -> Option<String> {
    std::env::args().skip(1).find(|a| is_launch_url(a))
}

fn is_launch_url(arg: &str) -> bool {
    arg.split_once(':').is_some_and(|(scheme, rest)| {
        !rest.is_empty()
            && (scheme.eq_ignore_ascii_case("roblox")
                || scheme.eq_ignore_ascii_case("roblox-player"))
    })
}

/// Quotes one argument the way windows programs parse their command line. The
/// url comes from a web page, it must not be able to break out into more args.
pub fn quote_arg(arg: &str) -> String {
    let mut out = String::from("\"");
    let mut slashes = 0;
    for c in arg.chars() {
        match c {
            '\\' => slashes += 1,
            '"' => {
                // double the run of backslashes, then escape the quote itself
                out.push_str(&"\\".repeat(slashes + 1));
                slashes = 0;
            }
            _ => slashes = 0,
        }
        out.push(c);
    }
    out.push_str(&"\\".repeat(slashes));
    out.push('"');
    out
}

pub fn open_folder() -> Result<(), String> {
    let dir = match latest_installed() {
        Some(g) => clients_dir()
            .map(|d| d.join(g))
            .filter(|p| p.exists())
            .or(clients_dir()),
        None => clients_dir(),
    };
    // explorer opens documents when the folder does not exist
    let dir = dir.filter(|d| d.exists()).ok_or("no roblox folder yet")?;
    Command::new("explorer")
        .arg(&dir)
        .spawn()
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_launch_urls_only() {
        assert!(is_launch_url("roblox-player:1+launchmode:play+gameinfo:abc"));
        assert!(is_launch_url("roblox://placeId=1818"));
        assert!(is_launch_url("Roblox-Player:1"));
        assert!(!is_launch_url("roblox:"));
        assert!(!is_launch_url("-player"));
        assert!(!is_launch_url("https://www.roblox.com"));
    }

    #[test]
    fn uninstall_leaves_other_tools_alone() {
        assert!(is_official_name("Roblox Player"));
        assert!(is_official_name("Roblox Studio for someone"));
        assert!(is_official_name("roblox"));
        assert!(!is_official_name("Roblox Account Manager"));
        assert!(!is_official_name("my roblox notes"));
    }

    #[test]
    fn quoting_cannot_be_escaped() {
        assert_eq!(quote_arg("roblox:a b"), r#""roblox:a b""#);
        assert_eq!(quote_arg(r#"a" -x"#), r#""a\" -x""#);
        assert_eq!(quote_arg(r#"a\"b"#), r#""a\\\"b""#);
        assert_eq!(quote_arg(r"a\"), r#""a\\""#);
        assert_eq!(quote_arg(r"a\b"), r#""a\b""#);
    }

    #[test]
    fn webview_files_are_found_in_the_version_folder() {
        let app = std::env::temp_dir().join(format!("cheesestrap-wv2-{}", std::process::id()));
        let loc = app.to_string_lossy().to_string();
        fs::create_dir_all(app.join("1.2.3.4")).unwrap();
        assert!(!wv2_files_exist(&loc, "1.2.3.4"));
        fs::write(app.join("1.2.3.4").join("msedgewebview2.exe"), "").unwrap();
        assert!(wv2_files_exist(&loc, "1.2.3.4"));
        assert!(!wv2_files_exist(&loc, ""));
        assert!(!wv2_files_exist("", "1.2.3.4"));
        fs::remove_dir_all(&app).unwrap();
    }
}

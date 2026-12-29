use std::fs;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::Sender;

use crate::app::WorkerMsg;
use crate::product::Product;

const VERSION_API: &str =
    "https://clientsettingscdn.roblox.com/v2/client-version";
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

pub fn installed_guids(product: Product) -> Vec<String> {
    let mut out = Vec::new();
    let Some(dir) = clients_dir() else {
        return out;
    };
    let Ok(entries) = fs::read_dir(dir) else {
        return out;
    };
    for e in entries.flatten() {
        if let Some(name) = e.file_name().to_str() {
            if name.starts_with("version-") && e.path().join(product.exe()).exists() {
                out.push(name.to_string());
            }
        }
    }
    out
}

/// The most recently installed client. Guids are hashes, so their order says
/// nothing about age and the folder time has to decide.
pub fn latest_installed(product: Product) -> Option<String> {
    let dir = clients_dir()?;
    installed_guids(product)
        .into_iter()
        .max_by_key(|g| fs::metadata(dir.join(g)).and_then(|m| m.modified()).ok())
}

/// AppSettings.xml is written last, so without it the download was cut short.
pub fn client_ok(product: Product, guid: &str) -> bool {
    clients_dir().is_some_and(|d| is_complete(product, &d.join(guid)))
}

fn is_complete(product: Product, dir: &Path) -> bool {
    dir.join(product.exe()).exists()
        && dir.join("content").exists()
        && dir.join("AppSettings.xml").exists()
}

pub fn fetch_latest_guid(product: Product) -> Result<String, String> {
    let res: serde_json::Value = crate::net::client()
        .get(format!("{VERSION_API}/{}", product.binary_type()))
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
        "RobloxApp.zip" | "RobloxStudio.zip" | "LibrariesQt5.zip" | "Libraries.zip" | "redist.zip" | "WebView2.zip" => "",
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
        // studio only from here on
        "content-studio_svg_textures.zip" => "content/studio_svg_textures",
        "content-qt_translations.zip" => "content/qt_translations",
        "content-api-docs.zip" => "content/api_docs",
        "extracontent-scripts.zip" => "ExtraContent/scripts",
        "studiocontent-models.zip" => "StudioContent/models",
        "studiocontent-textures.zip" => "StudioContent/textures",
        "BuiltInPlugins.zip" => "BuiltInPlugins",
        "BuiltInStandalonePlugins.zip" => "BuiltInStandalonePlugins",
        "ApplicationConfig.zip" => "ApplicationConfig",
        "Plugins.zip" => "Plugins",
        "Qml.zip" => "Qml",
        "StudioFonts.zip" => "StudioFonts",
        "RibbonConfig.zip" => "RibbonConfig",
        _ => return None,
    })
}

/// Where an installer goes before it runs as admin. Only admins can write to our
/// folder, in the temp folder any program could swap the file at the last moment.
pub fn installer_path(name: &str) -> Result<PathBuf, String> {
    let dir = clients_dir().ok_or("no app folder")?;
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir.join(name))
}

/// Deletes the builds `keep` has replaced, and what cut off installs left. They
/// are never used again and each one is several hundred megabytes. Only call it
/// with the clients folder locked.
fn delete_old_clients(clients: &Path, product: Product, keep: &str) -> usize {
    const TRASH: &str = "old-";
    let other = match product {
        Product::Player => Product::Studio,
        Product::Studio => Product::Player,
    };
    let Ok(entries) = fs::read_dir(clients) else {
        return 0;
    };
    let mut n = 0;
    for dir in entries.flatten().map(|e| e.path()).filter(|p| p.is_dir()) {
        let Some(name) = dir.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        let trash = if name.starts_with(TRASH) {
            dir.clone()
        } else if name.starts_with("version-") && name != keep && !is_complete(other, &dir) {
            // windows refuses this while something in there is running, so a
            // game that is still open keeps all of its files
            let trash = clients.join(format!("{TRASH}{name}"));
            if fs::rename(&dir, &trash).is_err() {
                continue;
            }
            trash
        } else {
            continue;
        };
        if fs::remove_dir_all(trash).is_ok() {
            n += 1;
        }
    }
    n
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
                        "another Cheesestrap is installing, waiting for it...".to_string(),
                    ));
                }
                std::thread::sleep(std::time::Duration::from_millis(500));
            }
            Err(e) => return Err(e.to_string()),
        }
    }
}

pub fn download_client(
    product: Product,
    guid: &str,
    tx: &Sender<WorkerMsg>,
) -> Result<(), String> {
    let _lock = lock_clients(tx)?;
    // whoever held the lock may have just installed this very version
    if client_ok(product, guid) {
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
    let clients = clients_dir().ok_or("no app folder")?;
    let dir = clients.join(guid);
    if dir.exists() {
        let _ = fs::remove_dir_all(&dir);
    }
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let res = download_all(guid, &pkgs, total, &dir, tx);
    if res.is_err() {
        let _ = fs::remove_dir_all(&dir);
    } else {
        let n = delete_old_clients(&clients, product, guid);
        if n > 0 {
            let _ = tx.send(WorkerMsg::Log(format!("deleted {n} old version(s).")));
        }
    }
    res
}

fn download_all(
    guid: &str,
    pkgs: &[Package],
    total: u64,
    dir: &Path,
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
        let mut tries = 1;
        while let Err(e) =
            crate::net::download_to(&url, &tmp, tx, base, total, pkg.packed)
        {
            // one hiccup should not throw away everything that is already there
            if tries == 3 {
                return Err(format!("{}: {e}", pkg.name));
            }
            tries += 1;
            let _ = tx.send(WorkerMsg::Log(format!("{} was cut off, trying again...", pkg.name)));
            std::thread::sleep(std::time::Duration::from_secs(2));
        }
        let file = fs::File::open(&tmp).map_err(|e| e.to_string())?;
        let mut archive = zip::ZipArchive::new(file).map_err(|e| e.to_string())?;
        match package_subdir(&pkg.name) {
            // new ones go to the top until they are in the list, but say so
            sub @ (Some("") | None) => {
                if sub.is_none() {
                    let _ = tx.send(WorkerMsg::Log(format!(
                        "{} is new, roblox may miss some files.",
                        pkg.name
                    )));
                }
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
    // it may hold unsaved work, so that one is never closed for the user
    if crate::spawn::is_any_running(Product::Studio.exe()) {
        return vec![
            "uninstall failed: roblox studio is open. save your work and close it first."
                .to_string(),
        ];
    }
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
        (webview_data_dir(), "roblox web data"),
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

/// The data folder every roblox we start gets for its web pages. Being outside
/// the client folder it also survives a roblox update.
fn webview_data_dir() -> Option<PathBuf> {
    dirs::data_local_dir().map(|d| d.join(crate::spawn::WEBVIEW_DATA))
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
    // the official entries read `Roblox Player for <user>`
    ["roblox", "roblox player", "roblox studio"]
        .iter()
        .any(|o| n.strip_prefix(o).is_some_and(|rest| rest.is_empty() || rest.starts_with(" for ")))
}

/// The same for link and file classes, `roblox-player` or `Roblox.Place`.
fn is_official_class(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    n.strip_prefix("roblox")
        .is_some_and(|rest| rest.is_empty() || rest.starts_with(['-', '.']))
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
            .filter(|k| is_official_class(k))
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
    // the class behind these went with the sweep above
    for ext in PLACE_TYPES {
        let path = format!("SOFTWARE\\Classes\\{ext}");
        let ours = hkcu
            .open_subkey(&path)
            .and_then(|k| k.get_value::<String, _>(""))
            .is_ok_and(|v| v == PLACE_CLASS);
        if ours && hkcu.delete_subkey_all(&path).is_ok() {
            n += 1;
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

    let setup = installer_path("webview2-runtime.exe")?;
    crate::net::download_to(WV2_BOOTSTRAP, &setup, tx, 0, 0, 0)?;
    tx.send(WorkerMsg::Log("running the installer...".to_string())).ok();

    let out = Command::new(&setup).args(["/silent", "/install"]).output();
    let _ = fs::remove_file(&setup);
    let out = out.map_err(|e| format!("could not start the installer: {e}"))?;

    let log = String::from_utf8_lossy(&out.stdout).to_string();
    let mut lines: Vec<String> = log
        .lines()
        .map(|l| l.trim().to_string())
        .filter(|l| !l.is_empty())
        .collect();

    if !out.status.success() {
        lines.push(format!("installer exited with {}", out.status));
    }
    if !matches!(webview2_state(), Webview2State::Ok(_)) {
        // the bootstrapper may have handed off to an msiexec that outlived us,
        // so say so instead of claiming a hard failure
        lines.push("installer finished, runtime still not detected yet.".to_string());
    }
    Ok(lines)
}

/// Whether uninstall has anything to do, our own clients or the official ones.
pub fn anything_installed() -> bool {
    !installed_guids(Product::Player).is_empty()
        || !installed_guids(Product::Studio).is_empty()
        || roblox_appdata().is_some_and(|d| d.exists())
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
    let dir = clients_dir().ok_or("no app folder")?.join(guid);
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let url = format!("{SETUP_CDN}/{guid}-{}", pkg.name);
    let tmp = std::env::temp_dir().join("cheesestrap-webview2dll.zip");
    crate::net::download_to(&url, &tmp, tx, 0, pkg.packed, pkg.packed)?;
    let file = fs::File::open(&tmp).map_err(|e| e.to_string())?;
    let mut archive = zip::ZipArchive::new(file).map_err(|e| e.to_string())?;
    archive.extract(&dir).map_err(|e| e.to_string())?;
    let _ = fs::remove_file(&tmp);
    Ok(())
}

/// Puts the graphics settings into a client, it reads them when it starts.
pub fn apply_graphics(guid: &str, graphics: &crate::flags::Graphics) -> Result<(), String> {
    graphics.apply(&clients_dir().ok_or("no app folder")?.join(guid))
}

/// Starts an installed client and returns its process id.
pub fn launch(product: Product, guid: &str, args: &[String]) -> Result<u32, String> {
    let exe = clients_dir()
        .ok_or("no app folder")?
        .join(guid)
        .join(product.exe());
    crate::spawn::start(&exe, args)
}

const PLACE_CLASS: &str = "Roblox.Place";
const PLACE_TYPES: [&str; 2] = [".rbxl", ".rbxlx"];

/// Points the website play button at us, and studio links and place files too
/// once our own studio is there. Before that they belong to whoever has them.
pub fn register_protocols() {
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let exe = exe.to_string_lossy();
    for proto in ["roblox", "roblox-player"] {
        register_class(proto, &format!("URL:{proto} Protocol"), &exe, "-player");
    }
    if installed_guids(Product::Studio).is_empty() {
        return;
    }
    for proto in ["roblox-studio", "roblox-studio-auth"] {
        register_class(proto, &format!("URL:{proto} Protocol"), &exe, "-studio");
    }
    register_class(PLACE_CLASS, "Roblox Place", &exe, "-studio");
    let hkcu = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER);
    for ext in PLACE_TYPES {
        if let Ok((key, _)) = hkcu.create_subkey(format!("SOFTWARE\\Classes\\{ext}")) {
            set_if_new(&key, "", PLACE_CLASS);
        }
    }
}

fn register_class(name: &str, title: &str, exe: &str, flag: &str) {
    let hkcu = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER);
    let base = format!("SOFTWARE\\Classes\\{name}");
    if let Ok((key, _)) = hkcu.create_subkey(&base) {
        set_if_new(&key, "", title);
        if title.starts_with("URL:") {
            set_if_new(&key, "URL Protocol", "");
        }
    }
    if let Ok((key, _)) = hkcu.create_subkey(format!("{base}\\DefaultIcon")) {
        set_if_new(&key, "", &format!("{exe},0"));
    }
    if let Ok((key, _)) = hkcu.create_subkey(format!("{base}\\shell\\open\\command")) {
        set_if_new(&key, "", &format!("\"{exe}\" {flag} \"%1\""));
    }
}

fn set_if_new(key: &winreg::RegKey, name: &str, value: &str) {
    if key.get_value::<String, _>(name).ok().as_deref() != Some(value) {
        let _ = key.set_value(name, &value);
    }
}

pub fn open_folder(product: Product) -> Result<(), String> {
    let dir = match latest_installed(product) {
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
    fn uninstall_leaves_other_tools_alone() {
        assert!(is_official_name("Roblox Player"));
        assert!(is_official_name("Roblox Studio for someone"));
        assert!(!is_official_name("Roblox Studio Mod Manager"));
        assert!(!is_official_name("Roblox Player Tools"));
        for ours in ["roblox", "roblox-player", "Roblox.Place"] {
            assert!(is_official_class(ours));
        }
        assert!(!is_official_class("RobloxAccountManager"));
        assert!(is_official_name("roblox"));
        assert!(!is_official_name("Roblox Account Manager"));
        assert!(!is_official_name("my roblox notes"));
    }

    #[test]
    fn only_replaced_clients_are_deleted() {
        let root = std::env::temp_dir().join(format!("cheesestrap-old-{}", std::process::id()));
        let client = |name: &str, product: Product, whole: bool| {
            let dir = root.join(name);
            fs::create_dir_all(dir.join("content")).unwrap();
            fs::write(dir.join(product.exe()), "").unwrap();
            if whole {
                fs::write(dir.join("AppSettings.xml"), "").unwrap();
            }
        };
        client("version-new", Product::Player, true);
        client("version-old", Product::Player, true);
        client("version-busy", Product::Player, true);
        client("version-studio", Product::Studio, true);
        client("version-half", Product::Studio, false);
        client("old-version-x", Product::Player, true);
        client("something else", Product::Player, true);
        fs::write(root.join("install.lock"), "").unwrap();
        // what a running game does to its files
        let busy = root.join("version-busy").join(Product::Player.exe());
        let held = fs::OpenOptions::new().read(true).share_mode(1).open(&busy).unwrap();

        assert_eq!(delete_old_clients(&root, Product::Player, "version-new"), 3);
        let mut left: Vec<String> = fs::read_dir(&root)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        left.sort();
        assert_eq!(
            left,
            ["install.lock", "something else", "version-busy", "version-new", "version-studio"]
        );
        assert!(root.join("version-busy").join("AppSettings.xml").exists());
        drop(held);
        fs::remove_dir_all(&root).unwrap();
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

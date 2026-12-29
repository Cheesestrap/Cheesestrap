//! The app menu entry and the play button on the roblox website.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Name of the desktop entry, and what the window calls itself.
pub const ID: &str = "io.github.cheesestrap.Cheesestrap";

const SCHEMES: [&str; 2] = ["roblox-player", "roblox"];

/// The link the browser started us with.
pub fn link_from_args() -> Option<String> {
    std::env::args().nth(1).filter(|a| is_link(a))
}

fn is_link(arg: &str) -> bool {
    arg.split_once(':')
        .is_some_and(|(scheme, _)| SCHEMES.contains(&scheme.to_ascii_lowercase().as_str()))
}

fn data_dir() -> Result<PathBuf, String> {
    dirs::data_dir().ok_or_else(|| "no home folder.".to_string())
}

fn entry_path() -> Result<PathBuf, String> {
    Ok(data_dir()?.join("applications").join(format!("{ID}.desktop")))
}

/// Quotes a path for an `Exec` line.
fn exec_path(path: &Path) -> Result<String, String> {
    let path = path.to_str().ok_or("the path of Cheesestrap is not plain text.")?;
    if path.contains(['\n', '\r']) {
        return Err("the path of Cheesestrap has a line break in it.".into());
    }
    let mut out = String::from("\"");
    for c in path.chars() {
        match c {
            // once for the quotes and once more for the file itself
            '"' | '`' | '$' => out.push_str("\\\\"),
            '\\' => out.push_str("\\\\\\"),
            '%' => out.push('%'),
            _ => {}
        }
        out.push(c);
    }
    out.push('"');
    Ok(out)
}

fn entry(exe: &Path) -> Result<String, String> {
    Ok(format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Name=Cheesestrap\n\
         Comment=Play Roblox\n\
         Exec={} %u\n\
         Icon={ID}\n\
         StartupWMClass={ID}\n\
         Categories=Game;\n\
         Terminal=false\n\
         MimeType={};\n",
        exec_path(exe)?,
        SCHEMES.map(|s| format!("x-scheme-handler/{s}")).join(";"),
    ))
}

/// Whether roblox links open this very program.
pub fn registered() -> bool {
    let current = entry_path().ok().and_then(|p| fs::read_to_string(p).ok());
    current.is_some() && current == our_exe().and_then(|e| entry(&e)).ok()
}

/// An appimage runs from a folder that is gone afterwards, the file itself is
/// what has to be started again.
fn our_exe() -> Result<PathBuf, String> {
    match std::env::var_os("APPIMAGE") {
        Some(p) => Ok(p.into()),
        None => std::env::current_exe().map_err(|e| e.to_string()),
    }
}

pub fn register() -> Result<(), String> {
    let text = entry(&our_exe()?)?;
    let path = entry_path()?;
    let write = |path: &Path, bytes: &[u8]| {
        fs::create_dir_all(path.parent().expect("has a folder"))
            .and_then(|()| fs::write(path, bytes))
            .map_err(|e| format!("{}: {e}", path.display()))
    };
    let icon = data_dir()?.join(format!("icons/hicolor/256x256/apps/{ID}.png"));
    write(&icon, include_bytes!("../assets/icon.png"))?;
    write(&path, text.as_bytes())?;
    for scheme in SCHEMES {
        run("xdg-mime", &["default", &format!("{ID}.desktop"), &format!("x-scheme-handler/{scheme}")])?;
    }
    refresh();
    Ok(())
}

pub fn unregister() -> Result<(), String> {
    fs::remove_file(entry_path()?).map_err(|e| e.to_string())?;
    refresh();
    Ok(())
}

/// Not every desktop has or needs this, so it may fail.
fn refresh() {
    if let Ok(dir) = data_dir() {
        let _ = run("update-desktop-database", &[&dir.join("applications").to_string_lossy()]);
    }
}

fn run(program: &str, args: &[&str]) -> Result<(), String> {
    let status = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|e| format!("{program}: {e}"))?;
    status.success().then_some(()).ok_or(format!("{program} failed."))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_roblox_links_are_taken() {
        assert!(is_link("roblox-player:1+launchmode:play"));
        assert!(is_link("roblox://placeId=1818"));
        assert!(is_link("ROBLOX://placeId=1818"));
        for bad in ["--graphics", "https://roblox.com", "roblox", "/tmp/roblox:x", ""] {
            assert!(!is_link(bad), "{bad}");
        }
    }

    #[test]
    fn odd_paths_are_quoted() {
        let quoted = |p: &str| exec_path(Path::new(p)).unwrap();
        assert_eq!(quoted("/opt/my games/cheese"), "\"/opt/my games/cheese\"");
        assert_eq!(quoted("/a$b"), "\"/a\\\\$b\"");
        assert_eq!(quoted("/50%"), "\"/50%%\"");
        assert!(exec_path(Path::new("/a\nExec=evil")).is_err());
    }

    /// Changes what the desktop opens links with, so only the build server asks
    /// for it.
    #[test]
    #[ignore]
    fn links_can_be_taken_and_given_back() {
        assert!(!registered());
        register().unwrap();
        assert!(registered());
        run("desktop-file-validate", &[&entry_path().unwrap().to_string_lossy()]).unwrap();
        for scheme in SCHEMES {
            let out = Command::new("xdg-mime")
                .args(["query", "default", &format!("x-scheme-handler/{scheme}")])
                .output()
                .unwrap();
            assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), format!("{ID}.desktop"));
        }
        unregister().unwrap();
        assert!(!registered());
    }
}

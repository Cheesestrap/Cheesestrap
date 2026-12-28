//! Starting roblox the way it expects to be started: as the plain user.
//!
//! We run elevated to write our own folder. Roblox has no business with those
//! rights, studio even loses drag and drop from explorer with them.

use std::ffi::c_void;
use std::path::Path;
use std::process::Command;

use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
use windows_sys::Win32::Security::{
    DuplicateTokenEx, GetTokenInformation, SecurityImpersonation, TokenElevation, TokenPrimary,
    TOKEN_ADJUST_DEFAULT, TOKEN_ADJUST_SESSIONID, TOKEN_ASSIGN_PRIMARY, TOKEN_DUPLICATE,
    TOKEN_ELEVATION, TOKEN_QUERY,
};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::Environment::{CreateEnvironmentBlock, DestroyEnvironmentBlock};
use windows_sys::Win32::System::Threading::{
    CreateProcessWithTokenW, GetCurrentProcess, OpenProcess, OpenProcessToken,
    CREATE_UNICODE_ENVIRONMENT, PROCESS_INFORMATION, PROCESS_QUERY_LIMITED_INFORMATION,
    STARTUPINFOW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetShellWindow, GetWindowThreadProcessId};

/// Where webview2 keeps its data, below the local appdata folder. Its default is
/// next to the exe, and nobody may write there under program files.
pub const WEBVIEW_DATA: &str = "Cheesestrap\\WebView2";
const WEBVIEW_VAR: &str = "WEBVIEW2_USER_DATA_FOLDER";

/// Closes the handle on the way out, whichever way that is.
struct Owned(HANDLE);

impl Drop for Owned {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}

pub fn is_elevated() -> bool {
    unsafe {
        let mut token: HANDLE = std::ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return false;
        }
        let token = Owned(token);
        let mut elevation: TOKEN_ELEVATION = std::mem::zeroed();
        let mut size = 0u32;
        let ok = GetTokenInformation(
            token.0,
            TokenElevation,
            &mut elevation as *mut _ as *mut c_void,
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut size,
        );
        ok != 0 && elevation.TokenIsElevated != 0
    }
}

/// Starts `exe` without our admin rights and returns its process id.
///
/// Only the id, never a handle: the roblox anti cheat objects to somebody
/// holding one on the game for longer than a moment.
pub fn start(exe: &Path, args: &[String]) -> Result<u32, String> {
    if is_elevated() {
        if let Some(pid) = start_as_shell_user(exe, args) {
            return Ok(pid);
        }
        // no explorer to borrow from, better with too many rights than not at all
    }
    let mut cmd = Command::new(exe);
    cmd.args(args);
    if let Some(dir) = exe.parent() {
        cmd.current_dir(dir);
    }
    if let Some(dir) = dirs::data_local_dir() {
        cmd.env(WEBVIEW_VAR, dir.join(WEBVIEW_DATA));
    }
    cmd.spawn().map(|c| c.id()).map_err(|e| e.to_string())
}

/// Borrows the token of explorer, which always runs as the signed in user.
fn start_as_shell_user(exe: &Path, args: &[String]) -> Option<u32> {
    unsafe {
        let mut shell_pid = 0u32;
        GetWindowThreadProcessId(GetShellWindow(), &mut shell_pid);
        if shell_pid == 0 {
            return None;
        }
        let shell = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, shell_pid);
        if shell.is_null() {
            return None;
        }
        let shell = Owned(shell);
        let mut token: HANDLE = std::ptr::null_mut();
        if OpenProcessToken(shell.0, TOKEN_DUPLICATE, &mut token) == 0 {
            return None;
        }
        let token = Owned(token);
        let mut primary: HANDLE = std::ptr::null_mut();
        if DuplicateTokenEx(
            token.0,
            TOKEN_QUERY
                | TOKEN_DUPLICATE
                | TOKEN_ASSIGN_PRIMARY
                | TOKEN_ADJUST_DEFAULT
                | TOKEN_ADJUST_SESSIONID,
            std::ptr::null(),
            SecurityImpersonation,
            TokenPrimary,
            &mut primary,
        ) == 0
        {
            return None;
        }
        let primary = Owned(primary);

        // the environment of that user, ours can belong to another admin account
        let mut block: *mut c_void = std::ptr::null_mut();
        if CreateEnvironmentBlock(&mut block, primary.0, 0) == 0 {
            return None;
        }
        let env = with_webview_folder(&read_block(block as *const u16));
        DestroyEnvironmentBlock(block);

        let exe_w = wide(&exe.to_string_lossy());
        let mut line = wide(&command_line(exe, args));
        let dir = exe.parent().map(|d| wide(&d.to_string_lossy()))?;
        let mut startup: STARTUPINFOW = std::mem::zeroed();
        startup.cb = std::mem::size_of::<STARTUPINFOW>() as u32;
        let mut info: PROCESS_INFORMATION = std::mem::zeroed();
        if CreateProcessWithTokenW(
            primary.0,
            0,
            exe_w.as_ptr(),
            line.as_mut_ptr(),
            CREATE_UNICODE_ENVIRONMENT,
            env.as_ptr() as *const c_void,
            dir.as_ptr(),
            &startup,
            &mut info,
        ) == 0
        {
            return None;
        }
        CloseHandle(info.hThread);
        CloseHandle(info.hProcess);
        Some(info.dwProcessId)
    }
}

/// Splits an environment block, null terminated strings up to an empty one.
unsafe fn read_block(mut at: *const u16) -> Vec<String> {
    let mut out = Vec::new();
    loop {
        let mut len = 0;
        while *at.add(len) != 0 {
            len += 1;
        }
        if len == 0 {
            return out;
        }
        out.push(String::from_utf16_lossy(std::slice::from_raw_parts(at, len)));
        at = at.add(len + 1);
    }
}

/// Adds the webview folder and packs everything back into a block.
fn with_webview_folder(vars: &[String]) -> Vec<u16> {
    let key = |v: &str| {
        // hidden ones like `=C:=C:\` start with the separator
        let end = v.char_indices().skip(1).find(|(_, c)| *c == '=');
        v[..end.map_or(v.len(), |(i, _)| i)].to_uppercase()
    };
    let mut vars: Vec<String> = vars.iter().filter(|v| key(v) != WEBVIEW_VAR).cloned().collect();
    let local = vars
        .iter()
        .find(|v| key(v) == "LOCALAPPDATA")
        .map(|v| v["LOCALAPPDATA=".len()..].to_string());
    if let Some(local) = local {
        vars.push(format!("{WEBVIEW_VAR}={local}\\{WEBVIEW_DATA}"));
    }
    // windows wants a block sorted by name
    vars.sort_by_key(|v| key(v));
    let mut block: Vec<u16> = vars.iter().flat_map(|v| wide(v)).collect();
    block.push(0);
    block
}

fn command_line(exe: &Path, args: &[String]) -> String {
    let mut line = quote_arg(&exe.to_string_lossy());
    for a in args {
        line.push(' ');
        line.push_str(&quote_arg(a));
    }
    line
}

pub fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

/// Looks a process up by id and name in a snapshot, without opening it.
pub fn is_running(pid: u32, exe: &str) -> bool {
    // cannot tell, and a wrong "gone" would do more harm
    find_process(|id, name| id == pid && name.eq_ignore_ascii_case(exe)).unwrap_or(true)
}

/// Whether any process goes by that name.
pub fn is_any_running(exe: &str) -> bool {
    find_process(|_, name| name.eq_ignore_ascii_case(exe)).unwrap_or(false)
}

/// `None` when windows does not hand out the list.
fn find_process(wanted: impl Fn(u32, &str) -> bool) -> Option<bool> {
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap.is_null() || snap as isize == -1 {
            return None;
        }
        let snap = Owned(snap);
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut more = Process32FirstW(snap.0, &mut entry);
        while more != 0 {
            let end = entry.szExeFile.iter().position(|c| *c == 0).unwrap_or(0);
            if wanted(entry.th32ProcessID, &String::from_utf16_lossy(&entry.szExeFile[..end])) {
                return Some(true);
            }
            more = Process32NextW(snap.0, &mut entry);
        }
        Some(false)
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quoting_cannot_be_escaped() {
        assert_eq!(quote_arg("roblox:a b"), r#""roblox:a b""#);
        assert_eq!(quote_arg(r#"a" -x"#), r#""a\" -x""#);
        assert_eq!(quote_arg(r#"a\"b"#), r#""a\\\"b""#);
        assert_eq!(quote_arg(r"a\"), r#""a\\""#);
        assert_eq!(quote_arg(r"a\b"), r#""a\b""#);
    }

    #[test]
    fn the_webview_folder_lands_in_the_environment() {
        let vars = ["=C:=C:\\x", "Path=C:\\w", "LOCALAPPDATA=C:\\U\\L", "ALLUSERS=a"];
        let block = with_webview_folder(&vars.map(String::from));
        assert_eq!(block[block.len() - 2..], [0, 0]);
        let back = unsafe { read_block(block.as_ptr()) };
        assert_eq!(
            back,
            [
                "=C:=C:\\x",
                "ALLUSERS=a",
                "LOCALAPPDATA=C:\\U\\L",
                "Path=C:\\w",
                "WEBVIEW2_USER_DATA_FOLDER=C:\\U\\L\\Cheesestrap\\WebView2",
            ]
        );
    }

    #[test]
    fn processes_are_found_by_id_and_name() {
        let me = std::env::current_exe().unwrap();
        let name = me.file_name().unwrap().to_str().unwrap();
        assert!(is_running(std::process::id(), name));
        assert!(!is_running(std::process::id(), "RobloxPlayerBeta.exe"));
        assert!(is_any_running(&name.to_uppercase()));
        assert!(!is_any_running("no such program.exe"));
    }
}

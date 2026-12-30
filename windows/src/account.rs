//! Reading the roblox login cookie, only when the user said so.
//!
//! Roblox keeps `.ROBLOSECURITY` in `%LOCALAPPDATA%\Roblox\LocalStorage\
//! RobloxCookies.dat`, encrypted with the windows data protection api for the
//! current user. The cookie is decrypted in memory, checked against roblox,
//! and never written anywhere or sent anywhere but roblox.com. Turning the
//! setting off means this file is not even opened.

use std::path::PathBuf;

/// Where roblox keeps its encrypted cookies.
fn cookies_path() -> Option<PathBuf> {
    dirs::data_local_dir().map(|d| d.join("Roblox").join("LocalStorage").join("RobloxCookies.dat"))
}

/// The cookie, or why it could not be read. Reasons never carry cookie data.
pub fn load_cookie() -> Result<String, String> {
    let path = cookies_path().ok_or("no local appdata folder")?;
    let text = std::fs::read_to_string(&path)
        .map_err(|_| "no roblox cookie file found".to_string())?;
    let v: serde_json::Value =
        serde_json::from_str(&text).map_err(|_| "roblox cookie file is unreadable".to_string())?;
    if v["Version"].as_str() != Some("1") {
        return Err("unknown roblox cookie version".to_string());
    }
    let encoded = v["Cookies"].as_str().ok_or("roblox cookie file is empty")?;
    let encrypted = base64_decode(encoded).ok_or("roblox cookie file is corrupt")?;
    let plain = unprotect(&encrypted).ok_or("could not decrypt the roblox cookie")?;
    let text = String::from_utf8_lossy(&plain);
    extract_cookie(&text).ok_or("no login cookie in the roblox cookie file".to_string())
}

/// Checks a cookie against roblox the way roblox itself would. A rejected
/// cookie is just a cookie, not an error worth stopping a launch for.
pub fn validate(cookie: &str) -> bool {
    // only ever roblox.com, so the cookie cannot be aimed at anybody else
    const URL: &str = "https://users.roblox.com/v1/users/authenticated";
    if !is_roblox_url(URL) {
        return false;
    }
    let res = crate::net::client()
        .get(URL)
        .header("Cookie", format!(".ROBLOSECURITY={cookie}"))
        .timeout(std::time::Duration::from_secs(8))
        .send();
    let Ok(res) = res else { return false };
    if !res.status().is_success() {
        return false;
    }
    res.json::<serde_json::Value>()
        .map(|v| v["id"].as_u64().is_some_and(|id| id != 0))
        .unwrap_or(false)
}

fn is_roblox_url(url: &str) -> bool {
    let host = url
        .strip_prefix("https://")
        .and_then(|rest| rest.split('/').next())
        .unwrap_or("");
    host == "roblox.com" || host.ends_with(".roblox.com")
}

/// The value after the cookie name in roblox's own cookie text. The name is
/// preceded by a tab and the value runs to the next tab, semicolon or line.
fn extract_cookie(text: &str) -> Option<String> {
    let at = text.find("\t.ROBLOSECURITY\t")? + "\t.ROBLOSECURITY\t".len();
    let rest = &text[at..];
    let end = rest
        .find(|c: char| c == '\t' || c == ';' || c == '\r' || c == '\n' || c.is_whitespace())
        .unwrap_or(rest.len());
    let value = &rest[..end];
    // a cookie with separators or spaces in it is not a cookie we dare send
    if value.is_empty()
        || value
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || c == ';')
    {
        return None;
    }
    Some(value.to_string())
}

fn base64_decode(text: &str) -> Option<Vec<u8>> {
    fn val(c: u8) -> Option<u32> {
        match c {
            b'A'..=b'Z' => Some((c - b'A') as u32),
            b'a'..=b'z' => Some((c - b'a' + 26) as u32),
            b'0'..=b'9' => Some((c - b'0' + 52) as u32),
            b'+' => Some(62),
            b'/' => Some(63),
            b'=' => Some(0),
            _ => None,
        }
    }
    let bytes: Vec<u8> = text.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    if bytes.len() % 4 != 0 {
        return None;
    }
    let mut out = Vec::with_capacity(bytes.len() / 4 * 3);
    for chunk in bytes.chunks(4) {
        let mut n: u32 = 0;
        let mut pad = 0;
        for &c in chunk {
            if c == b'=' {
                pad += 1;
            }
            n = (n << 6) | val(c)?;
        }
        out.push((n >> 16) as u8);
        if pad < 2 {
            out.push((n >> 8) as u8);
        }
        if pad < 1 {
            out.push(n as u8);
        }
    }
    Some(out)
}

/// DPAPI, current user scope: only the windows user roblox logged in as can
/// decrypt this, and only on this machine.
#[cfg(windows)]
fn unprotect(data: &[u8]) -> Option<Vec<u8>> {
    use std::ptr;
    use windows_sys::Win32::Security::Cryptography::{CRYPT_INTEGER_BLOB, CryptUnprotectData};

    // windows-sys does not bind LocalFree, which is what frees the output.
    extern "system" {
        fn LocalFree(mheld: *mut std::ffi::c_void) -> *mut std::ffi::c_void;
    }

    let mut input = CRYPT_INTEGER_BLOB {
        cbData: data.len() as u32,
        pbData: data.as_ptr() as *mut u8,
    };
    let mut output: CRYPT_INTEGER_BLOB = unsafe { std::mem::zeroed() };
    // 0x1 is CRYPTPROTECT_UI_FORBIDDEN: fail instead of prompting.
    let ok = unsafe {
        CryptUnprotectData(
            &mut input,
            ptr::null_mut(),
            ptr::null(),
            ptr::null(),
            ptr::null(),
            0x1,
            &mut output,
        )
    };
    if ok == 0 {
        return None;
    }
    let plain = unsafe { std::slice::from_raw_parts(output.pbData, output.cbData as usize) }.to_vec();
    unsafe {
        let _ = LocalFree(output.pbData as *mut std::ffi::c_void);
    }
    Some(plain)
}

#[cfg(not(windows))]
fn unprotect(_data: &[u8]) -> Option<Vec<u8>> {
    None
}

/// Loads and checks the cookie, saying what happened without ever saying it.
pub fn load_validated(log: &dyn Fn(String)) -> Option<String> {
    match load_cookie() {
        Ok(cookie) => {
            if validate(&cookie) {
                log("account access: roblox login accepted, kept in memory only.".to_string());
                Some(cookie)
            } else {
                log("account access: roblox login cookie was rejected, carrying on without it.".to_string());
                None
            }
        }
        Err(e) => {
            log(format!("account access: {e}, carrying on without it."));
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_round_trips() {
        assert_eq!(base64_decode("aGVsbG8=").unwrap(), b"hello");
        assert_eq!(base64_decode("aGVsbG8"), None);
        assert_eq!(base64_decode("QQ==").unwrap(), b"A");
        assert_eq!(base64_decode("QUI=").unwrap(), b"AB");
        assert_eq!(base64_decode("***"), None);
    }

    #[test]
    fn the_cookie_is_found_in_cookie_text() {
        let text = ".roblox.com\tTRUE\t/\tTRUE\t0\tother\tnope\n\
                    .roblox.com\tTRUE\t/\tTRUE\t0\t.ROBLOSECURITY\tABC123|def\tmore\n";
        assert_eq!(extract_cookie(text).as_deref(), Some("ABC123|def"));
        assert_eq!(extract_cookie("nothing here"), None);
        assert_eq!(extract_cookie("\t.ROBLOSECURITY\t"), None);
        assert_eq!(extract_cookie("\t.ROBLOSECURITY\tbad;cookie\n").as_deref(), Some("bad"));
    }

    #[test]
    fn only_roblox_hosts_may_receive_the_cookie() {
        assert!(is_roblox_url("https://users.roblox.com/v1/users/authenticated"));
        assert!(is_roblox_url("https://roblox.com/games/1"));
        assert!(!is_roblox_url("https://roblox.com.evil.example/games"));
        assert!(!is_roblox_url("http://users.roblox.com/v1/users/authenticated"));
        assert!(!is_roblox_url("https://rovalra.com/v1/servers"));
    }
}

//! Finds the newest roblox for this phone and where to download it.
//!
//! Roblox itself tells whether an installed version is still good enough, but
//! not which one is the newest or where to get it.
//! APKPure's app has a service that knows the newest one within a day or so,
//! mocktail asks it the same way. Aptoide is there for when that one is down,
//! it is usually some weeks behind. Whatever a store claims, `Installer.java`
//! only installs what roblox signed.

use serde_json::Value;

/// Knows only versions that were really out, it is fine with all others.
const ROBLOX: &str =
    "https://clientsettings.roblox.com/v1/mobile-client-version?appVersion=AppAndroidV";
const APKPURE: &str =
    "https://api.pureapk.com/m/v3/cms/app_version?hl=en-US&package_name=com.roblox.client";
/// Without these it does not answer, the processor comes after them. With
/// more than one it stops caring and gives everybody the file for arm64.
const APKPURE_HEADERS: &str = "x-cv: 3172501\nx-sv: 29\nx-gp: 1\nx-abis: ";
const APTOIDE: &str =
    "https://ws75.aptoide.com/api/7/app/getVersions?package_name=com.roblox.client&limit=40";
/// The list has no address to download from, only this one does.
const APTOIDE_APP: &str = "https://ws75.aptoide.com/api/7/app/getMeta?app_id=";

/// Status and content of a page, every char is one byte of it.
pub type Answer = Result<(u16, String), String>;

#[derive(Clone, PartialEq, Debug)]
pub struct Offer {
    pub version: String,
    pub url: String,
    pub size: u64,
    pub store: &'static str,
}

impl Offer {
    /// Whether it is worth installing over the one that is there.
    pub fn helps(&self, installed: Option<&str>) -> bool {
        installed.is_none_or(|have| newer(&self.version, have))
    }
}

/// What roblox thinks of the installed version.
#[derive(serde::Deserialize, Clone, Copy, PartialEq, Debug)]
pub enum Verdict {
    #[serde(rename = "None")]
    Fine,
    /// there is a newer one, but this one still works
    Recommended,
    /// too old to play with
    Required,
}

/// `None` when it did not answer.
pub fn ask_roblox(get: impl Fn(&str, &str) -> Answer, installed: &str) -> Option<Verdict> {
    let (200, text) = get(&format!("{ROBLOX}{installed}"), "").ok()? else { return None };
    let answer: Value = serde_json::from_str(&text).ok()?;
    serde_json::from_value(answer["data"]["UpgradeAction"].clone()).ok()
}

/// `get` loads an address with some headers, `abi` is the best the phone can run.
pub fn look(get: impl Fn(&str, &str) -> Answer, abi: &str) -> Result<Offer, String> {
    let ok = |answer: Answer| match answer {
        Ok((200, text)) => Ok(text),
        Ok((status, _)) => Err(format!("the store answered {status}")),
        Err(e) => Err(e),
    };
    let nothing = || "the store has no roblox".to_string();
    let apkpure = ok(get(APKPURE, &format!("{APKPURE_HEADERS}{abi}"))).and_then(|text| {
        let bytes: Vec<u8> = text.chars().map(|c| c as u8).collect();
        best_on_apkpure(&bytes).ok_or_else(nothing)
    });
    let offer = apkpure.or_else(|why| {
        let list = ok(get(APTOIDE, "")).map_err(|_| why)?;
        let id = best_on_aptoide(&list).ok_or_else(nothing)?;
        aptoide_offer(&ok(get(&format!("{APTOIDE_APP}{id}"), ""))?).ok_or_else(nothing)
    });
    offer.map(|mut offer| {
        // only for builds that try this out
        if let Some(pretend) = option_env!("CHEESE_NEWEST") {
            offer.version = pretend.into();
        }
        offer
    })
}

/// One field of a protobuf message: its number and the number or bytes in it.
type Field<'a> = (u64, u64, &'a [u8]);

fn varint(from: &mut &[u8]) -> Option<u64> {
    let mut value = 0;
    for shift in (0..64).step_by(7) {
        let (&byte, rest) = from.split_first()?;
        *from = rest;
        value |= u64::from(byte & 127) << shift;
        if byte < 128 {
            return Some(value);
        }
    }
    None
}

fn fields(mut from: &[u8]) -> Option<Vec<Field<'_>>> {
    let mut all = Vec::new();
    while !from.is_empty() {
        let tag = varint(&mut from)?;
        let (mut value, mut size) = (0, 0);
        match tag & 7 {
            0 => value = varint(&mut from)?,
            1 => size = 8,
            2 => size = usize::try_from(varint(&mut from)?).ok()?,
            5 => size = 4,
            _ => return None,
        }
        let (bytes, rest) = from.split_at_checked(size)?;
        from = rest;
        all.push((tag >> 3, value, bytes));
    }
    Some(all)
}

fn find<'a>(message: &[Field<'a>], number: u64) -> Option<Field<'a>> {
    message.iter().find(|f| f.0 == number).copied()
}

/// The newest one, the first of them if there are several: that one is made
/// for the processor we asked for.
fn best_on_apkpure(answer: &[u8]) -> Option<Offer> {
    let mut all = Vec::new();
    apkpure_offers(answer, 0, &mut all);
    all.into_iter().rev().max_by_key(|offer| parts(&offer.version))
}

/// Nobody documents where in the answer the versions are, but each looks the
/// same: 4 is the app, 6 its version and 24 the file, there 4 is the size and
/// 9 the address.
fn apkpure_offers(message: &[u8], depth: u8, all: &mut Vec<Offer>) {
    let Some(message) = fields(message).filter(|_| depth < 12) else { return };
    let text = |field: Option<Field>| Some(std::str::from_utf8(field?.2).ok()?.to_string());
    if text(find(&message, 4)).as_deref() == Some("com.roblox.client") {
        let file = find(&message, 24).and_then(|f| fields(f.2)).unwrap_or_default();
        let version = text(find(&message, 6)).filter(|v| real(v).is_some());
        let url = text(find(&file, 9)).filter(|u| u.starts_with("https://download.pureapk.com/"));
        if let (Some(version), Some(url)) = (version, url) {
            let size = find(&file, 4).map_or(0, |f| f.1);
            all.push(Offer { version, url, size, store: "apkpure" });
        }
        return;
    }
    for (_, _, bytes) in message {
        apkpure_offers(bytes, depth + 1, all);
    }
}

/// Anybody can upload there, and there are files that only borrow the name.
fn trusted(file: &Value) -> Option<(u32, u32, u32)> {
    real(file["vername"].as_str()?).filter(|_| file["malware"]["rank"] == "TRUSTED")
}

/// Number of the newest one in their list.
fn best_on_aptoide(list: &str) -> Option<u64> {
    let all: Value = serde_json::from_str(list).ok()?;
    let good = all["list"].as_array()?.iter();
    let good = good.filter_map(|app| Some((trusted(&app["file"])?, app["id"].as_u64()?)));
    good.max().map(|(_, id)| id)
}

fn aptoide_offer(app: &str) -> Option<Offer> {
    let app: Value = serde_json::from_str(app).ok()?;
    let file = &app["data"]["file"];
    trusted(file)?;
    let url = file["path"].as_str()?;
    url.starts_with("https://pool.apk.aptoide.com/").then(|| Offer {
        version: file["vername"].as_str().unwrap_or_default().into(),
        url: url.into(),
        size: file["filesize"].as_u64().unwrap_or(0),
        store: "aptoide",
    })
}

/// Every roblox for android so far was 2.something.
fn real(version: &str) -> Option<(u32, u32, u32)> {
    parts(version).filter(|v| v.0 == 2)
}

fn parts(version: &str) -> Option<(u32, u32, u32)> {
    let mut numbers = version.split('.').map(|n| n.parse().ok());
    let three = (numbers.next()??, numbers.next()??, numbers.next()??);
    numbers.next().is_none().then_some(three)
}

pub fn newer(this: &str, than: &str) -> bool {
    match (parts(this), parts(than)) {
        (Some(a), Some(b)) => a > b,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // both cut down from what it really answered
    const LIST: &str = r#"{"info":{"status":"OK"},"total":5,"list":[
        {"id":78025132,"file":{"vername":"1021.0-wv","filesize":2803149,"malware":{"rank":"UNKNOWN"}}},
        {"id":5,"file":{"vername":"2.999.1","malware":{"rank":"UNKNOWN"}}},
        {"id":6,"file":{"vername":"2.99.9","malware":{"rank":"TRUSTED"}}},
        {"id":77603060,"file":{"vername":"2.748.1527","filesize":239484151,"malware":{"rank":"TRUSTED"}}}
    ]}"#;
    const APP: &str = r#"{"info":{"status":"OK"},"data":{"id":77603060,"file":{
        "vername":"2.748.1527","filesize":239484151,"malware":{"rank":"TRUSTED"},
        "path":"https://pool.apk.aptoide.com/appupdaterx/com-roblox-client-22294.apk"}}}"#;

    fn number(mut n: u64) -> Vec<u8> {
        let mut out = Vec::new();
        while n > 127 {
            out.push(n as u8 | 128);
            n >>= 7;
        }
        out.push(n as u8);
        out
    }

    fn bytes(field: u64, content: &[u8]) -> Vec<u8> {
        [number(field << 3 | 2), number(content.len() as u64), content.to_vec()].concat()
    }

    /// The parts we read of one version, put together like theirs.
    fn entry(app: &str, version: &str, url: &str) -> Vec<u8> {
        let size = [number(4 << 3), number(154656406)].concat();
        let file = [bytes(1, b"2026-12-31"), size, bytes(8, b"XAPK"), bytes(9, url.as_bytes())];
        let all = [
            bytes(1, b"Roblox"),
            bytes(4, app.as_bytes()),
            bytes(6, version.as_bytes()),
            bytes(24, &file.concat()),
        ];
        bytes(2, &all.concat())
    }

    fn apkpure_says() -> Vec<u8> {
        let ours = "https://download.pureapk.com/b/XAPK/";
        let entries = [
            entry("com.roblox.client", "2.749.1427", &format!("{ours}old")),
            entry("com.roblox.client", "2.750.2046", &format!("{ours}arm64")),
            entry("com.roblox.client", "2.750.2046", &format!("{ours}arm")),
            entry("com.roblox.client", "2.751.1", "https://elsewhere.example/b/XAPK/x"),
            entry("com.roblox.client", "1021.0.1", &format!("{ours}fake")),
            entry("com.roblox.client.vnggames", "2.760.1", &format!("{ours}other")),
        ];
        bytes(1, &bytes(7, &entries.concat()))
    }

    #[test]
    fn the_newest_for_the_best_processor_is_taken() {
        let offer = best_on_apkpure(&apkpure_says()).unwrap();
        assert_eq!((offer.version.as_str(), offer.size), ("2.750.2046", 154656406));
        assert!(offer.url.ends_with("/arm64"));
        assert_eq!(best_on_apkpure(b"<html>nothing here</html>"), None);
        assert_eq!(best_on_apkpure(b""), None);
        // broken off somewhere
        let all = apkpure_says();
        for end in 0..all.len() {
            assert_eq!(best_on_apkpure(&all[..end]), None);
        }
    }

    #[test]
    fn only_a_trusted_roblox_is_offered() {
        assert_eq!(best_on_aptoide(LIST), Some(77603060));
        let offer = aptoide_offer(APP).unwrap();
        assert_eq!((offer.version.as_str(), offer.size), ("2.748.1527", 239484151));
        assert_eq!(aptoide_offer(&APP.replace("pool.apk.aptoide.com", "elsewhere.example")), None);
        assert_eq!(aptoide_offer(&APP.replace("TRUSTED", "UNKNOWN")), None);
        assert_eq!((best_on_aptoide("{}"), aptoide_offer("<html>")), (None, None));
    }

    #[test]
    fn one_silent_store_is_not_the_end() {
        let store = |apkpure: bool, aptoide: bool| {
            look(
                |url, headers| match url {
                    APKPURE if apkpure => {
                        assert!(headers.ends_with("x-abis: arm64-v8a"));
                        Ok((200, apkpure_says().into_iter().map(char::from).collect()))
                    }
                    APKPURE => Ok((503, String::new())),
                    APTOIDE if aptoide => Ok((200, LIST.into())),
                    _ if aptoide => Ok((200, APP.into())),
                    _ => Err("no network".into()),
                },
                "arm64-v8a",
            )
        };
        assert_eq!(store(true, true).unwrap().store, "apkpure");
        assert_eq!(store(false, true).unwrap().store, "aptoide");
        assert_eq!(store(false, false), Err("the store answered 503".into()));
    }

    #[test]
    fn roblox_says_how_old_is_too_old() {
        let says = |text: &'static str| {
            ask_roblox(
                |url, _| {
                    assert!(url.ends_with("=AppAndroidV2.749.1427"));
                    Ok((200, text.into()))
                },
                "2.749.1427",
            )
        };
        assert_eq!(says(r#"{"data":{"UpgradeAction":"None"}}"#), Some(Verdict::Fine));
        assert_eq!(says(r#"{"data":{"UpgradeAction":"Required"}}"#), Some(Verdict::Required));
        assert_eq!(says(r#"{"data":{"UpgradeAction":"Whatever"}}"#), None);
        assert_eq!(says("<html>"), None);
        assert_eq!(ask_roblox(|_, _| Ok((500, String::new())), "2.1.1"), None);
    }

    /// Asks the real stores, `cargo test -- --ignored` runs it.
    #[test]
    #[ignore]
    fn the_stores_still_answer_like_this() {
        let get = |url: &str, headers: &str| {
            let mut curl = std::process::Command::new("curl");
            curl.args(["-sL", "-w", "\\n%{http_code}", url]);
            curl.args(headers.lines().flat_map(|h| ["-H", h]));
            let out = curl.output().map_err(|e| e.to_string())?;
            let text: String = out.stdout.into_iter().map(char::from).collect();
            let (body, status) = text.rsplit_once('\n').unwrap();
            Ok((status.parse().unwrap(), body.to_string()))
        };
        assert_eq!(ask_roblox(get, "2.740.931"), Some(Verdict::Required));
        let mut urls = Vec::new();
        for abi in ["arm64-v8a", "armeabi-v7a", "x86_64"] {
            let offer = look(get, abi).unwrap();
            println!("{abi}: {offer:?}");
            assert_eq!(offer.store, "apkpure");
            if abi == "arm64-v8a" {
                assert_ne!(ask_roblox(get, &offer.version), Some(Verdict::Required));
            }
            // up to here it is the same for the same file
            urls.push(offer.url.split('?').next().unwrap().to_string());
        }
        urls.dedup();
        assert_eq!(urls.len(), 3);
        let offer = look(|u, h| if u == APKPURE { Err("down".into()) } else { get(u, h) }, "");
        println!("{offer:?}");
        assert_eq!(offer.unwrap().store, "aptoide");
    }

    #[test]
    fn an_update_is_never_a_step_back() {
        let offer = aptoide_offer(APP).unwrap();
        assert!(offer.helps(None) && offer.helps(Some("2.747.999")));
        assert!(!offer.helps(Some("2.748.1527")) && !offer.helps(Some("2.750.1")));
        assert!(newer("2.1000.1", "2.999.9"));
        assert!(!newer("2.751", "2.750.1"));
    }
}

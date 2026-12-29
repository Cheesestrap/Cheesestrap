//! Which roblox is the newest one and where this phone can get it.
//!
//! Roblox itself does not say, its own version service has nothing for android.
//! Google play knows the newest version, but does not have roblox in every
//! country. Aptoide hands out the same file everywhere, usually some weeks
//! behind. Whatever a store claims, `Installer.java` only installs what roblox
//! signed.

use serde_json::Value;

/// Without a country google answers for the one the phone is in.
const PLAY_HERE: &str = "https://play.google.com/store/apps/details?id=com.roblox.client";
const PLAY_US: &str =
    "https://play.google.com/store/apps/details?id=com.roblox.client&gl=US&hl=en";
const APTOIDE: &str =
    "https://ws75.aptoide.com/api/7/app/getVersions?package_name=com.roblox.client&limit=40";

/// Status and text of a page.
pub type Answer = Result<(u16, String), String>;

#[derive(Clone, PartialEq, Debug)]
pub struct Offer {
    pub version: String,
    pub url: String,
    pub size: u64,
}

#[derive(Clone, Default, PartialEq, Debug)]
pub struct Found {
    pub newest: Option<String>,
    /// google play has roblox in this country
    pub play: bool,
    pub aptoide: Option<Offer>,
}

/// What there is to do about the installed roblox.
#[derive(Clone, PartialEq, Debug)]
pub enum Next {
    Nothing,
    Play,
    Download(Offer),
    /// The user has to bring the file, no store we can use has it.
    File,
}

/// Asks all of them. Fails only when none of them was any help.
pub fn look(get: impl Fn(&str) -> Answer) -> Result<Found, String> {
    let ok = |answer: Answer| match answer {
        Ok((200, text)) => Ok(text),
        Ok((status, _)) => Err(format!("the store answered {status}")),
        Err(e) => Err(e),
    };
    let play = matches!(get(PLAY_HERE), Ok((200, _)));
    let newest = ok(get(PLAY_US)).map(|page| play_version(&page));
    let aptoide = ok(get(APTOIDE)).map(|text| aptoide_offer(&text));
    if let (false, Err(e), Err(_)) = (play, &newest, &aptoide) {
        return Err(e.clone());
    }
    let newest = newest.unwrap_or_default();
    // only for builds that try this out
    let newest = option_env!("CHEESE_NEWEST").map(str::to_string).or(newest);
    Ok(Found { newest, play, aptoide: aptoide.unwrap_or_default() })
}

/// The page carries its data as nested lists, the version sits alone in one.
fn play_version(page: &str) -> Option<String> {
    page.split("[[[\"")
        .skip(1)
        .filter_map(|rest| rest.split_once("\"]]").map(|(text, _)| text))
        .find(|text| parts(text).is_some())
        .map(str::to_string)
}

/// Anybody can upload there, and there are files that only borrow the name.
fn aptoide_offer(text: &str) -> Option<Offer> {
    let all: Value = serde_json::from_str(text).ok()?;
    let offer = |app: &Value| {
        let file = &app["file"];
        let version = file["vername"].as_str()?;
        let url = file["path"].as_str()?;
        let good = file["malware"]["rank"] == "TRUSTED"
            && parts(version)?.0 == 2
            && url.starts_with("https://pool.apk.aptoide.com/");
        good.then(|| Offer {
            version: version.into(),
            url: url.into(),
            size: file["filesize"].as_u64().unwrap_or(0),
        })
    };
    all["list"].as_array()?.iter().filter_map(offer).max_by_key(|o| parts(&o.version))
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

impl Found {
    pub fn next(&self, installed: Option<&str>, market: bool) -> Next {
        let play = self.play && market;
        let helps = |version: &str| installed.is_none_or(|have| newer(version, have));
        let offer = self.aptoide.as_ref().filter(|o| helps(&o.version));
        let outdated = self.newest.as_deref().is_some_and(helps);
        match offer {
            _ if play && (outdated || installed.is_none()) => Next::Play,
            Some(offer) => Next::Download(offer.clone()),
            None if outdated || installed.is_none() => Next::File,
            None => Next::Nothing,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const APTOIDE_SAYS: &str = r#"{"list":[
        {"file":{"vername":"1021.0-wv","filesize":1,"path":"https://pool.apk.aptoide.com/a.apk","malware":{"rank":"UNKNOWN"}}},
        {"file":{"vername":"2.999.1","filesize":1,"path":"https://pool.apk.aptoide.com/b.apk","malware":{"rank":"UNKNOWN"}}},
        {"file":{"vername":"2.999.2","filesize":1,"path":"https://elsewhere.example/c.apk","malware":{"rank":"TRUSTED"}}},
        {"file":{"vername":"2.99.9","filesize":1,"path":"https://pool.apk.aptoide.com/d.apk","malware":{"rank":"TRUSTED"}}},
        {"file":{"vername":"2.748.1527","filesize":239484151,"path":"https://pool.apk.aptoide.com/e.apk","malware":{"rank":"TRUSTED"}}}
    ]}"#;

    fn found(newest: &str, play: bool, aptoide: &str) -> Found {
        let offer = |v: &str| Offer { version: v.into(), url: String::new(), size: 0 };
        Found {
            newest: Some(newest.to_string()).filter(|v| !v.is_empty()),
            play,
            aptoide: Some(offer(aptoide)).filter(|o| !o.version.is_empty()),
        }
    }

    #[test]
    fn only_a_trusted_roblox_is_offered() {
        let offer = aptoide_offer(APTOIDE_SAYS).unwrap();
        assert_eq!((offer.version.as_str(), offer.size), ("2.748.1527", 239484151));
        assert_eq!(aptoide_offer("{}"), None);
        assert_eq!(aptoide_offer("<html>"), None);
    }

    #[test]
    fn the_play_page_gives_its_version() {
        let page = r#"x[[["Roblox"]],1,[[["2.750.2046"]],[[[36]]]],"2.654.474""#;
        assert_eq!(play_version(page).as_deref(), Some("2.750.2046"));
        assert_eq!(play_version("nothing here"), None);
    }

    #[test]
    fn versions_are_compared_as_numbers() {
        assert!(newer("2.1000.1", "2.999.9"));
        assert!(!newer("2.750.2046", "2.750.2046"));
        assert!(!newer("2.751", "2.750.1"));
    }

    #[test]
    fn a_missing_roblox_always_has_a_way() {
        assert_eq!(found("2.750.1", true, "2.748.1").next(None, true), Next::Play);
        assert!(matches!(found("2.750.1", false, "2.748.1").next(None, true), Next::Download(_)));
        assert_eq!(found("2.750.1", false, "").next(None, true), Next::File);
        assert_eq!(found("", false, "").next(None, true), Next::File);
        // a phone without the play store app
        assert!(matches!(found("2.750.1", true, "2.748.1").next(None, false), Next::Download(_)));
    }

    #[test]
    fn an_update_is_never_a_step_back() {
        let have = Some("2.750.1");
        assert_eq!(found("2.750.1", true, "2.748.1").next(have, true), Next::Nothing);
        assert_eq!(found("2.751.1", false, "2.748.1").next(have, true), Next::File);
        assert_eq!(found("2.751.1", true, "2.748.1").next(have, true), Next::Play);
        assert!(matches!(found("2.752.1", false, "2.751.1").next(have, true), Next::Download(_)));
        assert!(matches!(found("", false, "2.751.1").next(have, true), Next::Download(_)));
        assert_eq!(found("", false, "").next(have, true), Next::Nothing);
    }

    #[test]
    fn one_silent_store_is_not_the_end() {
        let one = |only: &'static str| {
            move |url: &str| match url == only {
                true if only == APTOIDE => Ok((200, APTOIDE_SAYS.to_string())),
                true => Ok((200, r#"[[["2.750.2046"]]"#.to_string())),
                false => Err("no network".to_string()),
            }
        };
        assert!(look(one(APTOIDE)).unwrap().aptoide.is_some());
        assert!(look(one(PLAY_US)).unwrap().aptoide.is_none());
        assert_eq!(look(|_| Err("no network".into())), Err("no network".into()));
    }
}

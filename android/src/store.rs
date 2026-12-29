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
/// The list has no address to download from, only this one does.
const APTOIDE_APP: &str = "https://ws75.aptoide.com/api/7/app/getMeta?app_id=";

/// Status and     let aptoide = ok(get(APTOIDE)).and_then(|list| match best_on_aptoide(&list)        let one = |only: &'static str| {
            move |url: &str| match url.starts_with(only) {
                true if url == APTOIDE => Ok((200, LIST.to_string())),
                true if url.ends_with("getMeta?app_id=77603060") => Ok((200, APP.to_string())),
                true => Ok((200, r#"[[["2.750.2046"]]"#.to_string())),
                false => Err("no network".to_string()),
            }
        };
        assert!(look(one("https://ws75.aptoide.com/")).unwrap().aptoide.is_some());
        assert!(look(one(PLAY_US)).unwrap().aptoide.is_none());
        assert_eq!(look(|_| Err("no network".into())), Err("no network".into()));
    }
}

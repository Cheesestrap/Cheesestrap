//! Better matchmaking: let the launch url name a specific server instead of
//! letting roblox pick one. The servers come from RoValra's public index,
//! ordered by how far their datacenter is from here; the first region with a
//! server wins. Any failure leaves the launch url exactly as it was.
//!
//! Only a plain "join this place" launch is rewritten. A launch that already
//! names a server, a private game or a friend to follow is the user's choice
//! and is left alone.

use std::sync::mpsc::Sender;
use std::time::Duration;

use serde_json::Value;

use crate::account;
use crate::app::WorkerMsg;

const IPINFO: &str = "https://ipinfo.io/json";
const DATACENTERS: &str = "https://apis.rovalra.com/v1/datacenters/list";
const REGION_SERVERS: &str = "https://apis.rovalra.com/v1/servers/region";

/// How many nearest regions to ask before giving up and joining the usual way.
const REGIONS_TRIED: usize = 8;
/// With account access on, at most this many candidates are asked whether
/// they are still alive before the next region gets its turn.
const PROBES: usize = 5;

/// Where in a launch url the inner launcher url sits, and the place it joins.
#[derive(Debug, PartialEq)]
struct Target {
    place_id: u64,
    start: usize,
    end: usize,
}

/// Rewrites a plain place launch to name a nearby server. Returns the launch
/// url to use either way; on any doubt it is the one that came in.
pub fn rewrite(
    url: &str,
    randomize: bool,
    account_access: bool,
    tx: &Sender<WorkerMsg>,
) -> String {
    let Some(target) = parse_target(url) else {
        return url.to_string();
    };
    let log = |line: String| {
        let _ = tx.send(WorkerMsg::Log(line));
    };
    log("better matchmaking: looking for a nearby server...".to_string());
    let pick = nearest_server(target.place_id, randomize, account_access, &log);
    match pick {
        Some(server) => {
            log("better matchmaking: found a nearby server.".to_string());
            with_server(url, &target, &server)
        }
        None => {
            log("better matchmaking: no nearby server found, joining the usual way.".to_string());
            url.to_string()
        }
    }
}

/// The nearest region that has a server, its first server, or a random one
/// of them when asked. With a login cookie the candidates are also asked
/// whether they are still alive, first one first.
fn nearest_server(
    place_id: u64,
    randomize: bool,
    account_access: bool,
    log: &dyn Fn(String),
) -> Option<String> {
    let ip = get_json(IPINFO)?;
    let (lat, lon) = parse_loc(ip["loc"].as_str()?)?;
    let regions = order_countries(ip["country"].as_str(), lat, lon, &get_json(DATACENTERS)?);
    let mut loaded: Option<Option<String>> = None;
    for region in regions.iter().take(REGIONS_TRIED) {
        let mut servers = servers_in(place_id, region);
        if servers.is_empty() {
            continue;
        }
        if randomize {
            let at = roll(servers.len());
            servers.rotate_left(at);
        }
        // the login cookie is only read when a region actually has servers,
        // and only once however many regions get asked
        let login = loaded.get_or_insert_with(|| {
            account_access
                .then(|| account::load_validated(log))
                .flatten()
        });
        let Some(login) = login.as_ref() else {
            return Some(servers[0].clone());
        };
        for candidate in servers.iter().take(PROBES) {
            match probe(place_id, candidate, login) {
                Probe::Alive => return Some(candidate.clone()),
                // a server roblox says no to is not worth joining
                Probe::Dead => continue,
                // anything else is not the server's fault, take this one
                Probe::Unknown => return Some(candidate.clone()),
            }
        }
    }
    None
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Probe {
    Alive,
    Dead,
    Unknown,
}

/// Asks roblox whether a server still takes joins. This only ever asks, the
/// client itself still does the joining later, through the rewritten url.
fn probe(place_id: u64, server: &str, cookie: &str) -> Probe {
    let body = serde_json::json!({
        "placeId": place_id,
        "isTeleport": false,
        "gameId": server,
        "gameJoinAttemptId": server,
    });
    let res = crate::net::client()
        .post("https://gamejoin.roblox.com/v1/join-game-instance")
        .header("Cookie", format!(".ROBLOSECURITY={cookie}"))
        .header("Referer", format!("https://www.roblox.com/games/{place_id}"))
        .header("Origin", "https://www.roblox.com")
        .json(&body)
        .timeout(Duration::from_secs(8))
        .send();
    let Ok(res) = res else {
        return Probe::Unknown;
    };
    if res.status().as_u16() == 429 || res.status().is_server_error() {
        return Probe::Unknown;
    }
    if !res.status().is_success() {
        return Probe::Dead;
    }
    match res.json::<Value>() {
        // roblox answers status 2 for a server that takes joins
        Ok(v) if v["status"].as_i64() == Some(2) => Probe::Alive,
        Ok(v) if v["status"].is_number() => Probe::Dead,
        _ => Probe::Unknown,
    }
}

fn get_json(url: &str) -> Option<Value> {
    crate::net::client()
        .get(url)
        .timeout(Duration::from_secs(8))
        .send()
        .ok()?
        .error_for_status()
        .ok()?
        .json()
        .ok()
}

fn servers_in(place_id: u64, region: &str) -> Vec<String> {
    let url = format!("{REGION_SERVERS}?place_id={place_id}&region={region}");
    let Some(v) = get_json(&url) else {
        return Vec::new();
    };
    v["servers"]
        .as_array()
        .map(|list| {
            list.iter()
                .filter_map(|s| s["server_id"].as_str())
                .filter(|id| !id.is_empty())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// Country codes nearest-first, the caller's own country moved to the front
/// when rovalra knows a datacenter there.
fn order_countries(country: Option<&str>, lat: f64, lon: f64, list: &Value) -> Vec<String> {
    let mut found: Vec<(f64, String)> = Vec::new();
    let Some(entries) = list.as_array() else {
        return Vec::new();
    };
    for entry in entries {
        let loc = &entry["location"];
        let Some(code) = loc["country"].as_str() else {
            continue;
        };
        let Some(pair) = loc["latLong"].as_array().and_then(|p| {
            let a = number(&p[0])?;
            let b = number(&p[1])?;
            Some((a, b))
        }) else {
            continue;
        };
        let code = code.trim().to_ascii_uppercase();
        if code.is_empty() {
            continue;
        }
        found.push((distance(lat, lon, pair.0, pair.1), code));
    }
    found.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut regions: Vec<String> = Vec::new();
    for (_, code) in found {
        if !regions.contains(&code) {
            regions.push(code);
        }
    }
    if let Some(home) = country.map(|c| c.trim().to_ascii_uppercase()) {
        if let Some(at) = regions.iter().position(|c| c == &home) {
            regions.remove(at);
            regions.insert(0, home);
        }
    }
    regions
}

fn number(v: &Value) -> Option<f64> {
    v.as_f64().or_else(|| v.as_str()?.trim().parse().ok())
}

fn parse_loc(loc: &str) -> Option<(f64, f64)> {
    let (lat, lon) = loc.split_once(',')?;
    Some((lat.trim().parse().ok()?, lon.trim().parse().ok()?))
}

/// Great-circle distance in km, for ordering only.
fn distance(lat1: f64, lon1: f64, lat2: f64, lon2: f64) -> f64 {
    fn rad(deg: f64) -> f64 {
        deg * std::f64::consts::PI / 180.0
    }
    let d_lat = rad(lat2 - lat1);
    let d_lon = rad(lon2 - lon1);
    let a = (d_lat / 2.0).sin().powi(2)
        + rad(lat1).cos() * rad(lat2).cos() * (d_lon / 2.0).sin().powi(2);
    6371.0 * 2.0 * a.sqrt().asin()
}

/// Good enough for picking a server: time, pid and a counter, mixed.
fn roll(len: usize) -> usize {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};
    static N: AtomicUsize = AtomicUsize::new(0);
    if len == 0 {
        return 0;
    }
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos() as usize);
    let mixed = nanos
        ^ (std::process::id() as usize).wrapping_mul(0x9E37_79B9)
        ^ N.fetch_add(1, Ordering::Relaxed).wrapping_mul(0x85EB_CA6B);
    mixed % len
}

/// Finds the launcher url inside a launch url and decides whether it may be
/// rewritten. `start` and `end` span its (still encoded) value.
fn parse_target(url: &str) -> Option<Target> {
    let lower = url.to_ascii_lowercase();
    let at = lower.find("placelauncherurl:")?;
    let start = at + "placelauncherurl:".len();
    let end = lower[start..]
        .find('+')
        .map(|i| start + i)
        .unwrap_or(url.len());
    let inner = percent_decode(&url[start..end]);
    let low = inner.to_ascii_lowercase();
    // already naming a server, a private game, or following somebody: a choice
    if low.contains("gameinstanceid")
        || low.contains("requestprivategame")
        || low.contains("privategameid")
        || low.contains("accesscode")
        || lower.contains("followuser")
    {
        return None;
    }
    if !(low.contains("request=requestgame") || low.contains("join-game-instance")) {
        return None;
    }
    let place_id = number_after(&low, "placeid=")?;
    Some(Target {
        place_id,
        start,
        end,
    })
}

fn number_after(text: &str, key: &str) -> Option<u64> {
    let rest = &text[text.find(key)? + key.len()..];
    let end = rest
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(rest.len());
    rest[..end].parse().ok()
}

fn with_server(url: &str, target: &Target, server: &str) -> String {
    let launcher = format!(
        "https://gamejoin.roblox.com/v1/join-game-instance?placeId={}&gameInstanceId={}",
        target.place_id,
        percent_encode(server)
    );
    format!(
        "{}{}{}",
        &url[..target.start],
        percent_encode(&launcher),
        &url[target.end..]
    )
}

fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = |at: usize| -> Option<u8> {
            let hi = (bytes.get(at)?).to_ascii_uppercase();
            let lo = (bytes.get(at + 1)?).to_ascii_uppercase();
            let pair = [hi, lo];
            let s = std::str::from_utf8(&pair).ok()?;
            u8::from_str_radix(s, 16).ok()
        };
        if bytes[i] == b'%' {
            if let Some(b) = hex(i + 1) {
                out.push(b);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn percent_encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for b in text.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const WEB: &str = "roblox-player:1+launchmode:play+gameinfo:x+placelauncherurl:https%3A%2F%2Fwww.roblox.com%2FGame%2FPlaceLauncher.ashx%3Frequest%3DRequestGame%26placeId%3D1818%26isPlayTogetherGame%3Dfalse";

    #[test]
    fn a_plain_launch_is_found() {
        let t = parse_target(WEB).unwrap();
        assert_eq!(t.place_id, 1818);
        assert!(WEB[t.start..t.end].starts_with("https%3A"));
    }

    #[test]
    fn the_rewrite_names_the_server() {
        let t = parse_target(WEB).unwrap();
        let out = with_server(WEB, &t, "5134496f-0334-4cee-8813-887099ab9da1");
        let inner = percent_decode(out.split("placelauncherurl:").nth(1).unwrap());
        assert_eq!(
            inner,
            "https://gamejoin.roblox.com/v1/join-game-instance?placeId=1818&gameInstanceId=5134496f-0334-4cee-8813-887099ab9da1"
        );
        // the rest of the launch survives untouched
        assert!(out.starts_with("roblox-player:1+launchmode:play+gameinfo:x+placelauncherurl:"));
    }

    #[test]
    fn somebody_else_s_choice_is_left_alone() {
        // already naming a server
        let specific = "roblox-player:1+placelauncherurl:https%3A%2F%2Fgamejoin.roblox.com%2Fv1%2Fjoin-game-instance%3FplaceId%3D1818%26gameInstanceId%3Dabc";
        assert_eq!(parse_target(specific), None);
        // a private game
        let private = "roblox-player:1+placelauncherurl:https%3A%2F%2Fwww.roblox.com%2FGame%2FPlaceLauncher.ashx%3Frequest%3DRequestPrivateGame%26placeId%3D1818";
        assert_eq!(parse_target(private), None);
        // following a friend
        let follow = "roblox-player:1+launchmode:followuser+placelauncherurl:https%3A%2F%2Fwww.roblox.com%2FGame%2FPlaceLauncher.ashx%3Frequest%3DRequestGame%26placeId%3D1818";
        assert_eq!(parse_target(follow), None);
        // nothing to join
        assert_eq!(parse_target("roblox-player:1+launchmode:app"), None);
        assert_eq!(parse_target("roblox://placeId=42"), None);
    }

    #[test]
    fn regions_are_nearest_first_with_home_in_front() {
        let list = serde_json::json!([
            {"location": {"country": "US", "latLong": ["40.0", "-74.0"]}},
            {"location": {"country": "DE", "latLong": ["52.5", "13.4"]}},
            {"location": {"country": "TR", "latLong": ["41.0", "28.9"]}},
            {"location": {"country": "DE", "latLong": ["50.1", "8.6"]}},
            {"location": {"country": "XX"}},
        ]);
        // from istanbul: tr is nearest anyway, de next, us last, once each
        assert_eq!(order_countries(Some("tr"), 41.0, 28.9, &list), ["TR", "DE", "US"]);
        // from izmir with a listed home country further away than de:
        // home still wins, the rest stays nearest-first
        assert_eq!(order_countries(Some("US"), 38.4, 27.1, &list), ["US", "TR", "DE"]);
        assert!(order_countries(None, 0.0, 0.0, &serde_json::json!({})).is_empty());
    }

    #[test]
    fn roll_stays_in_range() {
        assert_eq!(roll(0), 0);
        assert_eq!(roll(1), 0);
        for _ in 0..20 {
            assert!(roll(7) < 7);
        }
    }

    #[test]
    fn percent_coding_round_trips() {
        let s = "https://a.b/c?x=1&y=two words";
        assert_eq!(percent_decode(&percent_encode(s)), s);
        assert_eq!(percent_decode("a%2fb%ZZc%"), "a/b%ZZc%");
    }
}

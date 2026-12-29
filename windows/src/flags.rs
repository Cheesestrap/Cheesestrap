//! The graphics page: the few fast flags roblox still lets people set.
//!
//! Since september 2025 the client only takes flags from a public allowlist and
//! ignores the rest, so there is no point in offering an editor for all of them:
//! https://devforum.roblox.com/t/allowlist-for-local-client-configuration-via-fast-flags/3966569
//!
//! The texture quality override is on that list too, but it changed nothing in
//! any place it was tried in (december 2026), so it is not offered.

use std::fs;
use std::path::Path;

use serde_json::{Map, Value};

/// What the user picked. Nothing picked means roblox decides, as if we were not
/// there.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Default, PartialEq, Debug)]
#[serde(default)]
pub struct Graphics {
    /// samples per pixel
    pub msaa: Option<u8>,
    pub hide_grass: bool,
    pub ignore_scaling: bool,
    pub alt_enter: bool,
}

const MSAA: [(Option<u8>, &str); 4] = [
    (None, "auto"),
    (Some(1), "off"),
    (Some(2), "2x"),
    (Some(4), "4x"),
];

fn at(list: &[(Option<u8>, &'static str)], value: Option<u8>) -> usize {
    // a value nobody offers can only come from an edited file
    list.iter().position(|(v, _)| *v == value).unwrap_or(0)
}

fn turn(list: &[(Option<u8>, &'static str)], value: Option<u8>, back: bool) -> Option<u8> {
    let step = if back { list.len() - 1 } else { 1 };
    list[(at(list, value) + step) % list.len()].0
}

impl Graphics {
    pub fn msaa_name(&self) -> &'static str {
        MSAA[at(&MSAA, self.msaa)].1
    }

    pub fn turn_msaa(&mut self, back: bool) {
        self.msaa = turn(&MSAA, self.msaa, back);
    }

    /// Every flag we look after, `None` for the ones that should not be set.
    fn flags(&self) -> [(&'static str, Option<String>); 5] {
        let msaa = MSAA[at(&MSAA, self.msaa)].0;
        let when = |on: bool, value: &str| on.then(|| value.to_string());
        [
            ("FIntDebugForceMSAASamples", msaa.map(|v| v.to_string())),
            ("FIntFRMMinGrassDistance", when(self.hide_grass, "0")),
            ("FIntFRMMaxGrassDistance", when(self.hide_grass, "0")),
            ("DFFlagDisableDPIScale", when(self.ignore_scaling, "True")),
            ("FFlagHandleAltEnterFullscreenManually", when(self.alt_enter, "False")),
        ]
    }

    /// Writes the flags into a client. Others somebody put in there by hand stay.
    pub fn apply(&self, client: &Path) -> Result<(), String> {
        let dir = client.join("ClientSettings");
        let file = dir.join("ClientAppSettings.json");
        let old: Map<String, Value> = fs::read_to_string(&file)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default();
        let mut new = old.clone();
        for (name, value) in self.flags() {
            match value {
                Some(v) => new.insert(name.to_string(), Value::String(v)),
                None => new.remove(name),
            };
        }
        if new == old {
            return Ok(());
        }
        let text = serde_json::to_string_pretty(&new).map_err(|e| e.to_string())?;
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        fs::write(&file, text).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn choices_go_around_both_ways() {
        let mut g = Graphics::default();
        let mut seen = vec![g.msaa_name()];
        for _ in 0..4 {
            g.turn_msaa(false);
            seen.push(g.msaa_name());
        }
        assert_eq!(seen, ["auto", "off", "2x", "4x", "auto"]);
        g.turn_msaa(true);
        assert_eq!(g.msaa, Some(4));
        // from a file somebody edited
        g.msaa = Some(77);
        assert_eq!(g.msaa_name(), "auto");
        assert!(g.flags().iter().all(|(_, v)| v.is_none()));
    }

    #[test]
    fn only_our_flags_are_touched() {
        let root = std::env::temp_dir().join(format!("cheesestrap-flags-{}", std::process::id()));
        let file = root.join("ClientSettings").join("ClientAppSettings.json");
        let read = || -> Value { serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap() };

        Graphics::default().apply(&root).unwrap();
        assert!(!file.exists(), "nothing picked, nothing written");

        let all = Graphics {
            msaa: Some(4),
            hide_grass: true,
            ignore_scaling: true,
            alt_enter: true,
        };
        all.apply(&root).unwrap();
        assert_eq!(
            read(),
            serde_json::json!({
                "FIntDebugForceMSAASamples": "4",
                "FIntFRMMinGrassDistance": "0",
                "FIntFRMMaxGrassDistance": "0",
                "DFFlagDisableDPIScale": "True",
                "FFlagHandleAltEnterFullscreenManually": "False",
            })
        );

        fs::write(&file, r#"{"FFlagDebugSkyGray": true, "FIntDebugForceMSAASamples": "4"}"#).unwrap();
        Graphics::default().apply(&root).unwrap();
        assert_eq!(read(), serde_json::json!({ "FFlagDebugSkyGray": true }));
        fs::remove_dir_all(&root).unwrap();
    }
}

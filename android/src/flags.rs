//! The graphics settings and the file roblox reads them from.
//!
//! Only flags from the list roblox allows for local settings:
//! https://devforum.roblox.com/t/allowlist-for-local-client-configuration-via-fast-flags/3966569

use serde_json::{Map, Value};

/// Everybody may read it, only the shell user may write it.
#[cfg(target_os = "android")]
pub const FILE: &str = "/data/local/tmp/ClientAppSettings.json";

/// What the user picked. Nothing picked means roblox decides.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Default, PartialEq, Debug)]
#[serde(default)]
pub struct Graphics {
    /// samples per pixel
    pub msaa: Option<u8>,
    pub hide_grass: bool,
    pub gray_sky: bool,
}

const MSAA: [(Option<u8>, &str); 4] = [
    (None, "auto"),
    (Some(1), "off"),
    (Some(2), "2x"),
    (Some(4), "4x"),
];

impl Graphics {
    fn msaa_at(&self) -> usize {
        // a value nobody offers can only come from an edited file
        MSAA.iter().position(|(v, _)| *v == self.msaa).unwrap_or(0)
    }

    pub fn msaa_name(&self) -> &'static str {
        MSAA[self.msaa_at()].1
    }

    pub fn turn_msaa(&mut self) {
        self.msaa = MSAA[(self.msaa_at() + 1) % MSAA.len()].0;
    }

    /// Every flag we look after, `None` for the ones that should not be set.
    fn flags(&self) -> [(&'static str, Option<String>); 4] {
        let msaa = MSAA[self.msaa_at()].0;
        let when = |on: bool, value: &str| on.then(|| value.to_string());
        [
            ("FIntDebugForceMSAASamples", msaa.map(|v| v.to_string())),
            ("FIntFRMMinGrassDistance", when(self.hide_grass, "0")),
            ("FIntFRMMaxGrassDistance", when(self.hide_grass, "0")),
            ("FFlagDebugSkyGray", when(self.gray_sky, "True")),
        ]
    }

    /// What the file has to become, `None` when it is fine as it is. Flags
    /// another app put in there stay. Empty text means no file is needed.
    pub fn change(&self, now: Option<&str>) -> Option<String> {
        let old: Map<String, Value> = now
            .and_then(|text| serde_json::from_str(text).ok())
            .unwrap_or_default();
        let mut new = old.clone();
        for (name, value) in self.flags() {
            match value {
                Some(v) => new.insert(name.to_string(), Value::String(v)),
                None => new.remove(name),
            };
        }
        if new == old {
            None
        } else if new.is_empty() {
            Some(String::new())
        } else {
            Some(Value::Object(new).to_string())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(text: &str) -> Value {
        serde_json::from_str(text).unwrap()
    }

    #[test]
    fn nothing_picked_needs_no_file() {
        assert_eq!(Graphics::default().change(None), None);
        assert_eq!(Graphics::default().change(Some("{}")), None);
        assert_eq!(Graphics::default().change(Some("not json")), None);
    }

    #[test]
    fn picks_are_added_and_taken_back() {
        let g = Graphics { msaa: Some(4), hide_grass: true, gray_sky: true };
        let text = g.change(None).unwrap();
        assert_eq!(
            parsed(&text),
            serde_json::json!({
                "FIntDebugForceMSAASamples": "4",
                "FIntFRMMinGrassDistance": "0",
                "FIntFRMMaxGrassDistance": "0",
                "FFlagDebugSkyGray": "True",
            })
        );
        assert_eq!(g.change(Some(&text)), None);
        assert_eq!(Graphics::default().change(Some(&text)), Some(String::new()));
    }

    #[test]
    fn flags_of_others_stay() {
        let g = Graphics { gray_sky: true, ..Default::default() };
        let text = g.change(Some(r#"{"Other":"1"}"#)).unwrap();
        assert_eq!(parsed(&text), serde_json::json!({"Other": "1", "FFlagDebugSkyGray": "True"}));
        let back = Graphics::default().change(Some(&text)).unwrap();
        assert_eq!(parsed(&back), serde_json::json!({"Other": "1"}));
    }

    #[test]
    fn msaa_goes_around() {
        let mut g = Graphics::default();
        let mut seen = vec![];
        for _ in 0..5 {
            seen.push(g.msaa_name());
            g.turn_msaa();
        }
        assert_eq!(seen, ["auto", "off", "2x", "4x", "auto"]);
        g.msaa = Some(77);
        assert_eq!((g.msaa_name(), g.change(None)), ("auto", None));
    }
}

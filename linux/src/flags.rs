//! The graphics page. Nothing here is written to a file, mocktail takes all of
//! it when it is started.
//!
//! Only flags from the list roblox allows for local settings, the same ones the
//! windows program offers:
//! https://devforum.roblox.com/t/allowlist-for-local-client-configuration-via-fast-flags/3966569

use serde_json::{Map, Value};

/// What the user picked. Nothing picked means roblox and mocktail decide.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Default, PartialEq, Debug)]
#[serde(default)]
pub struct Graphics {
    /// samples per pixel
    pub msaa: Option<u8>,
    pub hide_grass: bool,
    /// for cards without a working vulkan driver
    pub opengl: bool,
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

    pub fn turn_msaa(&mut self, back: bool) {
        let step = if back { MSAA.len() - 1 } else { 1 };
        self.msaa = MSAA[(self.msaa_at() + step) % MSAA.len()].0;
    }

    /// The flags as the json object mocktail wants. Whatever somebody put into
    /// mocktail's own fflags.json still wins over these.
    pub fn json(&self) -> String {
        let mut flags = Map::new();
        let mut set = |name: &str, value: String| flags.insert(name.into(), Value::String(value));
        if let Some(samples) = MSAA[self.msaa_at()].0 {
            set("FIntDebugForceMSAASamples", samples.to_string());
        }
        if self.hide_grass {
            set("FIntFRMMinGrassDistance", "0".into());
            set("FIntFRMMaxGrassDistance", "0".into());
        }
        Value::Object(flags).to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_was_picked_is_set() {
        assert_eq!(Graphics::default().json(), "{}");
        let g = Graphics { msaa: Some(4), hide_grass: true, opengl: true };
        let got: Value = serde_json::from_str(&g.json()).unwrap();
        assert_eq!(
            got,
            serde_json::json!({
                "FIntDebugForceMSAASamples": "4",
                "FIntFRMMinGrassDistance": "0",
                "FIntFRMMaxGrassDistance": "0",
            })
        );
    }

    #[test]
    fn msaa_goes_around_both_ways() {
        let mut g = Graphics::default();
        g.turn_msaa(true);
        assert_eq!(g.msaa_name(), "4x");
        g.turn_msaa(false);
        assert_eq!(g.msaa_name(), "auto");
        g.msaa = Some(77);
        assert_eq!((g.msaa_name(), g.json().as_str()), ("auto", "{}"));
    }
}

//! The two things roblox ships, and what somebody asked us to open.

use std::path::Path;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Product {
    Player,
    Studio,
}

impl Product {
    pub fn exe(self) -> &'static str {
        match self {
            Self::Player => "RobloxPlayerBeta.exe",
            Self::Studio => "RobloxStudioBeta.exe",
        }
    }

    /// What the version api calls it.
    pub fn binary_type(self) -> &'static str {
        match self {
            Self::Player => "WindowsPlayer",
            Self::Studio => "WindowsStudio64",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Player => "roblox",
            Self::Studio => "roblox studio",
        }
    }
}

/// A launch that came in from outside: the website, a place file, a shortcut.
#[derive(Clone, PartialEq, Debug)]
pub enum Request {
    /// Just open it.
    Open(Product),
    Url(Product, String),
    /// The browser handing a finished login to the studio that waits for it.
    StudioLogin(String),
    Place(String),
}

impl Request {
    pub fn from_args() -> Option<Self> {
        Self::parse(std::env::args().skip(1))
    }

    fn parse(args: impl Iterator<Item = String>) -> Option<Self> {
        let mut plain = None;
        for a in args {
            if let Some((scheme, rest)) = a.split_once(':') {
                let scheme = scheme.to_ascii_lowercase();
                if !rest.is_empty() {
                    match scheme.as_str() {
                        "roblox" | "roblox-player" => return Some(Self::Url(Product::Player, a)),
                        "roblox-studio" => return Some(Self::Url(Product::Studio, a)),
                        "roblox-studio-auth" => return Some(Self::StudioLogin(a)),
                        _ => {}
                    }
                }
            }
            let is_place = Path::new(&a).extension().is_some_and(|x| {
                x.eq_ignore_ascii_case("rbxl") || x.eq_ignore_ascii_case("rbxlx")
            });
            if is_place && Path::new(&a).is_absolute() {
                return Some(Self::Place(a));
            }
            match a.as_str() {
                "-player" => plain = Some(Self::Open(Product::Player)),
                "-studio" => plain = Some(Self::Open(Product::Studio)),
                _ => {}
            }
        }
        plain
    }

    pub fn product(&self) -> Product {
        match self {
            Self::Open(p) | Self::Url(p, _) => *p,
            Self::StudioLogin(_) | Self::Place(_) => Product::Studio,
        }
    }

    /// The same request as our own command line, for the elevated copy.
    pub fn to_params(&self) -> String {
        let flag = match self.product() {
            Product::Player => "-player",
            Product::Studio => "-studio",
        };
        match self {
            Self::Open(_) => flag.to_string(),
            Self::Url(_, a) | Self::StudioLogin(a) | Self::Place(a) => {
                format!("{flag} {}", crate::spawn::quote_arg(a))
            }
        }
    }

    /// What roblox itself gets to see.
    pub fn launch_args(&self) -> Vec<String> {
        match self {
            Self::Open(Product::Player) => vec!["--app".into()],
            Self::Open(Product::Studio) => vec![],
            Self::Url(_, a) | Self::StudioLogin(a) => vec![a.clone()],
            Self::Place(p) => ["-task", "EditFile", "-localPlaceFile", p]
                .map(String::from)
                .to_vec(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Option<Request> {
        Request::parse(args.iter().map(|s| s.to_string()))
    }

    #[test]
    fn requests_are_told_apart() {
        use Product::*;
        let url = |p, s: &str| Some(Request::Url(p, s.into()));
        assert_eq!(parse(&["-player", "roblox-player:1+x"]), url(Player, "roblox-player:1+x"));
        assert_eq!(parse(&["roblox://placeId=1"]), url(Player, "roblox://placeId=1"));
        assert_eq!(parse(&["Roblox-Player:1"]), url(Player, "Roblox-Player:1"));
        assert_eq!(parse(&["-studio", "roblox-studio:1+x"]), url(Studio, "roblox-studio:1+x"));
        assert_eq!(
            parse(&["-studio", "roblox-studio-auth:/?code=1"]),
            Some(Request::StudioLogin("roblox-studio-auth:/?code=1".into()))
        );
        assert_eq!(
            parse(&["-studio", "C:\\my maps\\a.RBXL"]),
            Some(Request::Place("C:\\my maps\\a.RBXL".into()))
        );
        assert_eq!(parse(&["-studio"]), Some(Request::Open(Studio)));
        // nothing from outside may turn into an option for roblox
        assert_eq!(parse(&["a.rbxl", "roblox:", "https://x.com", "-task"]), None);
    }

    #[test]
    fn a_request_survives_the_elevation() {
        let r = Request::Place("C:\\my maps\\a.rbxl".into());
        assert_eq!(r.to_params(), "-studio \"C:\\my maps\\a.rbxl\"");
        assert_eq!(r.launch_args()[2..], ["-localPlaceFile", "C:\\my maps\\a.rbxl"]);
        assert_eq!(Request::Open(Product::Studio).to_params(), "-studio");
    }
}

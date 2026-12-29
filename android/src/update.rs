//! Looks whether there is a new version of ourselves. The release workflow puts
//! version.txt next to the app. `Installer.java` only installs a higher version
//! that is signed with our own key, whatever the file says.

use crate::store::{newer, Answer};

const HOME: &str = "https://github.com/Cheesestrap/Cheesestrap/releases/download/android";

/// Where a file of the newest release is. Builds that try this out look
/// somewhere else.
fn address(file: &str) -> String {
    format!("{}/{file}", option_env!("CHEESE_HOME").unwrap_or(HOME))
}

pub fn apk() -> String {
    address("Cheesestrap.apk")
}

/// The version that is out, when it is newer than this one.
pub fn look(get: impl Fn(&str, &str) -> Answer) -> Option<String> {
    let (200, text) = get(&address("version.txt"), "").ok()? else { return None };
    let version = text.lines().find_map(|line| line.trim().strip_prefix("app="))?;
    newer(version, env!("CARGO_PKG_VERSION")).then(|| version.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_higher_version_is_news() {
        let says = |text: &'static str| {
            look(|url, _| {
                assert_eq!(url, format!("{HOME}/version.txt"));
                Ok((200, text.into()))
            })
        };
        assert_eq!(says("app=999.0.0\nsha256=81ae\n").as_deref(), Some("999.0.0"));
        assert_eq!(says("sha256=81ae\r\napp=999.0.0\r\n").as_deref(), Some("999.0.0"));
        assert_eq!(says(concat!("app=", env!("CARGO_PKG_VERSION"))), None);
        assert_eq!(says("app=0.9.9"), None);
        assert_eq!(says("app=999.0"), None);
        assert_eq!(says("<html>app=999.0.0</html>"), None);
        assert_eq!(look(|_, _| Ok((404, "app=999.0.0".into()))), None);
        assert_eq!(look(|_, _| Err("no internet".into())), None);
    }
}

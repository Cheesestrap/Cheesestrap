//! Discord rich presence over the local pipe the discord app listens on.
//!
//! Small enough to do by hand: every frame is an opcode, a length and json.

use std::fs::File;
use std::io::{Error, Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

/// The Cheesestrap application on discord.com/developers. Public, not a secret.
pub const APP_ID: &str = "1587049949118603326";

const LOGO: &str =
    "https://raw.githubusercontent.com/Cheesestrap/Cheesestrap/main/assets/branding/macncheese-256.png";

const OP_HANDSHAKE: u32 = 0;
const OP_FRAME: u32 = 1;

/// The switch in the settings and in the tray, on unless the user says no.
static ENABLED: AtomicBool = AtomicBool::new(true);

pub fn enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

pub fn set_enabled(on: bool) {
    ENABLED.store(on, Ordering::Relaxed);
}

pub struct Activity {
    pub game: crate::game::GameInfo,
    /// unix milliseconds
    pub since: u64,
}

impl Activity {
    fn to_json(&self) -> Value {
        let g = &self.game;
        let mut v = json!({
            "type": 0,
            "details": fit(&g.name),
            "state": fit(&format!("by {}", g.creator)),
            "timestamps": { "start": self.since },
            "assets": {
                "large_image": g.icon.as_deref().unwrap_or(LOGO),
                "large_text": fit(&g.name),
            },
            "buttons": [{
                "label": "See game page",
                "url": format!("https://www.roblox.com/games/{}", g.root_place),
            }],
        });
        if g.icon.is_some() {
            v["assets"]["small_image"] = json!(LOGO);
            v["assets"]["small_text"] = json!("Cheesestrap");
        }
        v
    }
}

/// Discord drops the whole activity when a text is not 2 to 128 characters.
fn fit(text: &str) -> String {
    let cut: String = text.chars().take(128).collect();
    format!("{cut:<2}")
}

struct Pipe(File);

impl Pipe {
    fn open(app_id: &str) -> Result<Self, Error> {
        let file = (0..10)
            .find_map(|i| {
                File::options()
                    .read(true)
                    .write(true)
                    .open(format!(r"\\.\pipe\discord-ipc-{i}"))
                    .ok()
            })
            .ok_or_else(|| Error::other("discord is not running"))?;
        let mut pipe = Self(file);
        let hello = pipe.call(OP_HANDSHAKE, &json!({ "v": 1, "client_id": app_id }))?;
        if hello["evt"] != "READY" {
            return Err(Error::other(hello.to_string()));
        }
        Ok(pipe)
    }

    /// Sends one frame and reads the answer, discord answers every one.
    fn call(&mut self, op: u32, body: &Value) -> Result<Value, Error> {
        let body = body.to_string();
        let mut frame = Vec::with_capacity(8 + body.len());
        frame.extend(op.to_le_bytes());
        frame.extend((body.len() as u32).to_le_bytes());
        frame.extend(body.as_bytes());
        self.0.write_all(&frame)?;

        let mut head = [0u8; 8];
        self.0.read_exact(&mut head)?;
        let len = u32::from_le_bytes([head[4], head[5], head[6], head[7]]);
        if len > 1 << 20 {
            return Err(Error::other("oversized answer from discord"));
        }
        let mut answer = vec![0u8; len as usize];
        self.0.read_exact(&mut answer)?;
        Ok(serde_json::from_slice(&answer)?)
    }

    fn show(&mut self, activity: Option<&Activity>) -> Result<(), Error> {
        let answer = self.call(
            OP_FRAME,
            &json!({
                "cmd": "SET_ACTIVITY",
                "nonce": "cheesestrap",
                "args": {
                    "pid": std::process::id(),
                    "activity": activity.map(Activity::to_json),
                },
            }),
        )?;
        if answer["evt"] == "ERROR" {
            return Err(Error::other(answer["data"]["message"].to_string()));
        }
        Ok(())
    }
}

/// Shows whatever activity came in last until the sender goes away, and follows
/// the on off switch. Discord may be started late or restarted, so a lost pipe
/// is tried again and a shown activity is repeated now and then.
pub fn run(rx: Receiver<Option<Activity>>) {
    const RETRY: Duration = Duration::from_secs(15);
    const REPEAT: Duration = Duration::from_secs(60);

    let mut pipe: Option<Pipe> = None;
    let mut current: Option<Activity> = None;
    let mut was_on = enabled();
    let mut next = Instant::now();
    loop {
        match rx.recv_timeout(Duration::from_millis(500)) {
            Ok(a) => {
                current = a;
                next = Instant::now();
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        let on = enabled();
        if on != was_on {
            was_on = on;
            next = Instant::now();
        }
        if Instant::now() < next {
            continue;
        }
        let show = current.as_ref().filter(|_| on);
        if show.is_some() && pipe.is_none() {
            pipe = Pipe::open(APP_ID).ok();
        }
        // with nothing to show and no pipe there is nothing to take down either
        let ok = match pipe.as_mut() {
            Some(p) => p.show(show).is_ok(),
            None => show.is_none(),
        };
        if !ok {
            pipe = None;
        }
        next = Instant::now() + if ok { REPEAT } else { RETRY };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texts_fit_what_discord_takes() {
        assert_eq!(fit("a"), "a ");
        assert_eq!(fit("crossroads"), "crossroads");
        assert_eq!(fit(&"é".repeat(300)).chars().count(), 128);
    }
}

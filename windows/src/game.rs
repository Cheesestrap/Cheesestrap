//! The running roblox: when its window is up, what is being played, when it is
//! gone. The game itself is read from roblox's own log file, it tells nobody else.

use std::fs::{self, File};
use std::io::Read;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime};

use crate::discord::{self, Activity};
use crate::product::Product;

/// The game being watched and the tray icon that goes with it. The process
/// outlives its window for as long as that icon is up.
static CURRENT: Mutex<Option<(Arc<Shared>, JoinHandle<()>)>> = Mutex::new(None);

/// What the watcher, the tray and the window know about one running roblox.
pub struct Shared {
    pub pid: u32,
    pub playing: Mutex<Option<GameInfo>>,
    pub gone: AtomicBool,
    pub quit: AtomicBool,
}

impl Shared {
    pub fn done(&self) -> bool {
        self.gone.load(Ordering::Relaxed) || self.quit.load(Ordering::Relaxed)
    }
}

pub struct Game {
    pub started: Instant,
    shared: Arc<Shared>,
}

impl Game {
    /// Takes over a freshly started roblox. For the player that means following
    /// what is played, telling discord and putting up the tray icon, studio is
    /// only followed until its window is up.
    pub fn watch(product: Product, pid: u32) -> Self {
        let shared = Arc::new(Shared {
            pid,
            playing: Mutex::new(None),
            gone: AtomicBool::new(false),
            quit: AtomicBool::new(false),
        });
        let s = shared.clone();
        let alive = move || crate::spawn::is_running(pid, product.exe());
        std::thread::spawn(move || {
            let mut feed = (product == Product::Player).then(|| Feed::new(s.clone()));
            while alive() && !s.done() {
                if let Some(f) = feed.as_mut() {
                    f.tick();
                }
                std::thread::sleep(Duration::from_millis(500));
            }
            if !alive() {
                s.gone.store(true, Ordering::Relaxed);
            }
        });
        let game = Self {
            started: Instant::now(),
            shared: shared.clone(),
        };
        if product == Product::Studio {
            return game;
        }
        let s = shared.clone();
        let tray = std::thread::spawn(move || crate::tray::run(s));
        // a second game from the same window takes the place of the first
        if let Some((old, _)) = CURRENT.lock().unwrap().replace((shared.clone(), tray)) {
            old.quit.store(true, Ordering::Relaxed);
        }
        game
    }

    pub fn gone(&self) -> bool {
        self.shared.gone.load(Ordering::Relaxed)
    }

    pub fn window_up(&self) -> bool {
        window_of(self.shared.pid)
    }
}

/// Keeps the process around for the tray once the window has closed.
pub fn wait_for_game() {
    let current = CURRENT.lock().unwrap().take();
    if let Some((_, tray)) = current {
        let _ = tray.join();
    }
}

/// A self update waits for us to exit, so it cannot wait for the game too.
pub fn stop_waiting() {
    if let Some((shared, _)) = CURRENT.lock().unwrap().as_ref() {
        shared.quit.store(true, Ordering::Relaxed);
    }
}

fn window_of(pid: u32) -> bool {
    use windows_sys::core::BOOL;
    use windows_sys::Win32::Foundation::{HWND, LPARAM};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindowTextLengthW, GetWindowThreadProcessId, IsWindowVisible,
    };

    struct Search {
        pid: u32,
        found: bool,
    }
    unsafe extern "system" fn visit(hwnd: HWND, data: LPARAM) -> BOOL {
        let s = &mut *(data as *mut Search);
        let mut owner = 0;
        GetWindowThreadProcessId(hwnd, &mut owner);
        if owner == s.pid && IsWindowVisible(hwnd) != 0 && GetWindowTextLengthW(hwnd) > 0 {
            s.found = true;
            return 0;
        }
        1
    }
    let mut s = Search { pid, found: false };
    // the callback only runs inside this call, so the pointer stays valid
    unsafe { EnumWindows(Some(visit), &mut s as *mut Search as LPARAM) };
    s.found
}

/// Follows the log and passes changes on to discord.
struct Feed {
    shared: Arc<Shared>,
    since: SystemTime,
    log: Option<File>,
    partial: Vec<u8>,
    tracker: Tracker,
    tx: mpsc::Sender<Option<Activity>>,
}

impl Feed {
    fn new(shared: Arc<Shared>) -> Self {
        let (tx, rx) = mpsc::channel();
        // own thread, a discord that hangs must not keep us from noticing that
        // roblox closed
        std::thread::spawn(move || discord::run(rx));
        Self {
            shared,
            since: SystemTime::now() - Duration::from_secs(5),
            log: None,
            partial: Vec::new(),
            tracker: Tracker::default(),
            tx,
        }
    }

    fn tick(&mut self) {
        if self.log.is_none() {
            self.log = find_log(self.since).and_then(|p| File::open(p).ok());
        }
        let Some(log) = self.log.as_mut() else {
            return;
        };
        let _ = log.read_to_end(&mut self.partial);
        // the last line may still be half written, leave it for the next round
        let Some(end) = self.partial.iter().rposition(|b| *b == b'\n') else {
            return;
        };
        let done: Vec<u8> = self.partial.drain(..=end).collect();
        let mut last = None;
        for line in String::from_utf8_lossy(&done).lines() {
            last = self.tracker.read(line).or(last);
        }
        match last {
            Some(Event::Joined { place, universe }) => {
                let since = SystemTime::now()
                    .duration_since(SystemTime::UNIX_EPOCH)
                    .map_or(0, |d| d.as_millis() as u64);
                let game = universe
                    .or_else(|| universe_of(place))
                    .and_then(|u| game_info(u, true));
                *self.shared.playing.lock().unwrap() = game.clone();
                let _ = self.tx.send(game.map(|game| Activity { game, since }));
            }
            Some(Event::Left) => {
                *self.shared.playing.lock().unwrap() = None;
                let _ = self.tx.send(None);
            }
            None => {}
        }
    }
}

/// The crash handler starts a second later and logs under the player name too,
/// so by age alone its file would win over the one with the game in it.
fn is_player_log(name: &str) -> bool {
    name.contains("_Player_") && !name.contains("CrashHandler")
}

fn find_log(since: SystemTime) -> Option<PathBuf> {
    let dir = dirs::data_local_dir()?.join("Roblox").join("logs");
    fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter(|e| is_player_log(&e.file_name().to_string_lossy()))
        .filter_map(|e| Some((e.metadata().ok()?.created().ok()?, e.path())))
        .filter(|(t, _)| *t >= since)
        .max()
        .map(|(_, p)| p)
}

#[derive(Debug, PartialEq)]
enum Event {
    Joined { place: u64, universe: Option<u64> },
    Left,
}

/// Turns log lines into joins and leaves. A teleport shows up as a leave
/// followed by the next join.
#[derive(Default)]
struct Tracker {
    place: Option<u64>,
    universe: Option<u64>,
    joined: bool,
}

impl Tracker {
    fn read(&mut self, line: &str) -> Option<Event> {
        if line.contains("[FLog::Output] ! Joining game") {
            *self = Self {
                place: number_after(line, "' place "),
                ..Self::default()
            };
        } else if line.contains("[FLog::GameJoinLoadTime] Report game_join_loadtime:") {
            self.universe = number_after(line, "universeid:");
        } else if line.contains("[FLog::Network] Replicator created: ") && !self.joined {
            let place = self.place?;
            self.joined = true;
            return Some(Event::Joined {
                place,
                universe: self.universe,
            });
        } else if line.contains("[FLog::Network] Time to disconnect replication data:")
            || line.contains("[FLog::SingleSurfaceApp] leaveUGCGameInternal")
        {
            let was = self.joined;
            *self = Self::default();
            return was.then_some(Event::Left);
        }
        None
    }
}

fn number_after(text: &str, key: &str) -> Option<u64> {
    let rest = &text[text.find(key)? + key.len()..];
    let end = rest
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(rest.len());
    rest[..end].parse().ok()
}

/// The place a website launch url points at. The interesting part is a url
/// inside the url, so the equals sign is usually escaped.
pub fn place_in_url(url: &str) -> Option<u64> {
    let url = url.to_ascii_lowercase();
    number_after(&url, "placeid%3d").or_else(|| number_after(&url, "placeid="))
}

#[derive(Debug, Clone)]
pub struct GameInfo {
    pub name: String,
    pub creator: String,
    pub root_place: u64,
    pub icon: Option<String>,
}

pub fn game_at(place: u64) -> Option<GameInfo> {
    game_info(universe_of(place)?, false)
}

fn universe_of(place: u64) -> Option<u64> {
    get(&format!(
        "https://apis.roblox.com/universes/v1/places/{place}/universe"
    ))?["universeId"]
        .as_u64()
}

fn game_info(universe: u64, with_icon: bool) -> Option<GameInfo> {
    let v = get(&format!(
        "https://games.roblox.com/v1/games?universeIds={universe}"
    ))?;
    let g = &v["data"][0];
    let icon = with_icon
        .then(|| {
            get(&format!(
                "https://thumbnails.roblox.com/v1/games/icons?universeIds={universe}\
                 &returnPolicy=PlaceHolder&size=512x512&format=Png&isCircular=false"
            ))
        })
        .flatten()
        .and_then(|v| Some(v["data"][0]["imageUrl"].as_str()?.to_string()))
        // empty while roblox still draws it, and discord refuses that
        .filter(|url| url.starts_with("https://"));
    Some(GameInfo {
        name: g["name"].as_str()?.to_string(),
        creator: g["creator"]["name"].as_str().unwrap_or("unknown").to_string(),
        root_place: g["rootPlaceId"].as_u64()?,
        icon,
    })
}

/// Asks twice, a game is only looked up once and a hiccup would leave it without
/// a name until the next one.
fn get(url: &str) -> Option<serde_json::Value> {
    let ask = || {
        let res = crate::net::client().get(url).send().ok()?;
        res.error_for_status().ok()?.json().ok()
    };
    ask().or_else(|| {
        std::thread::sleep(Duration::from_secs(1));
        ask()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_log_tells_joins_and_leaves() {
        let mut t = Tracker::default();
        let join = "2026-12-28T10:00:00.000Z,1.0,1a2b,6 [FLog::Output] ! Joining game '01234567-89ab-cdef-0123-456789abcdef' place 1818 at 10.0.0.1";
        let load = "x [FLog::GameJoinLoadTime] Report game_join_loadtime: placeid:1818, universeid:13058, referral_page:x, userid:1, ";
        let up = "x [FLog::Network] Replicator created: 1";
        let bye = "x [FLog::Network] Time to disconnect replication data: 0.1";

        assert_eq!(t.read(up), None, "no place known yet");
        assert_eq!(t.read(join), None);
        assert_eq!(t.read(load), None);
        assert_eq!(
            t.read(up),
            Some(Event::Joined {
                place: 1818,
                universe: Some(13058)
            })
        );
        assert_eq!(t.read(up), None, "only once per game");
        assert_eq!(t.read(bye), Some(Event::Left));
        assert_eq!(t.read(bye), None);

        // the universe line can be missing, then the place has to do
        t.read(join);
        assert_eq!(
            t.read(up),
            Some(Event::Joined {
                place: 1818,
                universe: None
            })
        );
    }

    #[test]
    fn the_crash_handler_log_is_not_the_game() {
        assert!(is_player_log("0.751.0.7511605_20261228T111000Z_Player_0564C_last.log"));
        assert!(!is_player_log(
            "0.751.0.7511605_20261228T111001Z_Player_1123C_CrashHandler_last.log"
        ));
        assert!(!is_player_log("0.751.0.7511605_20261228T110811Z_Studio_D8C18_last.log"));
    }

    #[test]
    fn finds_the_place_in_a_launch_url() {
        let web = "roblox-player:1+launchmode:play+gameinfo:x+placelauncherurl:https%3A%2F%2Fwww.roblox.com%2FGame%2FPlaceLauncher.ashx%3Frequest%3DRequestGame%26placeId%3D1818%26isPlayTogetherGame%3Dfalse";
        assert_eq!(place_in_url(web), Some(1818));
        assert_eq!(place_in_url("roblox://placeId=42"), Some(42));
        assert_eq!(place_in_url("roblox-player:1+launchmode:app"), None);
    }
}

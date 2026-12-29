use std::process::Child;
use std::sync::mpsc::{Receiver, Sender};
use std::thread;
use std::time::{Duration, Instant};

use crate::flags::Graphics;
use crate::ui::Setting;
use crate::{desktop, mocktail};

pub const MENU_GRAPHICS: usize = 1;
pub const MENU_SETTINGS: usize = 2;
pub const MENU_QUIT: usize = 3;

/// How long the remove row stays armed after the first press.
const CONFIRM_WINDOW: Duration = Duration::from_secs(6);

/// Mocktail brings its own windows for everything after this. One that cannot
/// start at all is gone long before.
const SETTLED: Duration = Duration::from_secs(8);

#[derive(Clone, Copy, PartialEq)]
pub enum Focus {
    Menu,
    Content,
}

pub enum WorkerMsg {
    Log(String),
    Latest(Result<String, String>),
    /// percent of the running download
    Progress(u8),
    Installed(String),
    Launched(Result<Child, String>),
    Removed(Result<(), String>),
}

#[derive(serde::Serialize, serde::Deserialize)]
#[serde(default)]
struct Saved {
    show_hints: bool,
    discord: bool,
    graphics: Graphics,
}

impl Default for Saved {
    fn default() -> Self {
        Self {
            show_hints: true,
            discord: true,
            graphics: Graphics::default(),
        }
    }
}

fn settings_path() -> Option<std::path::PathBuf> {
    dirs::config_dir().map(|d| d.join("cheesestrap").join("settings.json"))
}

fn load_saved() -> Saved {
    settings_path()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

pub struct App {
    pub focus: Focus,
    pub using_keyboard: bool,
    pub menu_idx: usize,
    pub action_idx: usize,
    pub settings_idx: usize,
    pub show_hints: bool,
    pub discord: bool,
    pub graphics: Graphics,
    /// Whether roblox links open this program.
    pub links: bool,
    /// From pressing play until mocktail has settled, shows the splash.
    pub launching: bool,
    pub child: Option<Child>,
    launched_at: Instant,
    pub close_at: Option<Instant>,
    pub log_view_end: Option<usize>,
    pub hover: Option<(u8, usize)>,
    /// The link the browser started us with.
    pub request: Option<String>,
    /// Versions of mocktail.
    pub installed: Option<String>,
    pub latest: Option<String>,
    pub log: Vec<String>,
    logged_pct: u8,
    pub busy: bool,
    pub ctx_close_requested: bool,
    /// Set by the first press on remove, the second one goes through.
    remove_armed: Option<Instant>,
    /// Share of the running download, for the bar on the splash.
    pub progress: Option<f32>,
    tx: Sender<WorkerMsg>,
    rx: Receiver<WorkerMsg>,
}

impl App {
    pub fn new(tx: Sender<WorkerMsg>, rx: Receiver<WorkerMsg>) -> Self {
        let saved = load_saved();
        Self {
            focus: Focus::Menu,
            using_keyboard: false,
            menu_idx: 0,
            action_idx: 0,
            settings_idx: 0,
            show_hints: saved.show_hints,
            discord: saved.discord,
            graphics: saved.graphics,
            links: desktop::registered(),
            launching: false,
            child: None,
            launched_at: Instant::now(),
            close_at: None,
            log_view_end: None,
            hover: None,
            request: None,
            installed: mocktail::installed(),
            latest: None,
            log: vec!["welcome to Cheesestrap.".to_string()],
            logged_pct: 0,
            busy: false,
            ctx_close_requested: false,
            remove_armed: None,
            progress: None,
            tx,
            rx,
        }
    }

    /// The rows of the open page, `None` for the one about roblox.
    pub fn settings(&self) -> Option<&'static [Setting]> {
        match self.menu_idx {
            MENU_GRAPHICS => Some(&Setting::GRAPHICS),
            MENU_SETTINGS => Some(&Setting::GENERAL),
            _ => None,
        }
    }

    /// Switches the page. Each starts at its top, they are not equally long.
    pub fn open_page(&mut self, idx: usize) {
        if self.menu_idx != idx {
            self.settings_idx = 0;
        }
        self.menu_idx = idx;
    }

    fn save(&mut self) {
        let saved = Saved {
            show_hints: self.show_hints,
            discord: self.discord,
            graphics: self.graphics,
        };
        let Some(path) = settings_path() else {
            return;
        };
        let written = std::fs::create_dir_all(path.parent().expect("has a folder"))
            .and_then(|()| std::fs::write(&path, serde_json::to_string_pretty(&saved)?));
        if let Err(e) = written {
            self.push_log(format!("saving the settings failed: {e}"));
        }
    }

    /// `back` goes the other way through the ones with more than two choices.
    pub fn press_setting(&mut self, setting: Setting, back: bool) {
        match setting {
            Setting::Msaa => self.graphics.turn_msaa(back),
            Setting::Grass => self.graphics.hide_grass = !self.graphics.hide_grass,
            Setting::OpenGl => self.graphics.opengl = !self.graphics.opengl,
            Setting::Discord => self.discord = !self.discord,
            Setting::Hints => self.show_hints = !self.show_hints,
            Setting::Links => return self.turn_links(),
            Setting::Remove => return self.remove(),
        }
        self.save();
    }

    fn turn_links(&mut self) {
        let (res, done) = if self.links {
            (desktop::unregister(), "roblox links are left alone now.")
        } else {
            (desktop::register(), "roblox links open Cheesestrap now.")
        };
        match res {
            Ok(()) => self.push_log(done),
            Err(e) => self.push_log(format!("changing the links failed: {e}")),
        }
        self.links = desktop::registered();
    }

    /// Whether the next press on remove really does it.
    pub fn remove_confirming(&self) -> bool {
        self.remove_armed.is_some_and(|t| t.elapsed() < CONFIRM_WINDOW)
    }

    fn remove(&mut self) {
        if self.busy {
            return;
        }
        if !self.remove_confirming() {
            self.remove_armed = Some(Instant::now());
            return;
        }
        self.remove_armed = None;
        self.busy = true;
        let tx = self.tx.clone();
        thread::spawn(move || {
            let _ = tx.send(WorkerMsg::Removed(mocktail::remove()));
        });
    }

    pub fn push_log(&mut self, line: impl Into<String>) {
        self.log.push(line.into());
        if self.log.len() > 500 {
            let n = self.log.len() - 500;
            self.log.drain(..n);
            if let Some(end) = self.log_view_end.as_mut() {
                *end = end.saturating_sub(n);
            }
        }
    }

    pub fn scroll_log(&mut self, up_lines: i32) {
        let len = self.log.len() as i32;
        let end = self.log_view_end.unwrap_or(self.log.len()) as i32 - up_lines;
        self.log_view_end = (end < len).then(|| end.max(1) as usize);
    }

    pub fn refresh_versions(&mut self) {
        if self.busy {
            return;
        }
        self.busy = true;
        let tx = self.tx.clone();
        thread::spawn(move || {
            let _ = tx.send(WorkerMsg::Latest(mocktail::latest().map(|r| r.version)));
        });
    }

    pub fn play_label(&self) -> &'static str {
        match (&self.installed, &self.latest) {
            _ if self.busy => "working",
            (None, _) => "install",
            (Some(a), Some(b)) if a != b => "update",
            _ => "play",
        }
    }

    /// Gets mocktail if it is missing or old, then starts it.
    pub fn run(&mut self, link: Option<String>) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.launching = true;
        self.child = None;
        self.logged_pct = 0;
        let tx = self.tx.clone();
        let (graphics, discord) = (self.graphics, self.discord);
        thread::spawn(move || {
            let send = |msg| {
                let _ = tx.send(msg);
            };
            send(WorkerMsg::Log("checking for updates...".into()));
            let version = match ready(&tx) {
                Ok(v) => v,
                Err(e) => return send(WorkerMsg::Launched(Err(e))),
            };
            send(WorkerMsg::Installed(version.clone()));
            send(WorkerMsg::Launched(mocktail::launch(
                &version,
                link.as_deref(),
                &graphics,
                discord,
            )));
        });
    }

    /// Leaves once mocktail stands on its own feet, or says why it does not.
    pub fn follow_launch(&mut self) {
        let Some(child) = self.child.as_mut() else {
            return;
        };
        match child.try_wait() {
            Ok(Some(status)) if status.success() => {
                self.child = None;
                self.launching = false;
                self.push_log("roblox was closed.");
            }
            Ok(Some(_)) => {
                let why = mocktail::last_error().unwrap_or_else(|| "it did not say why.".into());
                self.launch_failed(format!("mocktail closed right away: {why}"));
            }
            _ if self.launched_at.elapsed() >= SETTLED && self.close_at.is_none() => {
                self.close_at = Some(Instant::now());
            }
            _ => {}
        }
    }

    /// Back to the full window, where the log says what went wrong.
    fn launch_failed(&mut self, why: String) {
        self.busy = false;
        self.launching = false;
        self.child = None;
        self.menu_idx = 0;
        self.push_log(format!("launch failed: {why}"));
        // a launch from the website skips this at the start
        if self.latest.is_none() {
            self.refresh_versions();
        }
    }

    pub fn drain(&mut self) {
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                WorkerMsg::Log(line) => self.push_log(line),
                WorkerMsg::Latest(res) => {
                    self.busy = false;
                    match res {
                        Ok(v) => {
                            self.latest = Some(v);
                            self.push_log("version info refreshed.");
                        }
                        Err(e) => self.push_log(format!("version check failed: {e}")),
                    }
                }
                WorkerMsg::Progress(pct) => {
                    self.progress = Some(f32::from(pct) / 100.0);
                    if pct < 100 && pct / 25 > self.logged_pct / 25 {
                        self.logged_pct = pct;
                        self.push_log(format!("downloaded {pct}%..."));
                    }
                }
                WorkerMsg::Installed(version) => {
                    self.progress = None;
                    self.push_log(format!("ready: mocktail {version}"));
                    self.installed = Some(version);
                }
                WorkerMsg::Launched(Ok(child)) => {
                    self.busy = false;
                    self.launched_at = Instant::now();
                    self.child = Some(child);
                    self.push_log("mocktail launched. the first start gets roblox and takes a while.");
                }
                WorkerMsg::Launched(Err(e)) => self.launch_failed(e),
                WorkerMsg::Removed(res) => {
                    self.busy = false;
                    self.installed = mocktail::installed();
                    self.push_log(match res {
                        Ok(()) => "mocktail is gone.".to_string(),
                        Err(e) => format!("removing mocktail failed: {e}"),
                    });
                }
            }
        }
        if !self.busy {
            self.progress = None;
        }
    }
}

/// Makes sure there is a mocktail and returns its version. One we already have
/// beats not playing when github cannot be reached.
fn ready(tx: &Sender<WorkerMsg>) -> Result<String, String> {
    let have = mocktail::installed();
    let get = || {
        let latest = mocktail::latest()?;
        if have.as_deref() != Some(latest.version.as_str()) {
            let _ = tx.send(WorkerMsg::Log(format!("downloading mocktail {}...", latest.version)));
            mocktail::install(&latest, tx)?;
        }
        Ok(latest.version)
    };
    get().or_else(|e: String| match &have {
        Some(v) => {
            let _ = tx.send(WorkerMsg::Log(format!("update failed, using mocktail {v}: {e}")));
            Ok(v.clone())
        }
        None => Err(e),
    })
}

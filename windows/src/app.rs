use std::sync::mpsc::{Receiver, Sender};
use std::thread;

use crate::flags::Graphics;
use crate::product::{Product, Request};
use crate::roblox;
use crate::ui::Setting;

/// Where the pages are in the menu, the two products come first.
pub const MENU_GRAPHICS: usize = 2;
pub const MENU_EXPERIMENTAL: usize = 3;
pub const MENU_SETTINGS: usize = 4;
pub const MENU_QUIT: usize = 5;

/// What is installed and what roblox currently ships.
#[derive(Default, Clone)]
pub struct Versions {
    pub installed: Option<String>,
    pub latest: Option<String>,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Focus {
    Menu,
    Content,
}

pub enum WorkerMsg {
    Log(String),
    Versions {
        player: Versions,
        studio: Versions,
    },
    Progress {
        done: u64,
        total: u64,
    },
    /// Client is in place, the launch follows.
    Installed(String),
    InstallFailed(String),
    /// Name of the game the website launch is for.
    Joining(String),
    /// `None` when there is no window to wait for.
    Launched(Result<Option<crate::game::Game>, String>),
    Uninstalled(Vec<String>),
    WebviewFixed(Vec<String>),
    /// `Ok(None)` means already up to date.
    UpdateCheck(Result<Option<crate::update::Release>, String>),
    UpdateDownloaded(Result<std::path::PathBuf, String>),
}

#[derive(serde::Serialize, serde::Deserialize)]
struct SavedSettings {
    #[serde(default)]
    logs_to_file: bool,
    #[serde(default = "default_true")]
    show_hints: bool,
    #[serde(default = "default_true")]
    discord: bool,
    #[serde(default)]
    graphics: Graphics,
    /// The experimental page. All off until asked for.
    #[serde(default)]
    account_access: bool,
    #[serde(default)]
    better_matchmaking: bool,
    #[serde(default)]
    better_matchmaking_random: bool,
}

impl Default for SavedSettings {
    fn default() -> Self {
        Self {
            logs_to_file: false,
            show_hints: true,
            discord: true,
            graphics: Graphics::default(),
            account_access: false,
            better_matchmaking: false,
            better_matchmaking_random: false,
        }
    }
}

fn default_true() -> bool {
    true
}

/// How often a window left open asks again.
const CHECK_INTERVAL: std::time::Duration = std::time::Duration::from_secs(30 * 60);

/// How long the uninstall row stays armed after the first press.
const CONFIRM_WINDOW: std::time::Duration = std::time::Duration::from_secs(6);

fn settings_path() -> Option<std::path::PathBuf> {
    crate::roblox::app_base_dir().map(|d| d.join("settings.json"))
}

fn load_saved() -> SavedSettings {
    settings_path()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

fn save_settings(app: &App) {
    let s = SavedSettings {
        logs_to_file: app.logs_to_file,
        show_hints: app.show_hints,
        discord: crate::discord::enabled(),
        graphics: app.graphics,
        account_access: app.account_access,
        better_matchmaking: app.better_matchmaking,
        better_matchmaking_random: app.better_matchmaking_random,
    };
    write_saved(&s);
}

/// Saves the discord switch alone, for the tray where no app is around.
pub fn store_presence() {
    let mut s = load_saved();
    s.discord = crate::discord::enabled();
    write_saved(&s);
}

fn write_saved(s: &SavedSettings) {
    let Some(p) = settings_path() else {
        return;
    };
    if let Ok(text) = serde_json::to_string_pretty(s) {
        let _ = std::fs::write(p, text);
    }
}

pub struct App {
    pub focus: Focus,
    pub using_keyboard: bool,
    pub logged_pct: u64,
    pub menu_idx: usize,
    pub action_idx: usize,
    pub settings_idx: usize,
    pub logs_to_file: bool,
    pub show_hints: bool,
    pub graphics: Graphics,
    pub account_access: bool,
    pub better_matchmaking: bool,
    pub better_matchmaking_random: bool,
    /// From pressing play until the roblox window is up, shows the splash.
    pub launching: bool,
    pub joining: Option<String>,
    pub game: Option<crate::game::Game>,
    pub close_at: Option<std::time::Instant>,
    pub can_uninstall: bool,
    pub webview_ok: bool,
    pub log_view_end: Option<usize>,
    pub hover: Option<(u8, usize)>,
    pub request: Option<Request>,
    /// What the splash is about.
    pub launching_what: Product,
    pub player: Versions,
    pub studio: Versions,
    pub log: Vec<String>,
    pub busy: bool,
    pub ctx_close_requested: bool,
    /// A newer Cheesestrap on github, waiting for a decision.
    pub update: Option<crate::update::Release>,
    /// Set once the user said yes, drives the updating overlay.
    pub updating: bool,
    pub update_pct: u8,
    /// The notice box in grid cells, so egui can drop the logo into it.
    pub notice_rect: Option<(u16, u16, u16, u16)>,
    /// When the last update check started, `None` before the first one.
    pub checked_at: Option<std::time::Instant>,
    /// A check is on its way, so a second one would only double the answer.
    pub checking: bool,
    /// How the last check went, for the settings row.
    pub check_note: &'static str,
    /// Set by the first press on uninstall, the second one goes through.
    pub uninstall_armed: Option<std::time::Instant>,
    /// Share of the running download, for the bar under the title.
    pub progress: Option<f32>,
    pub tx: Sender<WorkerMsg>,
    pub rx: Receiver<WorkerMsg>,
}

impl App {
    pub fn new(tx: Sender<WorkerMsg>, rx: Receiver<WorkerMsg>) -> Self {
        let saved = load_saved();
        crate::discord::set_enabled(saved.discord);
        Self {
            focus: Focus::Menu,
            using_keyboard: false,
            logged_pct: 0,
            menu_idx: 0,
            action_idx: 0,
            settings_idx: 0,
            logs_to_file: saved.logs_to_file,
            show_hints: saved.show_hints,
            graphics: saved.graphics,
            account_access: saved.account_access,
            better_matchmaking: saved.better_matchmaking,
            better_matchmaking_random: saved.better_matchmaking_random,
            launching: false,
            joining: None,
            game: None,
            close_at: None,
            can_uninstall: roblox::anything_installed(),
            webview_ok: matches!(roblox::webview2_state(), roblox::Webview2State::Ok(_)),
            log_view_end: None,
            hover: None,
            request: None,
            launching_what: Product::Player,
            player: Versions::default(),
            studio: Versions::default(),
            log: vec![
                "welcome to Cheesestrap.".to_string(),
                App::webview2_summary(),
            ],
            busy: false,
            ctx_close_requested: false,
            update: None,
            updating: false,
            update_pct: 0,
            notice_rect: None,
            checked_at: None,
            checking: false,
            check_note: "",
            uninstall_armed: None,
            progress: None,
            tx,
            rx,
        }
    }

    /// The rows of the open page, `None` for the ones about a product.
    pub fn settings(&self) -> Option<&'static [Setting]> {
        match self.menu_idx {
            MENU_GRAPHICS => Some(&Setting::GRAPHICS),
            MENU_EXPERIMENTAL => Some(&Setting::EXPERIMENTAL),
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

    /// The product the open page is about.
    pub fn page(&self) -> Product {
        if self.menu_idx == 1 {
            Product::Studio
        } else {
            Product::Player
        }
    }

    pub fn versions(&self, product: Product) -> &Versions {
        match product {
            Product::Player => &self.player,
            Product::Studio => &self.studio,
        }
    }

    pub fn save(&self) {
        save_settings(self);
    }

    pub fn refresh_flags(&mut self) {
        self.can_uninstall = roblox::anything_installed();
        self.webview_ok = matches!(roblox::webview2_state(), roblox::Webview2State::Ok(_));
    }

    /// `back` goes the other way through the ones with more than two choices.
    pub fn press_setting(&mut self, setting: Setting, back: bool) {
        let g = &mut self.graphics;
        match setting {
            Setting::Discord => crate::discord::set_enabled(!crate::discord::enabled()),
            Setting::Logs => {
                self.logs_to_file = !self.logs_to_file;
                if self.logs_to_file {
                    self.push_log("file logging on. check the logs folder next to the app.");
                }
            }
            Setting::Msaa => g.turn_msaa(back),
            Setting::Grass => g.hide_grass = !g.hide_grass,
            Setting::Scaling => g.ignore_scaling = !g.ignore_scaling,
            Setting::AltEnter => g.alt_enter = !g.alt_enter,
            Setting::Hints => self.show_hints = !self.show_hints,
            Setting::AccountAccess => {
                self.account_access = !self.account_access;
                if self.account_access {
                    self.push_log("account access on: the roblox login cookie is read in memory only, and only ever sent to roblox.com.");
                }
            }
            Setting::BetterMatchmaking => {
                self.better_matchmaking = !self.better_matchmaking;
            }
            Setting::BetterRandom => {
                self.better_matchmaking_random = !self.better_matchmaking_random;
            }
            Setting::Update => return self.check_update(),
            Setting::Webview => return self.repair_webview2(),
            Setting::Uninstall => return self.uninstall_roblox(),
        }
        self.save();
    }

    /// Whether the next press on uninstall really does it.
    pub fn uninstall_confirming(&self) -> bool {
        self.uninstall_armed
            .is_some_and(|t| t.elapsed() < CONFIRM_WINDOW)
    }

    /// Wipes roblox on the second press, the first one only arms the row.
    pub fn uninstall_roblox(&mut self) {
        if self.busy {
            return;
        }
        if !self.uninstall_confirming() {
            self.uninstall_armed = Some(std::time::Instant::now());
            return;
        }
        self.uninstall_armed = None;
        self.busy = true;
        self.push_log("uninstalling everything roblox...");
        let tx = self.tx.clone();
        thread::spawn(move || {
            let _ = tx.send(WorkerMsg::Uninstalled(roblox::uninstall()));
        });
    }

    /// Kills the stale edge update keys that point at a folder edge deleted,
    /// so a reinstall is not mistaken for an up to date runtime.
    fn clear_stale_webview_keys() -> usize {
        use winreg::RegKey;
        let mut n = 0;
        for (hive, sub) in roblox::wv2_client_keys() {
            let hk = RegKey::predef(hive);
            // only drop it when the folder it names is really gone, never a
            // working install
            let Ok(key) = hk.open_subkey(&sub) else {
                continue;
            };
            let location = key.get_value::<String, _>("location").unwrap_or_default();
            let version = key.get_value::<String, _>("pv").unwrap_or_default();
            if location.is_empty() || roblox::wv2_files_exist(&location, &version) {
                continue;
            }
            if hk.delete_subkey_all(&sub).is_ok() {
                n += 1;
            }
        }
        n
    }

    /// Downloads and installs the webview2 runtime, after wiping any stale
    /// registration that would make roblox think it is already there.
    pub fn repair_webview2(&mut self) {
        if self.busy {
            return;
        }
        self.busy = true;
        let tx = self.tx.clone();
        thread::spawn(move || {
            match Self::clear_stale_webview_keys() {
                0 => {
                    let _ = tx.send(WorkerMsg::Log(
                        "no stale webview2 registration found.".to_string(),
                    ));
                }
                n => {
                    let _ = tx.send(WorkerMsg::Log(format!(
                        "cleared {n} stale webview2 registration(s)."
                    )));
                }
            }
            match roblox::install_webview2_runtime(&tx) {
                Ok(lines) => {
                    let _ = tx.send(WorkerMsg::WebviewFixed(lines));
                }
                Err(e) => {
                    let _ = tx.send(WorkerMsg::WebviewFixed(vec![format!(
                        "repair failed: {e}"
                    )]));
                }
            }
        });
    }

    /// One line describing the runtime, for the settings row and the log.
    pub fn webview2_summary() -> String {
        match roblox::webview2_state() {
            roblox::Webview2State::Ok(v) if v.is_empty() => "webview2 runtime: installed".to_string(),
            roblox::Webview2State::Ok(v) => format!("webview2 runtime: {v}"),
            roblox::Webview2State::Missing => {
                "webview2 runtime: not installed, roblox will ask for it".to_string()
            }
            roblox::Webview2State::Broken {
                version,
                location,
            } => {
                let v = if version.is_empty() {
                    "unknown".to_string()
                } else {
                    version
                };
                let l = if location.is_empty() {
                    "an empty path".to_string()
                } else {
                    location
                };
                format!("webview2 runtime: broken, {v} registered but {l} is gone")
            }
        }
    }

    /// Asks github whether a newer release is out. Runs on its own thread and
    /// never blocks the ui, a slow or blocked github just means no popup.
    pub fn check_update(&mut self) {
        if self.updating || self.checking {
            return;
        }
        self.checked_at = Some(std::time::Instant::now());
        if !crate::update::can_self_update() {
            self.check_note = "only for installed copies";
            self.push_log("not an installed copy, skipping the Cheesestrap update check.");
            return;
        }
        self.checking = true;
        let tx = self.tx.clone();
        thread::spawn(move || {
            let _ = tx.send(WorkerMsg::UpdateCheck(crate::update::check()));
        });
    }

    /// Repeats the check for a window that stays open. Called every frame.
    pub fn check_update_if_due(&mut self) {
        let due = self
            .checked_at
            .is_none_or(|t| t.elapsed() >= CHECK_INTERVAL);
        if due && self.update.is_none() && crate::update::can_self_update() {
            self.check_update();
        }
    }

    /// The update screen owns the window, but never over a download or a game
    /// that is about to start. It shows up as soon as that is done.
    pub fn update_screen(&self) -> bool {
        self.updating || (self.update.is_some() && !self.busy && !self.launching)
    }

    /// Lets the user back into the app after a failed update. The update screen
    /// has no way past it, so staying there would lock them out of playing.
    fn update_failed(&mut self, why: String) {
        self.updating = false;
        self.update = None;
        self.push_log(why);
    }

    fn offer_update(&mut self, rel: crate::update::Release) {
        self.push_log(format!(
            "Cheesestrap {} is available, you have {}.",
            rel.version,
            crate::update::current()
        ));
        self.update = Some(rel);
    }

    /// The user pressed update: pull the setup and hand the install over.
    pub fn apply_update(&mut self) {
        if self.updating {
            return;
        }
        let Some(release) = self.update.clone() else {
            return;
        };
        self.updating = true;
        crate::game::stop_waiting();
        self.update_pct = 0;
        self.push_log(format!(
            "updating to Cheesestrap {}...",
            release.version
        ));
        let tx = self.tx.clone();
        thread::spawn(move || {
            let r = crate::update::download(&release, &tx);
            let _ = tx.send(WorkerMsg::UpdateDownloaded(r));
        });
    }

    pub fn push_log(&mut self, line: impl Into<String>) {
        let line = line.into();
        self.log.push(line.clone());
        if self.log.len() > 500 {
            let n = self.log.len() - 500;
            self.log.drain(..n);
            if let Some(end) = self.log_view_end.as_mut() {
                *end = end.saturating_sub(n);
            }
        }
        if self.logs_to_file {
            append_log_file(&line);
        }
    }

    pub fn scroll_log(&mut self, up_lines: i32) {
        let len = self.log.len() as i32;
        let mut end = self.log_view_end.unwrap_or(self.log.len()) as i32;
        end -= up_lines;
        if end >= len {
            self.log_view_end = None;
        } else {
            self.log_view_end = Some(end.max(1) as usize);
        }
    }

    pub fn refresh_versions(&mut self) {
        if self.busy {
            return;
        }
        self.busy = true;
        let tx = self.tx.clone();
        thread::spawn(move || {
            let look = |product| {
                let latest = roblox::fetch_latest_guid(product).ok();
                let installed = latest
                    .clone()
                    .filter(|g| roblox::client_ok(product, g))
                    .or_else(|| roblox::latest_installed(product));
                Versions { installed, latest }
            };
            let _ = tx.send(WorkerMsg::Versions {
                player: look(Product::Player),
                studio: look(Product::Studio),
            });
        });
    }

    pub fn play_label(&self) -> &'static str {
        if self.busy {
            return "working";
        }
        let product = self.page();
        let open = match product {
            Product::Player => "play",
            Product::Studio => "open studio",
        };
        let v = self.versions(product);
        match (&v.installed, &v.latest) {
            (Some(a), Some(b)) if a == b => {
                if roblox::client_ok(product, a) {
                    open
                } else {
                    "update"
                }
            }
            (None, Some(_)) => "install",
            (Some(_), Some(_)) => "update",
            _ => open,
        }
    }

    /// The button on the open page.
    pub fn play(&mut self) {
        self.run(Request::Open(self.page()));
    }

    pub fn run(&mut self, request: Request) {
        let product = request.product();
        if self.busy {
            return;
        }
        self.busy = true;
        self.launching = true;
        self.launching_what = product;
        self.game = None;
        self.joining = None;
        self.logged_pct = 0;
        let tx = self.tx.clone();
        // only decoration, so it must not hold up the launch
        if let Some(place) = match &request {
            Request::Url(Product::Player, url) => crate::game::place_in_url(url),
            _ => None,
        } {
            let tx = tx.clone();
            thread::spawn(move || {
                if let Some(g) = crate::game::game_at(place) {
                    let _ = tx.send(WorkerMsg::Joining(g.name));
                }
            });
        }
        let args = request.launch_args();
        let graphics = self.graphics;
        let better_matchmaking = self.better_matchmaking;
        let matchmaking_random = self.better_matchmaking_random;
        let account_access = self.account_access;
        thread::spawn(move || {
            let _ = tx.send(WorkerMsg::Log("checking for updates...".to_string()));
            let latest = match roblox::fetch_latest_guid(product) {
                Ok(g) => g,
                Err(e) => {
                    // a complete client we already have beats not playing
                    let Some(g) = roblox::latest_installed(product)
                        .filter(|g| roblox::client_ok(product, g))
                    else {
                        let _ = tx.send(WorkerMsg::InstallFailed(format!(
                            "version check failed: {e}"
                        )));
                        return;
                    };
                    let _ = tx.send(WorkerMsg::Log(format!(
                        "version check failed, using the installed client: {e}"
                    )));
                    g
                }
            };
            if !roblox::client_ok(product, &latest) {
                let _ = tx.send(WorkerMsg::Log(format!("updating to {latest}...")));
                if let Err(e) = roblox::download_client(product, &latest, &tx) {
                    let _ = tx.send(WorkerMsg::InstallFailed(e));
                    return;
                }
                // the first studio brings its links and place files along
                roblox::register_protocols();
                let _ = tx.send(WorkerMsg::Installed(latest.clone()));
            }
            if let Err(e) = roblox::ensure_loader_dll(&latest, &tx) {
                let _ = tx.send(WorkerMsg::Launched(Err(format!(
                    "webview2 loader failed: {e}"
                ))));
                return;
            }
            // studio takes other flags and has its own editor for them
            if product == Product::Player {
                if let Err(e) = roblox::apply_graphics(&latest, &graphics) {
                    let _ = tx.send(WorkerMsg::Log(format!("graphics settings failed: {e}")));
                }
            }
            // better matchmaking names a nearby server in the launch url
            // itself. a launch that already chose a server is left alone.
            let mut args = args;
            if better_matchmaking && product == Product::Player {
                if let Request::Url(_, url) = &request {
                    let url = crate::matchmaking::rewrite(
                        url,
                        matchmaking_random,
                        account_access,
                        &tx,
                    );
                    args = vec![url];
                }
            }
            // a login only gets passed on to the studio that is already open, the
            // process that does it is gone again before there is a window
            let followed = !matches!(request, Request::StudioLogin(_));
            let _ = tx.send(WorkerMsg::Launched(
                roblox::launch(product, &latest, &args).map(|pid| {
                    followed.then(|| crate::game::Game::watch(product, pid))
                }),
            ));
        });
    }

    /// Trades the splash for the roblox window once that is up.
    pub fn follow_launch(&mut self) {
        let Some(game) = self.game.as_ref().filter(|_| self.launching) else {
            return;
        };
        if game.window_up() || game.started.elapsed().as_secs() >= 45 {
            self.launching = false;
            // stay open when an update is waiting, someone who only ever plays
            // from the website would never get it otherwise
            if self.update.is_none() {
                self.close_at = Some(std::time::Instant::now());
            }
        } else if game.gone() {
            self.launch_failed(format!(
                "launch failed: {} closed before its window came up.",
                self.launching_what.name()
            ));
        }
    }

    /// Back to the full window, where the log says what went wrong.
    fn launch_failed(&mut self, why: String) {
        self.busy = false;
        self.launching = false;
        self.game = None;
        self.menu_idx = match self.launching_what {
            Product::Player => 0,
            Product::Studio => 1,
        };
        self.push_log(why);
        // a website launch skips this at the start
        if self.versions(self.launching_what).latest.is_none() {
            self.refresh_versions();
        }
    }

    fn client_ready(&mut self, guid: String) {
        self.push_log(format!("ready: {guid}"));
        // the launch check may have found a newer build than startup did
        let v = match self.launching_what {
            Product::Player => &mut self.player,
            Product::Studio => &mut self.studio,
        };
        v.latest = Some(guid.clone());
        v.installed = Some(guid);
        self.refresh_flags();
    }

    pub fn drain(&mut self) {
        if !self.busy {
            self.progress = None;
        }
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                WorkerMsg::Log(line) => self.push_log(line),
                WorkerMsg::Versions { player, studio } => {
                    self.player = player;
                    self.studio = studio;
                    self.busy = false;
                    self.refresh_flags();
                    if self.player.latest.is_some() && self.studio.latest.is_some() {
                        self.push_log("version info refreshed.");
                    } else {
                        self.push_log("version check failed, roblox could not be reached.");
                    }
                }
                WorkerMsg::Progress { done, total } => {
                    let Some(pct) = done.checked_mul(100).and_then(|d| d.checked_div(total))
                    else {
                        continue;
                    };
                    if self.updating {
                        self.update_pct = pct.min(100) as u8;
                    } else {
                        self.progress = Some((pct as f32 / 100.0).min(1.0));
                    }
                    // the update screen has its own bar, no need to spam the log
                    if !self.updating && pct < 100 && pct / 25 > self.logged_pct / 25 {
                        self.logged_pct = pct;
                        self.push_log(format!("downloaded {pct}%..."));
                    }
                }
                WorkerMsg::Installed(guid) => self.client_ready(guid),
                WorkerMsg::InstallFailed(e) => self.launch_failed(format!("install failed: {e}")),
                WorkerMsg::Joining(name) => self.joining = Some(name),
                WorkerMsg::Launched(Ok(game)) => {
                    self.busy = false;
                    self.push_log(format!("{} launched. have fun!", self.launching_what.name()));
                    if game.is_none() {
                        self.close_at = Some(std::time::Instant::now());
                    }
                    self.game = game;
                }
                WorkerMsg::Launched(Err(e)) => self.launch_failed(format!("launch failed: {e}")),
                WorkerMsg::Uninstalled(lines) => {
                    self.busy = false;
                    self.player.installed = roblox::latest_installed(Product::Player);
                    self.studio.installed = roblox::latest_installed(Product::Studio);
                    for line in lines {
                        self.push_log(line);
                    }
                    self.refresh_flags();
                }
                WorkerMsg::WebviewFixed(lines) => {
                    self.busy = false;
                    for line in lines {
                        self.push_log(line);
                    }
                    self.push_log(Self::webview2_summary());
                    self.refresh_flags();
                }
                WorkerMsg::UpdateCheck(res) => {
                    self.checking = false;
                    match res {
                        Ok(Some(rel)) => {
                            // too late to leave now, the update comes first
                            self.close_at = None;
                            self.offer_update(rel);
                        }
                        Ok(None) => {
                            self.check_note = "up to date";
                            self.push_log("Cheesestrap is up to date.");
                        }
                        Err(e) => {
                            self.check_note = "failed, see the log";
                            self.push_log(format!("update check failed: {e}"));
                        }
                    }
                }
                WorkerMsg::UpdateDownloaded(Ok(path)) => {
                    match crate::update::spawn_setup(&path) {
                        Ok(()) => {
                            self.update_pct = 100;
                            self.push_log(
                                "setup ready, installing. this window will close.".to_string(),
                            );
                            // linger a beat so the updating state is readable
                            self.close_at = Some(
                                std::time::Instant::now()
                                    + std::time::Duration::from_millis(1400),
                            );
                        }
                        Err(e) => self.update_failed(e),
                    }
                }
                WorkerMsg::UpdateDownloaded(Err(e)) => {
                    self.update_failed(format!("update failed: {e}"));
                }
            }
        }
    }
}

fn utc_now_parts() -> (i32, u32, u32, u32, u32, u32) {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let days = (secs / 86400) as i64;
    let tod = (secs % 86400) as u32;
    let z = days + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = if m <= 2 { y + 1 } else { y } as i32;
    (y, m, d, tod / 3600, (tod % 3600) / 60, tod % 60)
}

fn append_log_file(line: &str) {
    let Some(mut dir) = crate::roblox::app_base_dir().map(|d| d.join("logs")) else {
        return;
    };
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    let (y, m, d, hh, mm, ss) = utc_now_parts();
    dir.push(format!("log-{y}-{m:02}-{d:02}.txt"));
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir)
    {
        let _ = writeln!(f, "[{hh:02}:{mm:02}:{ss:02} UTC] {line}");
    }
}

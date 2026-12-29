use std::sync::mpsc::{channel, Receiver};
use std::time::{Duration, Instant};

use crate::flags::Graphics;
use crate::phone::{Phone, Shizuku, State};
use crate::store::{self, Offer, Verdict};
use crate::update;

/// Shizuku starts a process of its own for writing, old phones take a while.
const PATIENCE: Duration = Duration::from_secs(20);

/// The app can stay open behind others for days, the news should not be as old.
const NEWS: Duration = Duration::from_secs(60 * 60);

/// The internet often comes back a moment after the app was opened.
const RETRY: Duration = Duration::from_secs(15);

/// A question from before the internet came back can hang for minutes.
const STUCK: Duration = Duration::from_secs(45);

#[derive(serde::Serialize, serde::Deserialize, Default)]
#[serde(default)]
struct Saved {
    graphics: Graphics,
}

/// What the stores and roblox said.
pub struct News {
    pub offer: Result<Offer, String>,
    /// about the installed one
    pub verdict: Option<Verdict>,
}

/// The last thing that happened, shown above the play button.
pub enum Note {
    Info(&'static str),
    Bad(String),
}

pub struct App {
    pub phone: Phone,
    pub state: State,
    pub graphics: Graphics,
    /// Roblox already has the settings that were picked.
    pub applied: bool,
    pub note: Option<Note>,
    /// Waiting for shizuku since then, roblox starts afterwards.
    writing: Option<Instant>,
    looked: Option<Instant>,
    /// `None` while they are still being asked.
    pub news: Option<News>,
    asking: Option<Receiver<News>>,
    asked: Instant,
    /// The installed version they were asked about.
    asked_about: Option<String>,
    /// A newer version of ourselves.
    pub newer: Option<String>,
    asking_newer: Option<Receiver<String>>,
    /// What is being installed is ourselves, not roblox.
    pub own: bool,
    /// An update is on its way, roblox starts afterwards.
    then_play: bool,
    pub logo: Option<egui::TextureHandle>,
}

impl App {
    pub fn new(phone: Phone) -> Self {
        let saved: Saved = phone
            .settings_file()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default();
        let mut app = Self {
            phone,
            state: State::default(),
            graphics: saved.graphics,
            applied: true,
            note: None,
            writing: None,
            looked: None,
            news: None,
            asking: None,
            asked: Instant::now(),
            asked_about: None,
            newer: None,
            asking_newer: None,
            own: false,
            then_play: false,
            logo: None,
        };
        app.ask_stores();
        app
    }

    pub fn busy(&self) -> bool {
        self.writing.is_some()
    }

    /// Asks the phone how things are, twice a second.
    pub fn look(&mut self) {
        if self.looked.is_some_and(|t| t.elapsed() < Duration::from_millis(500)) {
            return;
        }
        self.looked = Some(Instant::now());
        match self.phone.state() {
            Ok(state) => self.state = state,
            Err(e) => self.note = Some(Note::Bad(e)),
        }
        self.applied = self.graphics.change(self.phone.flags().as_deref()).is_none();
        match self.state.installed.take() {
            Some(how) if how == "ok" => {
                if std::mem::take(&mut self.then_play) {
                    self.play();
                }
            }
            Some(why) => {
                let what = if self.own { "Cheesestrap was not updated" } else { "roblox was not installed" };
                self.note = Some(Note::Bad(format!("{what}: {why}")));
            }
            None => {}
        }
        if let Some(answer) = self.asking.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.news = Some(answer);
            self.asking = None;
            self.asked = Instant::now();
        }
        if let Some(version) = self.asking_newer.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.newer = Some(version);
        }
        if self.asked_about != self.state.roblox {
            // what they said was about another version
            self.news = None;
            self.ask_stores();
        }
        let wait = match &self.news {
            _ if self.asking.is_some() => STUCK,
            Some(News { offer: Err(_), .. }) => RETRY,
            _ => NEWS,
        };
        // the old answer stays until there is a new one
        if self.asked.elapsed() > wait && self.state.step.is_none() {
            if self.asking.is_some() && self.news.is_none() {
                let offer = Err("they take too long".into());
                self.news = Some(News { offer, verdict: None });
            }
            self.ask_stores();
        }

        let Some(since) = self.writing else { return };
        match self.state.written.take() {
            Some(how) if how == "ok" => {
                self.writing = None;
                self.start_roblox();
            }
            Some(why) => self.play_anyway(&why),
            None if since.elapsed() > PATIENCE => self.play_anyway("shizuku did not answer"),
            None if self.state.shizuku != Shizuku::Ready => self.play_anyway("shizuku stopped"),
            None => {}
        }
    }

    /// Trouble with the settings is no reason not to play.
    fn play_anyway(&mut self, why: &str) {
        self.writing = None;
        self.start_roblox();
        if self.note.is_none() {
            self.note = Some(Note::Bad(format!("the settings were not saved: {why}")));
        }
    }

    pub fn change(&mut self, graphics: Graphics) {
        self.graphics = graphics;
        self.note = None;
        // look at the file again right away
        self.looked = None;
        let Some(path) = self.phone.settings_file() else { return };
        let text = serde_json::to_string(&Saved { graphics }).unwrap_or_default();
        if let Err(e) = std::fs::write(path, text) {
            self.note = Some(Note::Bad(format!("could not remember that: {e}")));
        }
    }

    pub fn play(&mut self) {
        if self.busy() {
            return;
        }
        match self.graphics.change(self.phone.flags().as_deref()) {
            Some(text) if self.state.shizuku == Shizuku::Ready => {
                match self.phone.write_flags(&text) {
                    Ok(()) => {
                        self.writing = Some(Instant::now());
                        self.note = Some(Note::Info("saving the settings..."));
                    }
                    Err(e) => self.play_anyway(&e),
                }
            }
            // without shizuku it is just an updater
            _ => self.start_roblox(),
        }
    }

    /// Looks for a newer roblox and a newer Cheesestrap, in the background.
    pub fn ask_stores(&mut self) {
        let (tx, rx) = channel();
        let get = self.phone.fetcher();
        let State { abi, roblox, .. } = self.phone.state().unwrap_or_default();
        self.asked_about = roblox.clone();
        self.asking = Some(rx);
        self.asked = Instant::now();
        // on their own, roblox should not have to wait for github
        let (tell, newer) = channel();
        let ask = self.phone.fetcher();
        self.asking_newer = Some(newer);
        std::thread::spawn(move || update::look(ask).map(|version| tell.send(version)));
        std::thread::spawn(move || {
            let verdict = roblox.and_then(|version| store::ask_roblox(&get, &version));
            tx.send(News { offer: store::look(&get, &abi), verdict })
        });
    }

    /// The roblox to install, when there is a newer one or none yet.
    pub fn update(&self) -> Option<&Offer> {
        let offer = self.news.as_ref()?.offer.as_ref().ok()?;
        offer.helps(self.state.roblox.as_deref()).then_some(offer)
    }

    /// The big button: installs, updates or just plays.
    pub fn go(&mut self) {
        let Some(url) = self.update().map(|offer| offer.url.clone()) else {
            return self.play();
        };
        self.own = false;
        self.then_play = self.state.roblox.is_some();
        self.tell(|p| p.install(&url));
    }

    pub fn update_self(&mut self) {
        if self.busy() || self.state.step.is_some() {
            return;
        }
        self.own = true;
        self.then_play = false;
        self.tell(|p| p.install_self(&update::apk()));
    }

    /// Tells the phone something and shows when it does not listen.
    pub fn tell(&mut self, f: impl FnOnce(&Phone) -> Result<(), String>) {
        self.note = f(&self.phone).err().map(Note::Bad);
        self.looked = None;
    }

    fn start_roblox(&mut self) {
        self.note = match self.phone.play() {
            Ok(()) => None,
            Err(e) => Some(Note::Bad(format!("roblox did not start: {e}"))),
        };
    }
}

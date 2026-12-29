use std::sync::mpsc::{channel, Receiver};
use std::time::{Duration, Instant};

use crate::flags::Graphics;
use crate::phone::{Phone, Shizuku, State};
use crate::store::{self, Offer};

/// Shizuku starts a process of its own for writing, old phones take a while.
const PATIENCE: Duration = Duration::from_secs(20);

/// The app can stay open behind others for days, the news should not be as old.
const NEWS: Duration = Duration::from_secs(60 * 60);

#[derive(serde::Serialize, serde::Deserialize, Default)]
#[serde(default)]
struct Saved {
    graphics: Graphics,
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
    /// What the stores said, `None` while they are still being asked.
    pub found: Option<Result<Offer, String>>,
    asking: Option<Receiver<Result<Offer, String>>>,
    asked: Instant,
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
            found: None,
            asking: None,
            asked: Instant::now(),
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
            Some(why) => self.note = Some(Note::Bad(format!("roblox was not installed: {why}"))),
            None => {}
        }
        if let Some(answer) = self.asking.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.found = Some(answer);
            self.asking = None;
        }
        if self.asked.elapsed() > NEWS && self.state.step.is_none() {
            self.ask_stores();
        }

        let Some(since) = self.writing else { return };
        match self.state.written.take() {
            Some(how) if how == "ok" => {
                self.writing = None;
                self.start_roblox();
            }
            Some(why) => self.fail(format!("the settings were not saved: {why}")),
            None if since.elapsed() > PATIENCE => self.fail("shizuku did not answer.".into()),
            None => {}
        }
    }

    fn fail(&mut self, why: String) {
        self.writing = None;
        self.note = Some(Note::Bad(why));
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
                    Err(e) => self.fail(e),
                }
            }
            // the shizuku box says why they are not in yet
            _ => self.start_roblox(),
        }
    }

    /// Looks for a newer roblox, in the background.
    pub fn ask_stores(&mut self) {
        let (tx, rx) = channel();
        let get = self.phone.fetcher();
        let abis = self.phone.state().unwrap_or_default().abis;
        self.found = None;
        self.asking = Some(rx);
        self.asked = Instant::now();
        std::thread::spawn(move || tx.send(store::look(get, &abis)));
    }

    /// The roblox to install, when there is a newer one or none yet.
    pub fn update(&self) -> Option<&Offer> {
        let offer = self.found.as_ref()?.as_ref().ok()?;
        offer.helps(self.state.roblox.as_deref()).then_some(offer)
    }

    /// The big button: installs, updates or just plays.
    pub fn go(&mut self) {
        let Some(url) = self.update().map(|offer| offer.url.clone()) else {
            return self.play();
        };
        self.then_play = self.state.roblox.is_some();
        self.tell(|p| p.install(&url));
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

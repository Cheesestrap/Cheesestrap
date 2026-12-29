use std::time::{Duration, Instant};

use crate::flags::Graphics;
use crate::phone::{Phone, Shizuku, State};

/// Shizuku starts a process of its own for writing, old phones take a while.
const PATIENCE: Duration = Duration::from_secs(20);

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
    pub logo: Option<egui::TextureHandle>,
}

impl App {
    pub fn new(phone: Phone) -> Self {
        let saved: Saved = phone
            .settings_file()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default();
        Self {
            phone,
            state: State::parse(""),
            graphics: saved.graphics,
            applied: true,
            note: None,
            writing: None,
            looked: None,
            logo: None,
        }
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

        let Some(since) = self.writing else { return };
        match self.state.written.take() {
            Some(Ok(())) => {
                self.writing = None;
                self.start_roblox();
            }
            Some(Err(e)) => self.fail(format!("the settings were not saved: {e}")),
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

    fn start_roblox(&mut self) {
        self.note = match self.phone.play() {
            Ok(()) => None,
            Err(e) => Some(Note::Bad(format!("roblox did not start: {e}"))),
        };
    }

    pub fn fix_shizuku(&mut self) {
        if let Err(e) = self.phone.fix_shizuku() {
            self.note = Some(Note::Bad(e));
        }
    }
}

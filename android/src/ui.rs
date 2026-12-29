use egui::{pos2, vec2, Align2, Color32, CornerRadius, FontId, Rect, Sense, Stroke, Ui};

use crate::app::{App, Note};
use crate::phone::{Shizuku, Step};
use crate::store::Verdict;
use crate::theme;

const SIDE: f32 = 16.0;
/// Everything that can be pressed is at least this high.
const TOUCH: f32 = 48.0;

pub fn style(ctx: &egui::Context) {
    ctx.set_theme(egui::Theme::Dark);
    ctx.all_styles_mut(|s| {
        s.override_font_id = Some(FontId::monospace(14.0));
        s.visuals.override_text_color = Some(theme::CREAM);
        s.interaction.selectable_labels = false;
        s.spacing.item_spacing = vec2(8.0, 6.0);
    });
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        self.look();
        // the window gets the back key, android does nothing with it on its own
        if ui.input(|i| i.key_pressed(egui::Key::BrowserBack)) {
            let _ = self.phone.leave();
        }
        let ppp = ui.ctx().pixels_per_point();
        let full = ui.max_rect();
        ui.painter().rect_filled(full, 0.0, theme::PANEL);
        let (top, bottom) = (self.state.top, self.state.bottom);
        let mut area = full;
        area.min.y += top / ppp + 8.0;
        area.max.y -= bottom / ppp + 12.0;
        // on something wide it stays a column in the middle
        area = area.shrink2(vec2(SIDE.max((area.width() - 520.0) / 2.0), 0.0));

        // the play button stays in reach, the rest scrolls above it
        let play = Rect::from_min_max(pos2(area.min.x, area.max.y - 56.0), area.max);
        area.max.y = play.min.y - 12.0;
        ui.scope_builder(egui::UiBuilder::new().max_rect(area), |ui| {
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                self.header(ui);
                self.cheesestrap(ui);
                self.roblox(ui);
                // without shizuku nothing in there would do anything
                if self.state.shizuku != Shizuku::Missing {
                    self.graphics_box(ui);
                }
                self.shizuku(ui);
                if let Some(note) = &self.note {
                    let (text, color) = match note {
                        Note::Info(t) => (*t, theme::CHEESE),
                        Note::Bad(t) => (t.as_str(), theme::BAD),
                    };
                    ui.add_space(6.0);
                    ui.colored_label(color, text);
                }
            });
        });
        self.play_button(ui, play);

        // the shine on the name moves
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
    }
}

/// A rounded box with its name sitting in the line at the top.
fn panel(ui: &mut Ui, name: &str, add: impl FnOnce(&mut Ui)) {
    ui.add_space(12.0);
    let frame = egui::Frame::new()
        .stroke(Stroke::new(1.0, theme::CRUST))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(egui::Margin { left: 14, right: 14, top: 14, bottom: 10 });
    let rect = frame
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            add(ui);
        })
        .response
        .rect;
    let painter = ui.painter();
    let text = painter.layout_no_wrap(name.into(), FontId::monospace(14.0), theme::CHEESE);
    let at = pos2(rect.min.x + 18.0, rect.min.y - text.size().y / 2.0);
    let gap = Rect::from_min_size(at, text.size()).expand2(vec2(6.0, 0.0));
    painter.rect_filled(gap, 0.0, theme::PANEL);
    painter.galley(at, text, theme::CHEESE);
}

fn hint(ui: &mut Ui, text: &str) {
    ui.label(egui::RichText::new(text).monospace().size(12.0).color(theme::DIM));
}

/// A setting: what it is on the left, the control on the right. The whole row
/// can be pressed.
fn row(ui: &mut Ui, name: &str, about: &str, control: impl FnOnce(&egui::Painter, Rect)) -> bool {
    let (rect, press) =
        ui.allocate_exact_size(vec2(ui.available_width(), TOUCH + 4.0), Sense::click());
    let painter = ui.painter_at(rect.expand(8.0));
    if press.is_pointer_button_down_on() {
        painter.rect_filled(rect.expand2(vec2(8.0, 0.0)), 9.0, theme::BG);
    }
    let y = rect.center().y;
    painter.text(
        pos2(rect.min.x, y - 9.0),
        Align2::LEFT_CENTER,
        name,
        FontId::monospace(14.0),
        theme::CREAM,
    );
    painter.text(
        pos2(rect.min.x, y + 10.0),
        Align2::LEFT_CENTER,
        about,
        FontId::monospace(12.0),
        theme::DIM,
    );
    control(&painter, rect);
    press.clicked()
}

fn switch(on: bool) -> impl FnOnce(&egui::Painter, Rect) {
    move |painter, rect| {
        let track = Rect::from_center_size(
            pos2(rect.max.x - 21.0, rect.center().y),
            vec2(42.0, 22.0),
        );
        let (fill, knob, dx) = if on {
            (theme::CHEESE, theme::BG, 10.0)
        } else {
            (theme::BUTTON, theme::DIM, -10.0)
        };
        painter.rect_filled(track, 11.0, fill);
        painter.circle_filled(track.center() + vec2(dx, 0.0), 7.0, knob);
    }
}

fn chip(text: &'static str) -> impl FnOnce(&egui::Painter, Rect) {
    move |painter, rect| {
        let spot = Rect::from_center_size(
            pos2(rect.max.x - 28.0, rect.center().y),
            vec2(56.0, 30.0),
        );
        painter.rect_filled(spot, 9.0, theme::BUTTON);
        painter.text(
            spot.center(),
            Align2::CENTER_CENTER,
            text,
            FontId::monospace(14.0),
            theme::CREAM,
        );
    }
}

/// One of ours, as wide as the box it is in.
fn button(ui: &mut Ui, text: &str) -> bool {
    ui.add_space(4.0);
    let (rect, press) = ui.allocate_exact_size(vec2(ui.available_width(), TOUCH), Sense::click());
    let fill = if press.is_pointer_button_down_on() { theme::SELECT } else { theme::BUTTON };
    ui.painter().rect_filled(rect, 10.0, fill);
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        text,
        FontId::monospace(14.0),
        theme::CREAM,
    );
    press.clicked()
}

/// A real bar while downloading, a block sliding back and forth otherwise.
fn progress(ui: &mut Ui, step: Step, percent: u8) {
    let (track, _) = ui.allocate_exact_size(vec2(ui.available_width(), 8.0), Sense::hover());
    let (from, to) = match step {
        Step::Downloading => (0.0, percent as f32 / 100.0),
        _ => {
            let x = (1.0 - (ui.input(|i| i.time) as f32 * 1.8).cos()) / 2.0 * 0.7;
            (x, x + 0.3)
        }
    };
    let mut fill = track;
    fill.min.x = track.min.x + track.width() * from;
    fill.max.x = track.min.x + track.width() * to;
    ui.painter().rect_filled(track, 4.0, theme::BUTTON);
    ui.painter().rect_filled(fill, 4.0, theme::CHEESE);
}

/// What was pressed in the roblox box.
enum Press {
    Ask,
    Play,
    Cancel,
}

impl App {
    fn header(&mut self, ui: &mut Ui) {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::hover());
        let logo = self.logo.get_or_insert_with(|| {
            let png = include_bytes!("../app/src/main/res/drawable-nodpi/logo.png");
            let img = image::load_from_memory(png).expect("our own logo").to_rgba8();
            let size = [img.width() as usize, img.height() as usize];
            let img = egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw());
            ui.ctx().load_texture("logo", img, egui::TextureOptions::LINEAR)
        });
        let mid = rect.center().y;
        ui.painter().image(
            logo.id(),
            Rect::from_center_size(pos2(rect.min.x + 18.0, mid), vec2(36.0, 36.0)),
            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
            Color32::WHITE,
        );
        // letter by letter, so a shine can sweep across the name
        let mut x = rect.min.x + 46.0;
        let sweep = x - 60.0 + (ui.input(|i| i.time) as f32 * 180.0) % 620.0;
        for ch in "Cheesestrap".chars() {
            let k = (1.0 - ((x - sweep) / 50.0).abs()).clamp(0.0, 1.0);
            x = ui
                .painter()
                .text(
                    pos2(x, mid),
                    Align2::LEFT_CENTER,
                    ch,
                    FontId::monospace(20.0),
                    theme::CHEESE.lerp_to_gamma(theme::SHINE, k * k),
                )
                .max
                .x;
        }
        ui.painter().text(
            pos2(rect.max.x, mid),
            Align2::RIGHT_CENTER,
            env!("CARGO_PKG_VERSION"),
            FontId::monospace(12.0),
            theme::DIM,
        );
    }

    /// We are being replaced right now, nothing else should start.
    fn own_step(&self) -> bool {
        self.own && self.state.step.is_some()
    }

    /// Only there when a new version of ourselves is out.
    fn cheesestrap(&mut self, ui: &mut Ui) {
        let Some(version) = &self.newer else { return };
        let step = self.state.step.filter(|_| self.own);
        // one thing at a time
        let free = self.state.step.is_none() && !self.busy();
        let mut pressed = false;
        panel(ui, "cheesestrap", |ui| {
            ui.colored_label(theme::CHEESE, format!("{version} is out"));
            let Some(step) = step else {
                hint(ui, "Cheesestrap closes for the update, just open it again.");
                pressed = free && button(ui, "update Cheesestrap");
                return;
            };
            match step {
                Step::Downloading => hint(ui, &format!("downloading, {}%", self.state.percent)),
                Step::Checking => hint(ui, "checking that it is from us..."),
                Step::Installing => hint(ui, "installing, open Cheesestrap again when it closes."),
            }
            progress(ui, step, self.state.percent);
            pressed = button(ui, "cancel");
        });
        match (pressed, step) {
            (true, Some(_)) => self.tell(|p| p.cancel_install()),
            (true, None) => self.update_self(),
            _ => {}
        }
    }

    fn roblox(&mut self, ui: &mut Ui) {
        let mut press = None;
        panel(ui, "roblox", |ui| {
            match &self.state.roblox {
                Some(version) => ui.colored_label(theme::GOOD, version),
                None => ui.colored_label(theme::BAD, "not installed"),
            };
            if let Some(step) = self.state.step.filter(|_| !self.own) {
                let text = match step {
                    Step::Downloading => format!("downloading, {}%", self.state.percent),
                    Step::Checking => "checking that it is from roblox...".into(),
                    Step::Installing => "installing...".into(),
                };
                hint(ui, &text);
                progress(ui, step, self.state.percent);
                if button(ui, "cancel") {
                    press = Some(Press::Cancel);
                }
                return;
            }
            let installed = self.state.roblox.is_some();
            let Some(news) = &self.news else {
                return hint(ui, "looking for the newest one...");
            };
            let verdict = news.verdict.unwrap_or(Verdict::Fine);
            if let Some(offer) = self.update() {
                let (version, mb) = (&offer.version, offer.size / 1_000_000);
                let what = match (installed, verdict) {
                    (false, _) => "is the newest one",
                    (_, Verdict::Required) => "is out, yours is too old to play",
                    _ => "is out",
                };
                hint(ui, &format!("{version} {what}. {mb} MB from {}, only installed if roblox signed it.", offer.store));
                if installed && !self.own_step() && verdict != Verdict::Required && button(ui, "play without updating") {
                    press = Some(Press::Play);
                }
                return;
            }
            match (&news.offer, news.verdict) {
                // roblox itself says so, no matter what the stores do
                (_, Some(Verdict::Fine)) | (Ok(_), None) => return hint(ui, "up to date"),
                (Ok(_), _) => hint(ui, "a newer one is out, but no store has it yet."),
                (Err(why), Some(_)) => {
                    hint(ui, &format!("a newer one is out, but the stores do not answer: {why}"))
                }
                (Err(why), None) => hint(ui, &format!("could not look for updates: {why}")),
            }
            if !self.own_step() && button(ui, "look again") {
                press = Some(Press::Ask);
            }
        });
        match press {
            Some(Press::Ask) => {
                self.news = None;
                self.ask_stores();
            }
            Some(Press::Play) => self.play(),
            Some(Press::Cancel) => self.tell(|p| p.cancel_install()),
            None => {}
        }
    }

    fn graphics_box(&mut self, ui: &mut Ui) {
        let mut g = self.graphics;
        panel(ui, "graphics", |ui| {
            if row(ui, "smooth edges", "more looks better, costs fps", chip(g.msaa_name())) {
                g.turn_msaa();
            }
            if row(ui, "hide grass", "no moving grass on terrain", switch(g.hide_grass)) {
                g.hide_grass ^= true;
            }
            if row(ui, "gray sky", "no clouds, sun or stars", switch(g.gray_sky)) {
                g.gray_sky ^= true;
            }
            hint(
                ui,
                "counts from the next time you press play. roblox can stop \
                 listening to any of these with an update.",
            );
        });
        // not while they are on their way into the file
        if g != self.graphics && !self.busy() {
            self.change(g);
        }
    }

    fn shizuku(&mut self, ui: &mut Ui) {
        // only a problem while something waits for it
        let calm = if self.applied || self.state.shizuku == Shizuku::Missing { theme::DIM } else { theme::BAD };
        let (head, color, about, offer) = match self.state.shizuku {
            Shizuku::Ready => ("connected", theme::GOOD, "saves the settings for roblox.", None),
            Shizuku::Missing => (
                "not installed",
                calm,
                "a free app, with it you can change the graphics of roblox. \
                 everything else works without it.",
                Some("get shizuku"),
            ),
            Shizuku::Stopped => (
                "not running",
                calm,
                "only needed to change the graphics. it has to be started again \
                 after every restart of the phone.",
                Some("open shizuku"),
            ),
            Shizuku::Ask => (
                "needs your ok",
                theme::CHEESE,
                "you only have to allow Cheesestrap once.",
                Some("allow"),
            ),
            Shizuku::Denied => (
                "not allowed",
                calm,
                "only needed to change the graphics. allow Cheesestrap in \
                 shizuku, under authorized apps.",
                Some("open shizuku"),
            ),
        };
        let applied = self.applied;
        let missing = self.state.shizuku == Shizuku::Missing;
        let mut pressed = false;
        panel(ui, "shizuku", |ui| {
            ui.colored_label(color, head);
            hint(ui, about);
            let Some(text) = offer else { return };
            if !applied && !missing {
                ui.label(
                    egui::RichText::new("your changes are not in roblox yet.")
                        .monospace()
                        .size(12.0)
                        .color(theme::CHEESE),
                );
            }
            pressed = button(ui, text);
        });
        if pressed {
            self.tell(|p| p.fix_shizuku());
        }
    }

    fn play_button(&mut self, ui: &mut Ui, rect: Rect) {
        let installed = self.state.roblox.is_some();
        let update = self.update().is_some();
        let text = match (self.busy(), self.state.step) {
            (true, _) => "starting...",
            _ if self.own_step() => "updating Cheesestrap...",
            (_, Some(_)) => "installing...",
            _ if !installed => "install roblox",
            _ if update => "update and play",
            _ => "play roblox",
        };
        let ready = !self.busy() && self.state.step.is_none() && (installed || update);
        let press = ui.interact(rect, ui.id().with("play"), Sense::click());
        let (fill, ink) = match (ready, press.is_pointer_button_down_on()) {
            (false, _) => (theme::BUTTON, theme::DIM),
            (true, true) => (theme::SELECT, theme::BG),
            (true, false) => (theme::CHEESE, theme::BG),
        };
        ui.painter().rect_filled(rect, 14.0, fill);
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            text,
            FontId::monospace(17.0),
            ink,
        );
        if ready && press.clicked() {
            self.go();
        }
    }
}

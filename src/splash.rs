//! The small window shown while roblox is on its way up.

use crate::{theme, CheeseApp};

pub const SIZE: egui::Vec2 = egui::vec2(460.0, 290.0);

impl CheeseApp {
    pub fn draw_splash(&mut self, ui: &mut egui::Ui) {
        let color = theme::to_egui;
        let area = ui.max_rect();
        self.fit_window(ui.ctx(), SIZE, area.size());
        self.load_logo(ui.ctx());

        let painter = ui.painter().clone();
        painter.rect_filled(area, egui::CornerRadius::ZERO, color(theme::BG));
        painter.rect_stroke(
            area,
            egui::CornerRadius::ZERO,
            egui::Stroke::new(1.0, color(theme::CRUST)),
            egui::StrokeKind::Inside,
        );
        if ui
            .interact(area, ui.id().with("drag"), egui::Sense::click_and_drag())
            .drag_started()
        {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }

        let t = ui.input(|i| i.time) as f32;
        let mid = area.center().x;
        let at = |y: f32| egui::pos2(mid, area.min.y + y);
        if let Some(tex) = &self.logo {
            painter.image(
                tex.id(),
                egui::Rect::from_center_size(
                    at(78.0 + (t * 2.2).sin() * 4.0),
                    egui::vec2(84.0, 84.0),
                ),
                egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                egui::Color32::WHITE,
            );
        }

        let app = &self.app;
        let name = app.launching_what.name();
        let title = if app.game.is_some() {
            format!("starting {name}")
        } else if app.progress.is_some() {
            format!("installing {name}")
        } else {
            "getting ready".to_string()
        };
        let line = |y: f32, text: &str, size: f32, c| {
            painter.text(
                at(y),
                egui::Align2::CENTER_CENTER,
                shorten(text, 48),
                egui::FontId::monospace(size),
                color(c),
            );
        };
        line(152.0, &title, 17.0, theme::CHEESE);
        if let Some(name) = &app.joining {
            line(175.0, name, 13.0, theme::CREAM);
        }

        // a real bar while downloading, a block sliding back and forth otherwise
        let track = egui::Rect::from_center_size(at(202.0), egui::vec2(340.0, 6.0));
        let round = egui::CornerRadius::same(3);
        painter.rect_filled(track, round, color(theme::PANEL));
        let (from, to) = match app.progress {
            Some(p) => (0.0, p),
            None => {
                let x = (1.0 - (t * 1.8).cos()) / 2.0 * 0.7;
                (x, x + 0.3)
            }
        };
        let mut fill = track;
        fill.min.x = track.min.x + track.width() * from;
        fill.max.x = track.min.x + track.width() * to;
        painter.rect_filled(fill, round, color(theme::CHEESE));

        let detail = app.log.last().map(String::as_str).unwrap_or_default();
        line(221.0, detail, 11.0, theme::DIM);

        // once roblox runs there is nothing left to cancel
        if app.game.is_none() {
            let r = egui::Rect::from_center_size(at(256.0), egui::vec2(92.0, 26.0));
            let resp = ui.interact(r, ui.id().with("cancel"), egui::Sense::click());
            let (fill, ink) = if resp.hovered() {
                (theme::SELECT, theme::BG)
            } else {
                (theme::PANEL, theme::CREAM)
            };
            painter.rect_filled(r, round, color(fill));
            painter.text(
                r.center(),
                egui::Align2::CENTER_CENTER,
                "cancel",
                egui::FontId::monospace(13.0),
                color(ink),
            );
            if resp.clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                // an install cut short here is noticed and redone next time
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(16));
    }
}

fn shorten(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let cut: String = text.chars().take(max - 3).collect();
    format!("{cut}...")
}

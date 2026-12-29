mod app;
mod desktop;
mod flags;
mod mocktail;
mod net;
mod splash;
mod theme;
mod ui;

use std::sync::mpsc;

use crossterm::event::KeyCode;
use ratatui::{backend::TestBackend, Terminal};

use app::{App, Focus, MENU_QUIT, MENU_SETTINGS};
use ui::{HotAction, HotZone, Setting};

const COLS: u16 = 100;
const ROWS: u16 = 30;
const TITLE_H: f32 = 32.0;

struct CheeseApp {
    app: App,
    term: Terminal<TestBackend>,
    hot: Vec<HotZone>,
    logo: Option<egui::TextureHandle>,
}

impl CheeseApp {
    fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        let mut app = App::new(tx, rx);
        app.request = desktop::link_from_args();
        app.launching = app.request.is_some();
        // a launch looks its version up itself, asking twice only holds it up
        if !app.launching {
            app.refresh_versions();
        }
        let backend = TestBackend::new(COLS, ROWS);
        let term = Terminal::new(backend).expect("test backend");
        Self {
            app,
            term,
            hot: Vec::new(),
            logo: None,
        }
    }

    fn activate_action(&mut self) {
        match self.app.action_idx {
            1 => self.app.run(None),
            _ => match mocktail::open_folder() {
                Ok(()) => self.app.push_log("opened the Cheesestrap folder."),
                Err(e) => self.app.push_log(format!("folder failed: {e}")),
            },
        }
    }

    fn handle_key(&mut self, code: KeyCode) {
        if matches!(code, KeyCode::Tab) {
            self.app.focus = match self.app.focus {
                Focus::Menu => Focus::Content,
                Focus::Content => Focus::Menu,
            };
            return;
        }
        if matches!(code, KeyCode::Esc) {
            self.app.focus = Focus::Menu;
            return;
        }
        // these two work everywhere, the hints at the bottom say so
        match code {
            KeyCode::Char('q') => {
                self.app.ctx_close_requested = true;
                return;
            }
            KeyCode::Char('s') => {
                self.app.open_page(MENU_SETTINGS);
                self.app.focus = Focus::Content;
                return;
            }
            _ => {}
        }
        let mut activate = false;
        {
            let app = &mut self.app;
            match app.focus {
                Focus::Menu => match code {
                    KeyCode::Up => app.open_page(app.menu_idx.saturating_sub(1)),
                    KeyCode::Down => app.open_page((app.menu_idx + 1).min(MENU_QUIT)),
                    KeyCode::Enter => match app.menu_idx {
                        MENU_QUIT => app.ctx_close_requested = true,
                        _ => app.focus = Focus::Content,
                    },
                    _ => {}
                },
                Focus::Content => {
                    if let Some(rows) = app.settings() {
                        match code {
                            KeyCode::Up | KeyCode::Down => {
                                let down = matches!(code, KeyCode::Down);
                                app.settings_idx = Setting::step(app, rows, app.settings_idx, down);
                            }
                            KeyCode::Enter | KeyCode::Char(' ') => {
                                let setting = rows[app.settings_idx];
                                if setting.enabled(app) {
                                    app.press_setting(setting, false);
                                }
                            }
                            KeyCode::Left | KeyCode::Right => {
                                let setting = rows[app.settings_idx];
                                if setting.has_choices() {
                                    app.press_setting(setting, matches!(code, KeyCode::Left));
                                }
                            }
                            _ => {}
                        }
                    } else {
                        match code {
                            // the two buttons sit next to each other
                            KeyCode::Up | KeyCode::Left => app.action_idx = 0,
                            KeyCode::Down | KeyCode::Right => app.action_idx = 1,
                            KeyCode::Enter | KeyCode::Char(' ') => activate = true,
                            _ => {}
                        }
                    }
                }
            }
        }
        if activate {
            self.activate_action();
        }
    }

    fn click(&mut self, col: u16, row: u16) {
        let zone = self.hot.iter().find(|z| {
            row == z.y && col >= z.x && col < z.x + z.w
        });
        match zone.map(|z| z.action) {
            Some(HotAction::Menu(i)) => {
                self.app.open_page(i);
                self.app.focus = Focus::Menu;
                self.handle_key(KeyCode::Enter);
            }
            Some(HotAction::Action(i)) => {
                self.app.action_idx = i.min(1);
                self.app.focus = Focus::Content;
                self.activate_action();
            }
            Some(HotAction::Setting(i)) => {
                self.app.settings_idx = i;
                self.app.focus = Focus::Content;
                self.handle_key(KeyCode::Enter);
            }
            None => {}
        }
    }
}

fn rat_to_egui(c: ratatui::style::Color) -> egui::Color32 {
    theme::to_egui(c)
}

impl CheeseApp {
    /// Resizes around the window centre, so going from the splash to the full
    /// window does not make it jump.
    fn fit_window(&self, ctx: &egui::Context, want: egui::Vec2, have: egui::Vec2) {
        if (want.x - have.x).abs() <= 2.0 && (want.y - have.y).abs() <= 2.0 {
            return;
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(want));
        if let Some(outer) = ctx.input(|i| i.viewport().outer_rect) {
            ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(
                outer.center() - want / 2.0,
            ));
        }
    }

    fn load_logo(&mut self, ctx: &egui::Context) {
        if self.logo.is_none() {
            self.logo = load_icon().map(|i| {
                let img = egui::ColorImage::from_rgba_unmultiplied(
                    [i.width as usize, i.height as usize],
                    &i.rgba,
                );
                ctx.load_texture("logo", img, egui::TextureOptions::LINEAR)
            });
        }
    }

    /// Our own title bar, the window has no decorations. Logo and
    /// name on the left, the buttons on the right.
    fn title_bar(&mut self, ui: &mut egui::Ui, painter: &egui::Painter, avail: egui::Rect) {
        const BUTTON_W: f32 = 46.0;
        const LOGO: f32 = 18.0;
        // in line with the panel titles below
        const LEFT: f32 = 15.0;
        let color = theme::to_egui;
        let bar = egui::Rect::from_min_size(avail.min, egui::vec2(avail.width(), TITLE_H));
        let mid = bar.center().y;
        painter.rect_filled(bar, egui::CornerRadius::ZERO, color(theme::PANEL));

        let mut handle = bar;
        handle.max.x -= BUTTON_W * 2.0;
        if ui
            .allocate_rect(handle, egui::Sense::click_and_drag())
            .drag_started()
        {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }

        self.load_logo(ui.ctx());
        if let Some(tex) = &self.logo {
            painter.image(
                tex.id(),
                egui::Rect::from_center_size(
                    egui::pos2(bar.min.x + LEFT + LOGO / 2.0, mid),
                    egui::vec2(LOGO, LOGO),
                ),
                egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                egui::Color32::WHITE,
            );
        }

        // the name, letter by letter so a shine can sweep across it
        let font = egui::FontId::monospace(15.0);
        let base = egui::Rgba::from(egui::Color32::from_rgb(214, 164, 38));
        let shine = egui::Rgba::from(egui::Color32::from_rgb(255, 232, 150));
        let mut x = bar.min.x + LEFT + LOGO + 8.0;
        // the line leaves room for a descender, which puts the capital too high
        let text_mid = mid + 1.0;
        // starts left of the name and rests a while after passing it
        let sweep = x - 40.0 + (ui.input(|i| i.time) as f32 * 130.0) % 420.0;
        for ch in "Cheesestrap".chars() {
            let k = (1.0 - ((x - sweep) / 36.0).abs()).clamp(0.0, 1.0);
            let r = painter.text(
                egui::pos2(x, text_mid),
                egui::Align2::LEFT_CENTER,
                ch,
                font.clone(),
                (base * (1.0 - k * k) + shine * (k * k)).into(),
            );
            x = r.max.x;
        }

        let red = egui::Color32::from_rgb(196, 43, 28);
        for (slot, cmd) in [
            (1.0, egui::ViewportCommand::Close),
            (2.0, egui::ViewportCommand::Minimized(true)),
        ] {
            let r = egui::Rect::from_min_size(
                egui::pos2(bar.max.x - BUTTON_W * slot, bar.min.y),
                egui::vec2(BUTTON_W, TITLE_H),
            );
            let resp = ui.allocate_rect(r, egui::Sense::click());
            let is_close = slot == 1.0;
            let down = resp.is_pointer_button_down_on();
            if resp.hovered() || down {
                let fill = match (is_close, down) {
                    (true, false) => red,
                    (true, true) => red.gamma_multiply(0.9),
                    (false, false) => egui::Color32::from_white_alpha(20),
                    (false, true) => egui::Color32::from_white_alpha(12),
                };
                painter.rect_filled(r, egui::CornerRadius::ZERO, fill);
            }
            let c = r.center();
            let line = egui::Stroke::new(1.0, egui::Color32::WHITE);
            let s = 5.0;
            if is_close {
                painter.line_segment([c - egui::vec2(s, s), c + egui::vec2(s, s)], line);
                painter.line_segment([c - egui::vec2(s, -s), c + egui::vec2(s, -s)], line);
            } else {
                painter.line_segment([c - egui::vec2(s, 0.0), c + egui::vec2(s, 0.0)], line);
            }
            if resp.clicked() {
                ui.ctx().send_viewport_cmd(cmd);
            }
        }
    }
}

impl eframe::App for CheeseApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let mut codes: Vec<KeyCode> = Vec::new();
        let mut clicked: Option<egui::Pos2> = None;
        ui.ctx().input(|i| {
            for e in &i.events {
                match e {
                    egui::Event::Key {
                        key, pressed: true, ..
                    } => {
                        self.app.using_keyboard = true;
                        match key {
                            egui::Key::ArrowUp => codes.push(KeyCode::Up),
                            egui::Key::ArrowDown => codes.push(KeyCode::Down),
                            egui::Key::ArrowLeft => codes.push(KeyCode::Left),
                            egui::Key::ArrowRight => codes.push(KeyCode::Right),
                            egui::Key::Enter => codes.push(KeyCode::Enter),
                            egui::Key::Escape => codes.push(KeyCode::Esc),
                            egui::Key::Backspace => codes.push(KeyCode::Backspace),
                            egui::Key::Tab => codes.push(KeyCode::Tab),
                            _ => {}
                        }
                    }
                    egui::Event::Text(t) => {
                        self.app.using_keyboard = true;
                        for ch in t.chars() {
                            codes.push(KeyCode::Char(ch));
                        }
                    }
                    egui::Event::PointerButton {
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        ..
                    } => {
                        self.app.using_keyboard = false;
                        clicked = i.pointer.latest_pos();
                    }
                    egui::Event::MouseWheel { unit, delta, .. } => {
                        use egui::MouseWheelUnit as U;
                        let lines = match unit {
                            U::Line => delta.y * 3.0,
                            U::Page => delta.y * 10.0,
                            _ => delta.y / 40.0,
                        };
                        self.app.scroll_log(lines.round() as i32);
                    }
                    _ => {}
                }
            }
        });
        if !self.app.launching {
            for c in codes {
                self.handle_key(c);
            }
        }
        if self.app.ctx_close_requested {
            ui.ctx()
                .send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }

        self.app.drain();
        if !self.app.busy {
            if let Some(link) = self.app.request.take() {
                self.app.push_log("launch request detected.");
                self.app.run(Some(link));
            }
        }
        self.app.follow_launch();
        if let Some(t) = self.app.close_at {
            if std::time::Instant::now() >= t {
                ui.ctx()
                    .send_viewport_cmd(egui::ViewportCommand::Close);
                return;
            }
        }
        if self.app.launching {
            self.draw_splash(ui);
            return;
        }
        self.term
            .draw(|f| ui::draw(f, &self.app, &mut self.hot))
            .ok();
        let buf = self.term.backend().buffer().clone();
        let w = buf.area.width as usize;

        // Fixed font. The window is resized to fit the grid exactly,
        // so nothing ever clips and there are no gaps.
        let font_id = egui::FontId::monospace(13.0);
        // Authoritative metrics straight from the font: advance for
        // width, full row height (with leading) for height.
        let (cell_w, cell_h) = ui.fonts_mut(|f| {
            let g = f.layout_no_wrap(
                "MMMMMMMMMM".to_string(),
                font_id.clone(),
                egui::Color32::WHITE,
            );
            (g.size().x / 10.0, f.row_height(&font_id))
        });

        // Keep the window locked to the grid size so no black
        // strips ever appear around the content.
        let avail = ui.max_rect();
        let want = egui::vec2(
            (COLS as f32 * cell_w).ceil() + 1.0,
            TITLE_H + (ROWS as f32 * cell_h).ceil() + 1.0,
        );
        self.fit_window(ui.ctx(), want, avail.size());

        let painter = ui.painter().clone();
        // Panel-colored backdrop so gaps never look like dark bands.
        let bg = rat_to_egui(theme::PANEL);
        painter.rect_filled(avail, egui::CornerRadius::ZERO, bg);

        self.title_bar(ui, &painter, avail);

        // Grid content below the title bar.
        let origin = egui::pos2(avail.min.x.round(), (avail.min.y + TITLE_H).round());
        // the panels, their line runs through the middle of the border cells
        const ROUND: f32 = 9.0;
        let middle = |x: u16, y: u16| {
            egui::pos2(
                (origin.x + (x as f32 + 0.5) * cell_w).round(),
                (origin.y + (y as f32 + 0.5) * cell_h).round(),
            )
        };
        for (left, top, right, bottom) in ui::frames(&buf) {
            let corner = &buf[(left, top)];
            let rect = egui::Rect::from_min_max(middle(left, top), middle(right, bottom));
            painter.rect(
                rect,
                egui::CornerRadius::same(ROUND as u8),
                rat_to_egui(corner.bg),
                egui::Stroke::new(1.0, rat_to_egui(corner.fg)),
                egui::StrokeKind::Middle,
            );
            // the line makes room for the title, but not before the curve ends
            let title = (left..right).rfind(|&x| !ui::is_frame(buf[(x, top)].symbol()));
            if let Some(last) = title {
                let gap = egui::Rect::from_min_max(
                    rect.min + egui::vec2(ROUND, -2.0),
                    egui::pos2(origin.x + (last + 1) as f32 * cell_w, rect.min.y + 2.0),
                );
                painter.rect_filled(gap, egui::CornerRadius::ZERO, rat_to_egui(corner.bg));
            }
        }
        let cells = |x: u16, y: u16, w: u16, h: u16| {
            let at = |x: u16, y: u16| {
                egui::pos2(
                    (origin.x + x as f32 * cell_w).round(),
                    (origin.y + y as f32 * cell_h).round(),
                )
            };
            egui::Rect::from_min_max(at(x, y), at(x + w, y + h))
        };
        let shift = |low: bool| egui::vec2(0.0, if low { (cell_h / 2.0).round() } else { 0.0 });
        let low = |x: usize, y: usize| buf.content[y * w + x].modifier.contains(ui::LOWERED);
        // highlights first, the buttons sit on top of them
        for p in ui::blocks(&buf) {
            // a bit taller than the text, a full line around it is too much
            let grow = if p.color == theme::HOVER { 4.0 } else { 3.0 };
            painter.rect_filled(
                cells(p.x, p.y, p.w, p.h)
                    .expand2(egui::vec2(0.0, grow))
                    .translate(shift(p.low)),
                egui::CornerRadius::same(7),
                rat_to_egui(p.color),
            );
        }
        for y in 0..buf.area.height {
            for x in 0..buf.area.width {
                let symbol = buf[(x, y)].symbol();
                let on = symbol == ui::SWITCH_ON;
                // once per switch, at its first cell
                if !(on || symbol == ui::SWITCH_OFF) || (x > 0 && buf[(x - 1, y)].symbol() == symbol)
                {
                    continue;
                }
                let spot = cells(x, y, ui::SWITCH_W as u16, 1)
                    .translate(shift(low(x as usize, y as usize)));
                let track = egui::Rect::from_center_size(spot.center(), egui::vec2(28.0, 14.0));
                let (fill, knob, dx) = if on {
                    (theme::CHEESE, theme::BG, 7.0)
                } else {
                    (theme::BUTTON, theme::DIM, -7.0)
                };
                painter.rect_filled(track, egui::CornerRadius::same(7), rat_to_egui(fill));
                painter.circle_filled(
                    track.center() + egui::vec2(dx, 0.0),
                    4.5,
                    rat_to_egui(knob),
                );
            }
        }
        let h = buf.area.height as usize;
        for row in 0..h {
            // one piece for the line, and one for what hangs lower next to it
            let mut start = 0;
            while start < w {
                let lowered = low(start, row);
                let end = (start..w).find(|&c| low(c, row) != lowered).unwrap_or(w);
                let mut job = egui::text::LayoutJob::default();
                // always from the left edge, or the pieces round to other pixels
                for (col, cell) in buf.content[row * w..row * w + end].iter().enumerate() {
                    let blank = col < start || ui::is_painted(cell.symbol());
                    job.append(
                        if blank { " " } else { cell.symbol() },
                        0.0,
                        egui::text::TextFormat {
                            font_id: font_id.clone(),
                            color: rat_to_egui(cell.fg),
                            ..Default::default()
                        },
                    );
                }
                let galley = ui.fonts_mut(|f| f.layout_job(job));
                let pos = egui::pos2(origin.x, (origin.y + row as f32 * cell_h).round());
                painter.galley(pos + shift(lowered), galley, egui::Color32::WHITE);
                start = end;
            }
        }

        if let Some(pos) = clicked {
            let col = ((pos.x - origin.x) / cell_w).floor() as i32;
            let row = ((pos.y - origin.y) / cell_h).floor() as i32;
            if col >= 0 && row >= 0 {
                self.click(col as u16, row as u16);
            }
        }

        self.app.hover = None;
        if let Some(pos) = ui.ctx().input(|i| i.pointer.latest_pos()) {
            let col = ((pos.x - origin.x) / cell_w).floor() as i32;
            let row = ((pos.y - origin.y) / cell_h).floor() as i32;
            if col >= 0 && row >= 0 {
                let (c, r) = (col as u16, row as u16);
                for z in &self.hot {
                    if r == z.y && c >= z.x && c < z.x + z.w {
                        let kind = match z.action {
                            HotAction::Menu(_) => 0,
                            HotAction::Action(_) => 1,
                            HotAction::Setting(_) => 2,
                        };
                        let idx = match z.action {
                            HotAction::Menu(i) => i,
                            HotAction::Action(i) => i,
                            HotAction::Setting(i) => i,
                        };
                        self.app.hover = Some((kind, idx));
                        break;
                    }
                }
            }
        }

        // only the title shine and the status move, 30 fps is plenty for that.
        // input still wakes us up right away
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(33));
    }
}

fn load_icon() -> Option<egui::IconData> {
    let img = image::load_from_memory(include_bytes!(
        "../assets/icon.png"
    ))
    .ok()?
    .to_rgba8();
    let (w, h) = img.dimensions();
    Some(egui::IconData {
        rgba: img.into_raw(),
        width: w,
        height: h,
    })
}

fn main() -> eframe::Result<()> {
    let size = if desktop::link_from_args().is_some() {
        splash::SIZE
    } else {
        egui::vec2(785.0, 494.0)
    };
    let mut vp = egui::ViewportBuilder::default()
        .with_title("Cheesestrap")
        // wayland finds the icon through the desktop entry of this name
        .with_app_id(desktop::ID)
        .with_inner_size(size)
        .with_resizable(false)
        .with_maximize_button(false)
        .with_decorations(false);
    if let Some(icon) = load_icon() {
        vp = vp.with_icon(icon);
    }
    let options = eframe::NativeOptions {
        viewport: vp,
        centered: true,
        ..Default::default()
    };
    eframe::run_native(
        "cheesestrap",
        options,
        Box::new(|_| Ok(Box::new(CheeseApp::new()))),
    )
}

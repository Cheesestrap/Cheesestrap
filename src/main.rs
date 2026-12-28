#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod app;
mod discord;
mod game;
mod roblox;
mod net;
mod splash;
mod tray;
mod theme;
mod ui;
mod update;

use std::sync::mpsc;

use crossterm::event::KeyCode;
use ratatui::{backend::TestBackend, Terminal};

use app::{App, Focus};
use ui::{HotAction, HotZone};

const COLS: u16 = 100;
const ROWS: u16 = 30;
const TITLE_H: f32 = 32.0;

/// Font family name for the window button glyphs.
const CAPTION: &str = "caption";

#[derive(Clone, Copy)]
struct CaptionFont {
    win11: bool,
}

/// Loads the icon font windows draws its own window buttons with. It is not
/// ours to ship, so it comes from the system, 11 and 10 have different ones.
fn load_caption_font(ctx: &egui::Context) -> Option<CaptionFont> {
    let dir = std::path::PathBuf::from(std::env::var_os("WINDIR")?).join("Fonts");
    let (bytes, win11) = [("SegoeIcons.ttf", true), ("segmdl2.ttf", false)]
        .iter()
        .find_map(|(f, win11)| Some((std::fs::read(dir.join(f)).ok()?, *win11)))?;
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert(
        CAPTION.to_string(),
        std::sync::Arc::new(egui::FontData::from_owned(bytes)),
    );
    fonts.families.insert(
        egui::FontFamily::Name(CAPTION.into()),
        vec![CAPTION.to_string()],
    );
    ctx.set_fonts(fonts);
    Some(CaptionFont { win11 })
}

struct CheeseApp {
    caption_font: Option<CaptionFont>,
    app: App,
    term: Terminal<TestBackend>,
    hot: Vec<HotZone>,
    logo: Option<egui::TextureHandle>,
}

impl CheeseApp {
    fn new(ctx: &egui::Context) -> Self {
        let (tx, rx) = mpsc::channel();
        let mut app = App::new(tx, rx);
        app.protocol_url = roblox::protocol_url_from_args();
        app.launching = app.protocol_url.is_some();
        app.refresh_versions();
        app.check_update();
        let backend = TestBackend::new(COLS, ROWS);
        let term = Terminal::new(backend).expect("test backend");
        Self {
            caption_font: load_caption_font(ctx),
            app,
            term,
            hot: Vec::new(),
            logo: None,
        }
    }

    fn activate_action(&mut self) {
        match self.app.action_idx {
            1 => self.app.play(),
            _ => match roblox::open_folder() {
                Ok(()) => self.app.push_log("opened roblox folder.".to_string()),
                Err(e) => self.app.push_log(format!("folder failed: {e}")),
            },
        }
    }

    fn handle_key(&mut self, code: KeyCode) {
        // an update is not optional, so the screen swallows everything and
        // only accepts the one button
        if self.app.update_screen() {
            if !self.app.updating && matches!(code, KeyCode::Enter | KeyCode::Char(' ')) {
                self.app.using_keyboard = true;
                self.app.apply_update();
            }
            return;
        }
        if self.app.editing_args {
            match code {
                KeyCode::Esc | KeyCode::Enter => self.app.editing_args = false,
                KeyCode::Backspace => {
                    self.app.extra_args.pop();
                }
                KeyCode::Char(c) => self.app.extra_args.push(c),
                _ => {}
            }
            return;
        }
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
        let mut activate = false;
        {
            let app = &mut self.app;
            match app.focus {
                Focus::Menu => match code {
                    KeyCode::Char('q') => {
                        app.ctx_close_requested = true;
                    }
                    KeyCode::Char('s') => {
                        app.menu_idx = 1;
                        app.focus = Focus::Content;
                    }
                    KeyCode::Up => app.menu_idx = app.menu_idx.saturating_sub(1),
                    KeyCode::Down => app.menu_idx = (app.menu_idx + 1).min(2),
                    KeyCode::Enter => match app.menu_idx {
                        0 | 1 => app.focus = Focus::Content,
                        _ => app.ctx_close_requested = true,
                    },
                    _ => {}
                },
                Focus::Content => {
                    if app.show_settings() {
                        match code {
                            KeyCode::Up => {
                                app.settings_idx = app.settings_idx.saturating_sub(1)
                            }
                            KeyCode::Down => app.settings_idx = (app.settings_idx + 1).min(5),
                            KeyCode::Enter | KeyCode::Char(' ') => match app.settings_idx {
                                0 => {
                                    app.logs_to_file = !app.logs_to_file;
                                    if app.logs_to_file {
                                        app.push_log(
                                            "file logging on. check the logs folder next to the app.".to_string(),
                                        );
                                    }
                                    app.save();
                                }
                                1 => {
                                    app.show_hints = !app.show_hints;
                                    app.save();
                                }
                                2 => {
                                    discord::set_enabled(!discord::enabled());
                                    app.save();
                                }
                                3 => app.check_update(),
                                4 if !app.webview_ok => app.repair_webview2(),
                                5 if app.can_uninstall => app.uninstall_roblox(),
                                _ => {}
                            },
                            _ => {}
                        }
                    } else {
                        match code {
                            KeyCode::Up => {
                                app.action_idx = app.action_idx.saturating_sub(1)
                            }
                            KeyCode::Down => app.action_idx = (app.action_idx + 1).min(1),
                            KeyCode::Enter => activate = true,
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
                let i = i.min(2);
                self.app.menu_idx = i;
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
            Some(HotAction::Notice(_)) => {
                self.app.apply_update();
            }
            None => {}
        }
    }
}

fn rat_to_egui(c: ratatui::style::Color) -> egui::Color32 {
    theme::to_egui(c)
}

/// Relaunches the app elevated if it is not already, handing over the launch
/// url. Without it a website launch would come back up as a plain start and the
/// game would never open.
/// Returns immediately when already admin or on any failure.
#[cfg(windows)]
fn ensure_admin() {
    use windows_sys::Win32::Foundation::{CloseHandle, FALSE, HANDLE};
    use windows_sys::Win32::Security::{
        GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY,
    };
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    use windows_sys::Win32::UI::Shell::ShellExecuteW;

    unsafe {
        let mut token: HANDLE = std::ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == FALSE {
            return;
        }
        let mut elev: TOKEN_ELEVATION = std::mem::zeroed();
        let mut size = 0u32;
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            &mut elev as *mut _ as *mut _,
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut size,
        );
        CloseHandle(token);
        if ok == FALSE || elev.TokenIsElevated == 0 {
            if let Ok(exe) = std::env::current_exe() {
                let exe_w: Vec<u16> =
                    exe.to_string_lossy().encode_utf16().chain([0]).collect();
                let op: Vec<u16> = "runas\0".encode_utf16().collect();
                let params = roblox::protocol_url_from_args()
                    .map(|u| format!("-player {}", roblox::quote_arg(&u)))
                    .unwrap_or_default();
                let params_w: Vec<u16> = params.encode_utf16().chain([0]).collect();
                let r = ShellExecuteW(
                    std::ptr::null_mut(),
                    op.as_ptr(),
                    exe_w.as_ptr(),
                    params_w.as_ptr(),
                    std::ptr::null(),
                    1,
                );
                if r as usize > 32 {
                    std::process::exit(0);
                }
            }
        }
    }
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
    /// name on the left, the buttons look and behave like the windows ones.
    fn title_bar(&mut self, ui: &mut egui::Ui, painter: &egui::Painter, avail: egui::Rect) {
        const BUTTON_W: f32 = 46.0;
        const LOGO: f32 = 20.0;
        let color = theme::to_egui;
        let bar = egui::Rect::from_min_size(avail.min, egui::vec2(avail.width(), TITLE_H));
        let mid = bar.center().y;
        painter.rect_filled(bar, egui::CornerRadius::ZERO, color(theme::BG));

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
                    egui::pos2(bar.min.x + 10.0 + LOGO / 2.0, mid),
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
        let mut x = bar.min.x + 10.0 + LOGO + 9.0;
        // starts left of the name and rests a while after passing it
        let sweep = x - 40.0 + (ui.input(|i| i.time) as f32 * 130.0) % 420.0;
        for ch in "cheesestrap".chars() {
            let k = (1.0 - ((x - sweep) / 36.0).abs()).clamp(0.0, 1.0);
            let r = painter.text(
                egui::pos2(x, mid),
                egui::Align2::LEFT_CENTER,
                ch,
                font.clone(),
                (base * (1.0 - k * k) + shine * (k * k)).into(),
            );
            x = r.max.x;
        }

        let win11 = self.caption_font.is_some_and(|f| f.win11);
        // the exact red each windows version uses
        let red = if win11 {
            egui::Color32::from_rgb(196, 43, 28)
        } else {
            egui::Color32::from_rgb(232, 17, 35)
        };
        for (slot, glyph, cmd) in [
            (1.0, "\u{E8BB}", egui::ViewportCommand::Close),
            (2.0, "\u{E921}", egui::ViewportCommand::Minimized(true)),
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
            if self.caption_font.is_some() {
                painter.text(
                    c,
                    egui::Align2::CENTER_CENTER,
                    glyph,
                    egui::FontId::new(10.0, egui::FontFamily::Name(CAPTION.into())),
                    egui::Color32::WHITE,
                );
            } else {
                let line = egui::Stroke::new(1.0, egui::Color32::WHITE);
                let s = 5.0;
                if is_close {
                    painter.line_segment([c - egui::vec2(s, s), c + egui::vec2(s, s)], line);
                    painter.line_segment([c - egui::vec2(s, -s), c + egui::vec2(s, -s)], line);
                } else {
                    painter.line_segment([c - egui::vec2(s, 0.0), c + egui::vec2(s, 0.0)], line);
                }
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
        self.app.check_update_if_due();
        // not gated on a known latest version: if that lookup failed the launch
        // retries it and reports the error instead of silently waiting forever
        if !self.app.busy {
            if let Some(url) = self.app.protocol_url.take() {
                self.app.push_log("website launch detected.".to_string());
                self.app.play_with_url(url);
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
            .draw(|f| ui::draw(f, &mut self.app, &mut self.hot))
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
        let bg = egui::Color32::from_rgb(42, 28, 14);
        painter.rect_filled(avail, egui::CornerRadius::ZERO, bg);

        self.title_bar(ui, &painter, avail);

        // Grid content below the title bar.
        let origin = egui::pos2(avail.min.x.round(), (avail.min.y + TITLE_H).round());
        for (idx, cell) in buf.content.iter().enumerate() {
            let x = (idx % w) as f32;
            let y = (idx / w) as f32;
            let min = egui::pos2(
                (origin.x + x * cell_w).round(),
                (origin.y + y * cell_h).round(),
            );
            let rect = egui::Rect::from_min_size(min, egui::vec2(cell_w + 1.0, cell_h + 1.0));
            painter.rect_filled(rect, egui::CornerRadius::ZERO, rat_to_egui(cell.bg));
        }
        let h = buf.area.height as usize;
        for row in 0..h {
            let mut job = egui::text::LayoutJob::default();
            for col in 0..w {
                let cell = &buf.content[row * w + col];
                job.append(
                    cell.symbol(),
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
            painter.galley(pos, galley, egui::Color32::WHITE);
        }

        if let Some(pos) = clicked {
            let col = ((pos.x - origin.x) / cell_w).floor() as i32;
            let row = ((pos.y - origin.y) / cell_h).floor() as i32;
            if col >= 0 && row >= 0 {
                self.click(col as u16, row as u16);
            }
        }

        // The updating box gets the real app logo. The tui can only paint text
        // rows, so the image has to go in here, over the space the popup left.
        if self.app.updating {
            if let Some((nx, ny, nw, _nh)) = self.app.notice_rect {
                let size = 16.0;
                let c = egui::pos2(
                    origin.x + (nx as f32 + 3.0) * cell_w,
                    origin.y + (ny as f32 + 2.0) * cell_h,
                );
                let _ = nw;
                if let Some(tex) = &self.logo {
                    painter.image(
                        tex.id(),
                        egui::Rect::from_min_size(c, egui::vec2(size, size)),
                        egui::Rect::from_min_max(
                            egui::pos2(0.0, 0.0),
                            egui::pos2(1.0, 1.0),
                        ),
                        egui::Color32::WHITE,
                    );
                }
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
                            HotAction::Notice(_) => 3,
                        };
                        let idx = match z.action {
                            HotAction::Menu(i) => i,
                            HotAction::Action(i) => i,
                            HotAction::Setting(i) => i,
                            HotAction::Notice(i) => i,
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
        "../assets/branding/macncheese-256.png"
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
    // before elevating: with a separate admin account the elevated copy has a
    // different HKCU, and the browser would never see the handler
    roblox::register_protocols();
    #[cfg(windows)]
    ensure_admin();
    let size = if roblox::protocol_url_from_args().is_some() {
        splash::SIZE
    } else {
        egui::vec2(785.0, 494.0)
    };
    let mut vp = egui::ViewportBuilder::default()
        .with_title("cheesestrap")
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
    let res = eframe::run_native(
        "cheesestrap",
        options,
        Box::new(|cc| Ok(Box::new(CheeseApp::new(&cc.egui_ctx)))),
    );
    game::wait_for_game();
    res
}

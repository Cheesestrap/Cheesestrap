use ratatui::layout::{Constraint, Direction, Layout};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph};
use ratatui::Frame;

use crate::app::App;
use crate::theme::*;

#[derive(Clone, Copy)]
pub enum HotAction {
    Menu(usize),
    Action(usize),
    Setting(usize),
    Notice(usize),
}

pub struct HotZone {
    pub x: u16,
    pub y: u16,
    pub w: u16,
    pub action: HotAction,
}

fn panel(title: &str) -> Block<'_> {
    Block::default()
        .borders(Borders::ALL)
        .border_type(ratatui::widgets::BorderType::Rounded)
        .border_style(Style::default().fg(CRUST))
        .title_style(Style::default().fg(CHEESE).add_modifier(Modifier::BOLD))
        .title(Span::styled(format!(" {title} "), Style::default().fg(CHEESE)))
        .style(Style::default().bg(PANEL))
}

/// Draws a panel and returns where its text goes. That text has to be `LOWERED`,
/// which leaves half a line of room at the top and, one line shorter, at the
/// bottom.
fn text_panel(
    f: &mut Frame,
    title: &str,
    rect: ratatui::layout::Rect,
) -> ratatui::layout::Rect {
    f.render_widget(panel(title), rect);
    ratatui::layout::Rect::new(
        rect.x + 3,
        rect.y + 1,
        rect.width.saturating_sub(6),
        rect.height.saturating_sub(3),
    )
}

/// Turns a height in half lines into a row and the style that puts it there.
fn half_lines(top: u16, halves: u16) -> (u16, Style) {
    let style = if halves % 2 == 1 {
        Style::default().add_modifier(LOWERED)
    } else {
        Style::default()
    };
    (top + halves / 2, style)
}

/// Marks cells the window paints half a line lower. A full line between things
/// is too much and none is too little, and the grid knows nothing in between.
pub const LOWERED: Modifier = Modifier::SLOW_BLINK;

fn button(text: &str, ink: ratatui::style::Color, fill: ratatui::style::Color) -> Span<'static> {
    Span::styled(
        format!(" {text} "),
        Style::default().fg(ink).bg(fill).add_modifier(Modifier::BOLD),
    )
}

/// Log lines are coloured by how they start, which is enough to tell progress
/// from a result without tagging every call site.
fn log_style(line: &str) -> Style {
    if line.contains("fail") || line.contains("runtime: broken") {
        Style::default().fg(BAD)
    } else if line.starts_with("download") || line.starts_with("installing") {
        Style::default().fg(MELT)
    } else if line.starts_with("ready")
        || line.contains(" launched.")
        || (line.starts_with("webview2") && !line.contains("not installed"))
    {
        Style::default().fg(GOOD)
    } else if line.starts_with("version")
        || line.starts_with("latest")
        || line.starts_with("checking")
        || line.starts_with("updating")
    {
        Style::default().fg(CHEESE)
    } else {
        Style::default().fg(CREAM)
    }
}

fn status_lines(app: &App) -> Vec<Line<'_>> {
    let v = app.versions(app.page());
    let installed = v.installed.as_deref().unwrap_or("none");
    let latest = v.latest.as_deref().unwrap_or(if app.busy { "..." } else { "unknown" });
    vec![
        Line::from(vec![
            Span::styled("Cheesestrap: ", Style::default().fg(DIM)),
            Span::styled(
                crate::update::current(),
                Style::default().fg(CREAM).add_modifier(Modifier::BOLD),
            ),
        ]),
        Line::from(vec![
            Span::styled("installed:   ", Style::default().fg(DIM)),
            Span::styled(installed, Style::default().fg(GOOD)),
        ]),
        Line::from(vec![
            Span::styled("latest:      ", Style::default().fg(DIM)),
            Span::styled(latest, Style::default().fg(CHEESE)),
        ]),
    ]
}

/// Finds the panels in a drawn buffer as `(left, top, right, bottom)` cells.
///
/// The font leaves gaps between rows and its round corners are tiny, so the
/// window draws the frames itself and only needs to know where they are.
pub fn frames(buf: &ratatui::buffer::Buffer) -> Vec<(u16, u16, u16, u16)> {
    let area = buf.area;
    let is = |x: u16, y: u16, s: &str| buf[(x, y)].symbol() == s;
    let mut found = Vec::new();
    for y in 0..area.height {
        for x in (0..area.width).filter(|&x| is(x, y, "╭")) {
            let right = (x + 1..area.width).find(|&r| is(r, y, "╮"));
            let bottom = (y + 1..area.height).find(|&b| is(x, b, "╰"));
            if let (Some(right), Some(bottom)) = (right, bottom) {
                found.push((x, y, right, bottom));
            }
        }
    }
    found
}

/// Stand in for a switch. The window paints a real one over them.
pub const SWITCH_ON: &str = "\u{E000}";
pub const SWITCH_OFF: &str = "\u{E001}";
pub const SWITCH_W: usize = 4;

/// Whether the window paints this cell itself instead of writing it out.
pub fn is_painted(symbol: &str) -> bool {
    is_frame(symbol) || symbol == SWITCH_ON || symbol == SWITCH_OFF
}

/// A highlight or button, in cells.
#[derive(Debug, PartialEq)]
pub struct Patch {
    pub x: u16,
    pub y: u16,
    pub w: u16,
    pub h: u16,
    pub color: ratatui::style::Color,
    /// half a line further down
    pub low: bool,
}

/// The highlights and buttons in a drawn buffer, bottom ones first.
///
/// A highlighted row is one block over all its lines, also behind a button.
pub fn blocks(buf: &ratatui::buffer::Buffer) -> Vec<Patch> {
    let area = buf.area;
    let bg = |x: u16, y: u16| buf[(x, y)].bg;
    let plain = |x: u16, y: u16| bg(x, y) == PANEL || bg(x, y) == BG;
    // from x to the first cell that is different
    let run = |x: u16, same: &dyn Fn(u16) -> bool| {
        (x..area.width).find(|&i| !same(i)).unwrap_or(area.width) - x
    };
    let mut rows: Vec<Patch> = Vec::new();
    let mut buttons = Vec::new();
    for y in 0..area.height {
        let mut x = 0;
        while x < area.width {
            if plain(x, y) {
                x += 1;
                continue;
            }
            if bg(x, y) == HOVER && (x == 0 || plain(x - 1, y)) {
                let w = run(x, &|i| !plain(i, y));
                match rows.iter_mut().find(|r| r.x == x && r.w == w && r.y + r.h == y) {
                    Some(above) => above.h += 1,
                    None => {
                        let low = buf[(x, y)].modifier.contains(LOWERED);
                        rows.push(Patch { x, y, w, h: 1, color: HOVER, low });
                    }
                }
            }
            let color = bg(x, y);
            let w = run(x, &|i| bg(i, y) == color);
            if color != HOVER {
                let low = buf[(x, y)].modifier.contains(LOWERED);
                buttons.push(Patch { x, y, w, h: 1, color, low });
            }
            x += w;
        }
    }
    rows.extend(buttons);
    rows
}

/// Whether a cell is part of a frame and not text.
pub fn is_frame(symbol: &str) -> bool {
    matches!(symbol, "╭" | "╮" | "╰" | "╯" | "─" | "│")
}

pub fn draw(f: &mut Frame, app: &mut App, hot: &mut Vec<HotZone>) {
    hot.clear();
    let area = f.area();
    f.render_widget(
        Block::default().style(Style::default().bg(BG)),
        area,
    );

    // while the update box is up it owns the whole window. drawing the panels
    // underneath would peek out around it and look like a half open dialog.
    if app.update_screen() {
        draw_notice(f, app, area, hot);
        return;
    }

    if app.using_keyboard && app.show_hints {
        let rows = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Min(0), Constraint::Length(1)])
            .split(area);

        draw_main(f, app, rows[0], hot);

        f.render_widget(
            Paragraph::new(Line::from(vec![Span::styled(
                "  tab: panel   arrows: move   enter: go   esc: back   s: settings   q: quit",
                Style::default().fg(DIM),
            )])),
            rows[1],
        );
    } else {
        draw_main(f, app, area, hot);
    }
}

/// The update screen. While it is up nothing else is drawn, so it gets the
/// whole window. It also doubles as the progress display once update is
/// pressed.
fn draw_notice(
    f: &mut Frame,
    app: &mut App,
    area: ratatui::layout::Rect,
    hot: &mut Vec<HotZone>,
) {
    app.notice_rect = None;

    let w = (area.width as usize - 10).clamp(40, 56) as u16;
    let h: u16 = if app.updating { 7 } else { 8 };
    let rect = ratatui::layout::Rect::new(
        area.x + (area.width.saturating_sub(w)) / 2,
        area.y + (area.height.saturating_sub(h)) / 2,
        w,
        h,
    );
    app.notice_rect = Some((rect.x, rect.y, rect.width, rect.height));

    let inner_w = w.saturating_sub(2) as usize;
    let mut lines: Vec<Line<'_>> = vec![Line::from("")];

    if app.updating {
        let pct = app.update_pct;
        // egui paints the logo over the left of this row, keep it clear
        lines.push(Line::from(vec![
            Span::styled("        ", Style::default().fg(DIM)),
            Span::styled(
                "updating",
                Style::default().fg(CHEESE).add_modifier(Modifier::BOLD),
            ),
        ]));
        lines.push(Line::from(""));
        let bar_w = inner_w.saturating_sub(10).max(4);
        let filled = (bar_w * pct as usize / 100).min(bar_w);
        let bar: String = (0..bar_w)
            .map(|i| if i < filled { '#' } else { '.' })
            .collect();
        lines.push(Line::from(vec![
            Span::styled(format!("  {bar}  "), Style::default().fg(CHEESE)),
            Span::styled(format!("{pct:>3}%"), Style::default().fg(GOOD)),
        ]));
        f.render_widget(Paragraph::new(lines).block(panel("updating")), rect);
        return;
    }

    let rel = app.update.as_ref().expect("checked above");
    lines.push(Line::from(vec![Span::styled(
        format!(
            "  Cheesestrap {} is ready.",
            rel.version
        ),
        Style::default().fg(CHEESE).add_modifier(Modifier::BOLD),
    )]));
    lines.push(Line::from(vec![Span::styled(
        format!(
            "  you are running {}.",
            crate::update::current()
        ),
        Style::default().fg(CREAM),
    )]));
    lines.push(Line::from(""));

    // one button, there is no way past an update
    let label = "update";
    let x = inner_w / 2 - label.len() / 2;
    lines.push(Line::from(vec![
        Span::styled(" ".repeat(x), Style::default().fg(CREAM)),
        Span::styled(
            format!(" {label} "),
            Style::default().fg(BG).bg(SELECT).add_modifier(Modifier::BOLD),
        ),
    ]));
    // the button is the line we just pushed, count it instead of guessing an
    // offset off the panel height. off by one here and the click misses the
    // button entirely while it still lights up on hover.
    let button_row = rect.y + 1 + lines.len() as u16 - 1;
    f.render_widget(Paragraph::new(lines).block(panel("update available")), rect);

    hot.push(HotZone {
        x: rect.x + 1 + x as u16,
        y: button_row,
        w: label.len() as u16 + 2,
        action: HotAction::Notice(0),
    });
}

fn draw_main(
    f: &mut Frame,
    app: &App,
    area: ratatui::layout::Rect,
    hot: &mut Vec<HotZone>,
) {
    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(24), Constraint::Percentage(76)])
        .split(area);

    let items = [
        "play roblox",
        "roblox studio",
        "graphics",
        "experimental",
        "settings",
        "quit",
    ];
    f.render_widget(panel("menu"), cols[0]);
    for (i, name) in items.iter().enumerate() {
        let on = (app.using_keyboard && i == app.menu_idx)
            || app.hover == Some((0, i));
        let style = if on {
            Style::default().fg(BG).bg(SELECT).add_modifier(Modifier::BOLD)
        } else if i == app.menu_idx {
            // the page that is open
            Style::default().fg(CHEESE)
        } else {
            Style::default().fg(CREAM)
        };
        let (y, place) = half_lines(cols[0].y, 3 + i as u16 * 3);
        let row = ratatui::layout::Rect::new(
            cols[0].x + 2,
            y,
            cols[0].width.saturating_sub(4),
            1,
        );
        f.render_widget(Paragraph::new(format!(" {name}")).style(style.patch(place)), row);
        // a lowered one reaches into the next row
        for y in y..=y + (i as u16 + 1) % 2 {
            hot.push(HotZone {
                x: row.x,
                y,
                w: row.width,
                action: HotAction::Menu(i),
            });
        }
    }

    if let Some(rows) = app.settings() {
        draw_settings(f, app, rows, items[app.menu_idx], cols[1], hot);
        return;
    }

    let right = Layout::default()
        .direction(Direction::Vertical)
        // border and room, plus the three lines status_lines renders
        .constraints([Constraint::Length(6), Constraint::Min(0)])
        .split(cols[1]);

    let lowered = Style::default().add_modifier(LOWERED);
    let text = text_panel(f, app.page().name(), right[0]);
    f.render_widget(Paragraph::new(status_lines(app)).style(lowered), text);

    let btn = app.play_label();
    let play_on = (app.using_keyboard
        && app.focus == crate::app::Focus::Content
        && app.action_idx == 1)
        || app.hover == Some((1, 1));
    let folder_on = (app.using_keyboard
        && app.focus == crate::app::Focus::Content
        && app.action_idx == 0)
        || app.hover == Some((1, 0));
    let folder = if folder_on {
        button("open folder", BG, CHEESE)
    } else {
        button("open folder", CREAM, BUTTON)
    };
    let play = match (app.busy, play_on) {
        (true, _) => button(btn, DIM, BUTTON),
        (_, true) => button(btn, BG, CHEESE),
        _ => button(btn, CHEESE, BUTTON),
    };
    let (folder_w, play_w) = (folder.width() as u16, play.width() as u16);
    // next to the versions, on the middle one of the three lines
    let y = text.y + 1;
    let play_x = text.right().saturating_sub(play_w);
    let folder_x = play_x.saturating_sub(folder_w + 2);
    for (i, x, w, span) in [(0, folder_x, folder_w, folder), (1, play_x, play_w, play)] {
        f.render_widget(
            Paragraph::new(Line::from(span)).style(lowered),
            ratatui::layout::Rect::new(x, y, w, 1),
        );
        hot.extend([y, y + 1].map(|y| HotZone {
            x,
            y,
            w,
            action: HotAction::Action(i),
        }));
    }

    let text = text_panel(f, "log", right[1]);
    let log_lines: Vec<Line> = {
        let w = text.width.max(1) as usize;
        let inner = text.height.max(1) as usize;
        let len = app.log.len();
        let end = app.log_view_end.unwrap_or(len).min(len);
        // wrap every visible line, keep only as many wrapped rows as the box
        // is tall from the bottom, so the newest output is what stays up
        let mut rows: Vec<Line> = Vec::new();
        for l in &app.log[..end] {
            let style = log_style(l);
            let chars: Vec<char> = l.chars().collect();
            for chunk in chars.chunks(w) {
                rows.push(Line::from(vec![Span::styled(
                    chunk.iter().collect::<String>(),
                    style,
                )]));
            }
        }
        rows.split_off(rows.len().saturating_sub(inner))
    };
    f.render_widget(Paragraph::new(log_lines).style(lowered), text);
}

/// One thing on the graphics or settings page.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Setting {
    Msaa,
    Grass,
    Scaling,
    AltEnter,
    AccountAccess,
    BetterMatchmaking,
    BetterRandom,
    Discord,
    Logs,
    Hints,
    Update,
    Webview,
    Uninstall,
}

impl Setting {
    /// In the order they are on screen, `settings_idx` counts through these.
    pub const GRAPHICS: [Self; 4] = [
        Self::Msaa,
        Self::Grass,
        Self::Scaling,
        Self::AltEnter,
    ];
    pub const EXPERIMENTAL: [Self; 3] = [
        Self::AccountAccess,
        Self::BetterMatchmaking,
        Self::BetterRandom,
    ];
    pub const GENERAL: [Self; 6] = [
        Self::Discord,
        Self::Logs,
        Self::Hints,
        Self::Update,
        Self::Webview,
        Self::Uninstall,
    ];

    pub fn enabled(self, app: &App) -> bool {
        match self {
            Self::Update => !app.checking,
            Self::Webview => !app.webview_ok && !app.busy,
            Self::Uninstall => app.can_uninstall && !app.busy,
            Self::BetterRandom => app.better_matchmaking,
            _ => true,
        }
    }

    /// Whether it is more than on and off, left and right go through those.
    pub fn has_choices(self) -> bool {
        self == Self::Msaa
    }

    /// The next one up or down that can be pressed, or the same one again.
    pub fn step(app: &App, rows: &[Self], from: usize, down: bool) -> usize {
        let usable = |i: &usize| rows[*i].enabled(app);
        let next = if down {
            (from + 1..rows.len()).find(usable)
        } else {
            (0..from).rev().find(usable)
        };
        next.unwrap_or(from)
    }

    fn label(self) -> &'static str {
        match self {
            Self::Msaa => "smooth edges",
            Self::Grass => "hide grass",
            Self::Scaling => "ignore windows scaling",
            Self::AltEnter => "alt+enter",
            Self::AccountAccess => "allow Cheesestrap to access your roblox account",
            Self::BetterMatchmaking => "better matchmaking",
            Self::BetterRandom => "randomize better matchmaking server",
            Self::Discord => "discord presence",
            Self::Logs => "save logs",
            Self::Hints => "key hints",
            Self::Update => "Cheesestrap",
            Self::Webview => "webview2",
            Self::Uninstall => "uninstall roblox",
        }
    }

    fn about(self, app: &App) -> String {
        match self {
            Self::Msaa => "msaa, more looks better and costs fps".into(),
            Self::Grass => "no moving grass on terrain".into(),
            Self::Scaling => "only matters when windows is set above 100%".into(),
            Self::AltEnter => "real fullscreen instead of a borderless window".into(),
            Self::AccountAccess => {
                "call roblox apis as you, cookie never leaves this pc".into()
            }
            Self::BetterMatchmaking => "join a server in the region nearest to you".into(),
            Self::BetterRandom => "any server from that region, not just the first".into(),
            Self::Discord => "show the game you are playing on your profile".into(),
            Self::Logs => "write the log to the logs folder next to the app".into(),
            Self::Hints => "show the keys at the bottom while using the keyboard".into(),
            Self::Update => format!(
                "you have {}",
                crate::update::current()
            ),
            Self::Webview => "the runtime roblox shows its login with".into(),
            Self::Uninstall if !app.can_uninstall => "nothing is installed".into(),
            Self::Uninstall => "deletes roblox and studio, save your work first".into(),
        }
    }

    /// What sits at the right end of the row.
    fn control(self, app: &App, on: bool) -> Vec<Span<'static>> {
        let switch = |v: bool| {
            let mark = if v { SWITCH_ON } else { SWITCH_OFF };
            vec![Span::styled(mark.repeat(SWITCH_W), Style::default().fg(CREAM))]
        };
        let button = |text: &str| {
            if on {
                button(text, BG, CHEESE)
            } else {
                button(text, CREAM, BUTTON)
            }
        };
        let note = |text: &str, c| Span::styled(format!("{text}  "), Style::default().fg(c));
        let g = &app.graphics;
        match self {
            Self::Msaa => vec![button(g.msaa_name())],
            Self::Grass => switch(g.hide_grass),
            Self::Scaling => switch(g.ignore_scaling),
            Self::AltEnter => switch(g.alt_enter),
            Self::AccountAccess => switch(app.account_access),
            Self::BetterMatchmaking => switch(app.better_matchmaking),
            Self::BetterRandom if !app.better_matchmaking => {
                vec![note("needs better matchmaking", DIM)]
            }
            Self::BetterRandom => switch(app.better_matchmaking_random),
            Self::Discord => switch(crate::discord::enabled()),
            Self::Logs => switch(app.logs_to_file),
            Self::Hints => switch(app.show_hints),
            Self::Update if app.checking => vec![Span::styled("checking...", Style::default().fg(CHEESE))],
            Self::Update => {
                let c = match app.check_note {
                    n if n.starts_with("up to date") => GOOD,
                    n if n.starts_with("failed") => BAD,
                    _ => DIM,
                };
                vec![note(app.check_note, c), button("check")]
            }
            Self::Webview if app.webview_ok => {
                vec![Span::styled("installed", Style::default().fg(GOOD))]
            }
            Self::Webview if app.busy => vec![Span::styled("working...", Style::default().fg(CHEESE))],
            Self::Webview => vec![note("missing", BAD), button("repair")],
            Self::Uninstall if !self.enabled(app) => Vec::new(),
            Self::Uninstall if app.uninstall_confirming() => {
                vec![note("sure?", BAD), button("yes, delete")]
            }
            Self::Uninstall => vec![button("uninstall")],
        }
    }
}

fn draw_settings(
    f: &mut Frame,
    app: &App,
    rows: &[Setting],
    title: &str,
    area: ratatui::layout::Rect,
    hot: &mut Vec<HotZone>,
) {
    f.render_widget(panel(title), area);
    let inner_w = area.width.saturating_sub(4);
    for (i, setting) in rows.iter().enumerate() {
        // two lines each and half a line between them
        let halves = 3 + i as u16 * 5;
        let (y, place) = half_lines(area.y, halves);
        let (control_y, control_place) = half_lines(area.y, halves + 1);
        let row = ratatui::layout::Rect::new(area.x + 2, y, inner_w, 2);
        let enabled = setting.enabled(app);
        let on = enabled
            && (app.hover == Some((2, i))
                || (app.using_keyboard
                    && app.focus == crate::app::Focus::Content
                    && app.settings_idx == i));
        if on {
            f.render_widget(Block::default().style(place.bg(HOVER)), row);
        }
        // a missing runtime or a running check is news, not a dead row
        let dead = !enabled
            && matches!(*setting, Setting::Uninstall | Setting::BetterRandom);
        let ink = match (on, dead) {
            (true, _) => CHEESE,
            (_, true) => DIM,
            _ => CREAM,
        };
        f.render_widget(
            Paragraph::new(vec![
                Line::from(Span::styled(
                    format!(" {}", setting.label()),
                    Style::default().fg(ink).add_modifier(Modifier::BOLD),
                )),
                Line::from(Span::styled(
                    format!(" {}", setting.about(app)),
                    Style::default().fg(DIM),
                )),
            ])
            .style(place),
            row,
        );
        let control = Line::from(setting.control(app, on));
        let w = (control.width() as u16).min(inner_w);
        f.render_widget(
            Paragraph::new(control)
                .style(Style::default().remove_modifier(LOWERED).patch(control_place)),
            ratatui::layout::Rect::new(row.right().saturating_sub(w + 1), control_y, w, 1),
        );
        if enabled {
            hot.extend([y, y + 1].map(|y| HotZone {
                x: row.x,
                y,
                w: row.width,
                action: HotAction::Setting(i),
            }));
        }
    }
    if rows == Setting::GRAPHICS {
        let (y, place) = half_lines(area.y, 4 + rows.len() as u16 * 5);
        let note = [
            " counts from the next time roblox starts, studio is left alone.",
            " roblox can stop listening to any of these with an update.",
        ];
        f.render_widget(
            Paragraph::new(note.map(Line::from).to_vec()).style(place.fg(DIM)),
            ratatui::layout::Rect::new(area.x + 2, y, inner_w, 2),
        );
    }
    if rows == Setting::EXPERIMENTAL {
        let (y, place) = half_lines(area.y, 4 + rows.len() as u16 * 5);
        let note = [
            " experimental, may or may not work as intended.",
            " servers come from rovalra, the nearest region first.",
        ];
        f.render_widget(
            Paragraph::new(note.map(Line::from).to_vec()).style(place.fg(DIM)),
            ratatui::layout::Rect::new(area.x + 2, y, inner_w, 2),
        );
    }
}

#[cfg(test)]
mod frame_tests {
    use super::*;
    use ratatui::{backend::TestBackend, layout::Rect, Terminal};

    #[test]
    fn panels_are_found_with_their_titles() {
        let mut term = Terminal::new(TestBackend::new(30, 10)).unwrap();
        term.draw(|f| {
            f.render_widget(panel("menu"), Rect::new(0, 0, 10, 10));
            f.render_widget(panel("log"), Rect::new(11, 0, 19, 4));
            f.render_widget(panel("launch"), Rect::new(11, 5, 19, 5));
        })
        .unwrap();
        let got = frames(term.backend().buffer());
        assert_eq!(got, [(0, 0, 9, 9), (11, 0, 29, 3), (11, 5, 29, 9)]);
    }

    #[test]
    fn a_highlighted_row_goes_behind_its_button() {
        let mut term = Terminal::new(TestBackend::new(20, 4)).unwrap();
        term.draw(|f| {
            let all = f.area();
            f.render_widget(Block::default().style(Style::default().bg(PANEL)), all);
            let bg = |c| Block::default().style(Style::default().bg(c));
            f.render_widget(bg(HOVER), Rect::new(2, 1, 16, 2));
            f.render_widget(bg(CHEESE), Rect::new(10, 1, 5, 1));
        })
        .unwrap();
        let row = Patch { x: 2, y: 1, w: 16, h: 2, color: HOVER, low: false };
        let button = Patch { x: 10, y: 1, w: 5, h: 1, color: CHEESE, low: false };
        assert_eq!(blocks(term.backend().buffer()), [row, button]);
    }

    #[test]
    fn the_keys_skip_settings_that_cannot_be_pressed() {
        let (tx, rx) = std::sync::mpsc::channel();
        let mut app = App::new(tx, rx);
        let at = |s: Setting| Setting::GENERAL.iter().position(|x| *x == s).unwrap();
        app.busy = false;
        app.webview_ok = true;
        app.can_uninstall = true;
        assert_eq!(Setting::step(&app, &Setting::GENERAL, at(Setting::Update), true), at(Setting::Uninstall));
        assert_eq!(Setting::step(&app, &Setting::GENERAL, at(Setting::Uninstall), false), at(Setting::Update));
        app.can_uninstall = false;
        assert_eq!(Setting::step(&app, &Setting::GENERAL, at(Setting::Update), true), at(Setting::Update));
        assert_eq!(Setting::step(&app, &Setting::GENERAL, 0, false), 0);
    }
}

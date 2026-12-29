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
    if line.contains("fail") {
        Style::default().fg(BAD)
    } else if line.starts_with("download") || line.starts_with("installing") {
        Style::default().fg(MELT)
    } else if line.starts_with("ready")
        || line.contains(" launched.")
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
    let installed = app.installed.as_deref().unwrap_or("none");
    let latest = app.latest.as_deref().unwrap_or(if app.busy { "..." } else { "unknown" });
    vec![
        Line::from(vec![
            Span::styled("Cheesestrap: ", Style::default().fg(DIM)),
            Span::styled(
                env!("CARGO_PKG_VERSION"),
                Style::default().fg(CREAM).add_modifier(Modifier::BOLD),
            ),
        ]),
        Line::from(vec![
            Span::styled("mocktail:    ", Style::default().fg(DIM)),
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

pub fn draw(f: &mut Frame, app: &App, hot: &mut Vec<HotZone>) {
    hot.clear();
    let area = f.area();
    f.render_widget(
        Block::default().style(Style::default().bg(BG)),
        area,
    );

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

    let items = ["play roblox", "graphics", "settings", "quit"];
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
    let text = text_panel(f, "roblox", right[0]);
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
    OpenGl,
    Discord,
    Links,
    Hints,
    Remove,
}

impl Setting {
    /// In the order they are on screen, `settings_idx` counts through these.
    pub const GRAPHICS: [Self; 3] = [Self::Msaa, Self::Grass, Self::OpenGl];
    pub const GENERAL: [Self; 4] = [Self::Discord, Self::Links, Self::Hints, Self::Remove];

    pub fn enabled(self, app: &App) -> bool {
        self != Self::Remove || (app.installed.is_some() && !app.busy)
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
            Self::OpenGl => "use opengl",
            Self::Discord => "discord presence",
            Self::Links => "website play button",
            Self::Hints => "key hints",
            Self::Remove => "remove mocktail",
        }
    }

    fn about(self, app: &App) -> &'static str {
        match self {
            Self::Msaa => "msaa, more looks better and costs fps",
            Self::Grass => "no moving grass on terrain",
            Self::OpenGl => "only when roblox does not start with vulkan",
            Self::Discord => "show the game you are playing on your profile",
            Self::Links => "roblox links open Cheesestrap, also adds it to the app menu",
            Self::Hints => "show the keys at the bottom while using the keyboard",
            Self::Remove if app.installed.is_none() => "nothing is installed",
            Self::Remove => "roblox itself and your login are left alone",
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
        match self {
            Self::Msaa => vec![button(app.graphics.msaa_name())],
            Self::Grass => switch(app.graphics.hide_grass),
            Self::OpenGl => switch(app.graphics.opengl),
            Self::Discord => switch(app.discord),
            Self::Links => switch(app.links),
            Self::Hints => switch(app.show_hints),
            Self::Remove if !self.enabled(app) => Vec::new(),
            Self::Remove if app.remove_confirming() => vec![
                Span::styled("sure?  ", Style::default().fg(BAD)),
                button("yes, remove"),
            ],
            Self::Remove => vec![button("remove")],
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
        let ink = match (on, enabled) {
            (true, _) => CHEESE,
            (_, false) => DIM,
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
            " counts from the next time roblox starts.",
            " roblox can stop listening to any of these with an update.",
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
        let rows = &Setting::GENERAL;
        let last = rows.len() - 1;
        app.installed = Some("1.0.5".into());
        assert_eq!(Setting::step(&app, rows, last - 1, true), last);
        app.installed = None;
        assert_eq!(Setting::step(&app, rows, last - 1, true), last - 1);
        assert_eq!(Setting::step(&app, rows, 0, false), 0);
    }
}

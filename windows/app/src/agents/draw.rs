//! The agents and Inbox rings, and the rows of their cards, the pop-up and the alert. Plain values in, clicks out.
//! Everything an agent or a thread says is drawn as plain text, cut to its line.

use super::icons::{self, Icons};
use crate::palette::{BADGE, CLEAR, DISC, DISC_RIM, Palette, TEXTURE_TINT};
use crate::ring;
use eframe::egui::{
    self, Align, Color32, FontId, Galley, Painter, Pos2, Rect, Response, RichText, Sense, Stroke, StrokeKind,
    TextWrapMode, Ui, Vec2, pos2, text::LayoutJob, vec2,
};
use pulse_core::ProviderId;
use pulse_core::agents::{Agent, AgentBoard, AgentContext, App, board, popup};
use pulse_core::agents::{board::Row, board::RowState, board::Tone};
use pulse_core::inbox::{self, InboxBoard};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::SystemTime;

/// Rows the agents card shows before they scroll, and the Inbox's.
const MOST_AGENTS: usize = 10;
const MOST_THREADS: usize = 8;
const LIST_HEIGHT: f32 = 400.0;
/// Rows on the alert: a taller one would run off a small screen.
const MOST_ON_ALERT: usize = 6;

#[derive(Debug, PartialEq)]
pub enum Ask {
    Show(Agent),
    Clear(Agent),
    /// The pop-up's ×.
    Close,
    /// The pop-up's "N more need you".
    OpenCard,
}

fn display_name(app: App) -> &'static str {
    match app {
        App::Claude => ProviderId::Claude,
        App::Codex => ProviderId::Codex,
        App::Antigravity => ProviderId::Antigravity,
        App::Grok => ProviderId::Grok,
    }
    .display_name()
}

/// "fix-tests", or the app's name for an agent without one.
pub fn pane(agent: &Agent) -> &str {
    if agent.label.is_empty() { display_name(agent.app) } else { &agent.label }
}

/// "fix-tests on studio" for a pane on another PC.
pub fn place(agent: &Agent) -> String {
    if agent.host.is_empty() { pane(agent).to_owned() } else { format!("{} on {}", pane(agent), agent.host) }
}

pub fn title(count: usize) -> String {
    if count == 1 { "1 agent needs you".to_owned() } else { format!("{count} agents need you") }
}

fn joined(parts: &[&str], between: &str) -> String {
    parts.iter().filter(|p| !p.is_empty()).copied().collect::<Vec<_>>().join(between)
}

// The rings

pub fn agents_tone(board: &AgentBoard, palette: Palette) -> Option<Color32> {
    match board.tone() {
        Tone::Quiet => None,
        Tone::Waiting => Some(palette.waiting),
        Tone::Failed => Some(palette.alert),
    }
}

pub fn thread_color(tone: inbox::Tone, palette: Palette) -> Color32 {
    match tone {
        inbox::Tone::Stopped => palette.alert,
        inbox::Tone::Holding => palette.holding,
        inbox::Tone::Waiting => palette.waiting,
    }
}

fn band(painter: &Painter, center: Pos2, size: f32, tone: Option<Color32>, palette: Palette) {
    let percent = if tone.is_some() { 100.0 } else { 0.0 };
    ring::gauge(painter, center, size, percent, tone.unwrap_or(palette.track), palette);
}

/// A sculpted theme's disc stands on the slab: its own colour, or `fill`. Otherwise false, and nothing is drawn.
fn raised(painter: &Painter, center: Pos2, diameter: f32, fill: Option<Color32>, palette: Palette) -> bool {
    let groove = palette.groove();
    if let Some(groove) = groove {
        crate::themes::bubble(painter, center, diameter, fill, groove);
    }
    groove.is_some()
}

/// Each agent sits on its own disc, a lone one too: a plain icon would pass for its app's usage ring. The first, who
/// needs you most, is in front. With no agent at all a dimmed glyph keeps the ring's place.
pub fn agents_ring(
    painter: &Painter,
    center: Pos2,
    size: f32,
    board: &AgentBoard,
    held: bool,
    icons: &Icons,
    palette: Palette,
) {
    let tone = agents_tone(board, palette);
    let percent = if tone.is_some() { 100.0 } else { 0.0 };
    ring::open_gauge(painter, center, size, percent, tone.unwrap_or(palette.track), palette);
    let shown = board.bubbles();
    let count = shown.apps.len() + usize::from(shown.more > 0);
    if count == 0 {
        icons::people(painter, center, size * 0.36, palette.primary.gamma_multiply(0.5));
    }
    let (diameter, places) = board::bubble_places(count);
    let d = size * diameter;
    for (i, &(x, y)) in places.iter().enumerate().take(count).rev() {
        let center = center + vec2(x, y) * size;
        if !raised(painter, center, d, None, palette) {
            painter.circle_filled(center, d / 2.0 + 1.0, palette.surface);
            painter.circle(center, d / 2.0 - 0.3, DISC, Stroke::new(0.6, DISC_RIM));
        }
        if let Some(app) = shown.apps.get(i) {
            let idle = i >= shown.colour;
            let mut painter = painter.clone();
            painter.multiply_opacity(if idle { 0.6 } else { 1.0 });
            icons.paint(&painter, *app, idle, center, d * 0.66, TEXTURE_TINT);
        } else {
            // at the resting size there's room for the sign only
            let text = if size >= 40.0 { format!("+{}", shown.more) } else { "+".to_owned() };
            let font = FontId::proportional((size * 0.15).max(7.0));
            painter.text(center, egui::Align2::CENTER_CENTER, text, font, palette.on_bubble());
        }
    }
    let badge = (size * 0.28).max(11.0);
    let corner = (size - badge) / 2.0;
    let mark = |offset: Vec2, paint: fn(&Painter, Pos2, f32, Color32)| {
        if !raised(painter, center + offset, badge, Some(BADGE), palette) {
            painter.circle_filled(center + offset, badge / 2.0 + 1.0, palette.surface);
            painter.circle_filled(center + offset, badge / 2.0, BADGE);
        }
        paint(painter, center + offset, badge * 0.56, TEXTURE_TINT);
    };
    if board.just_finished() {
        mark(vec2(corner, -corner), icons::check);
    }
    if held {
        mark(vec2(corner, corner), icons::bell_off);
    }
}

pub fn inbox_ring(
    painter: &Painter,
    center: Pos2,
    size: f32,
    board: Option<&InboxBoard>,
    icons: &Icons,
    palette: Palette,
) {
    let tone = board.and_then(InboxBoard::tone).map(|tone| thread_color(tone, palette));
    band(painter, center, size, tone, palette);
    let mut painter = painter.clone();
    painter.multiply_opacity(if tone.is_some() { 1.0 } else { 0.5 });
    icons.inbox(&painter, center, size * 0.5, palette);
}

// Text

fn small(text: impl Into<String>, color: Color32) -> RichText {
    RichText::new(text).small().color(color)
}

fn medium(text: &str, color: Color32) -> RichText {
    RichText::new(text).size(12.0).variation(b"wght", 500.0).color(color)
}

/// `parts` one after the other, in at most `rows` lines of this width, cut with "…".
fn lines(ui: &Ui, parts: impl IntoIterator<Item = RichText>, width: f32, rows: usize) -> Arc<Galley> {
    let mut job = LayoutJob::default();
    for part in parts {
        part.append_to(&mut job, ui.style(), egui::FontSelection::Default, Align::Center);
    }
    job.wrap = egui::text::TextWrapping { max_width: width.max(1.0), max_rows: rows, ..Default::default() };
    job.break_on_newline = rows > 1;
    ui.fonts_mut(|fonts| fonts.layout_job(job))
}

fn header(ui: &mut Ui, title: &str, glyph: fn(&Painter, Pos2, f32, Color32), right: &str, palette: Palette) {
    let right = lines(ui, [small(right, palette.secondary)], f32::INFINITY, 1);
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(16.0, 20.0), Sense::hover());
        glyph(ui.painter(), rect.center(), 14.0, palette.primary);
        crate::semibold(ui, RichText::new(title).size(14.0), Sense::hover());
        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| ui.label(right));
    });
}

// An agent's row

struct Line<'a> {
    app: App,
    icon: f32,
    pane: &'a str,
    /// In grey after it.
    folder: &'a str,
    /// " on studio" after that, unless a heading says so.
    host: &'a str,
    state: String,
    state_color: Color32,
    detail: &'a str,
    /// At the second line's end: an idle agent's context.
    end: &'a str,
    /// Leaves room for the × on the second line.
    clears: bool,
    opacity: f32,
    selected: bool,
    padding: Vec2,
}

/// Room for " on ", a letter and the "…" of a PC's name.
const LEAST_HOST: f32 = 43.0;

/// How a row shares its first line between an agent's name, its folder and its PC. One text would be cut at its end,
/// where the last two are: this way the longest gives way first and something of each stays in sight.
fn shares(wanted: [f32; 3], room: f32) -> [f32; 3] {
    let share = |wanted: &[f32], mut room: f32| {
        let (mut got, mut order) = (wanted.to_vec(), (0..wanted.len()).collect::<Vec<_>>());
        order.sort_by(|a, b| wanted[*a].total_cmp(&wanted[*b]));
        for (i, left) in order.into_iter().zip((1..=wanted.len()).rev()) {
            got[i] = wanted[i].min(room / left as f32);
            room -= got[i];
        }
        got
    };
    let [name, folder, host] = wanted;
    let least = LEAST_HOST.min(host).min(room);
    let on = share(&wanted, room)[2].max(least);
    let rest = share(&[name, folder], room - on);
    [rest[0], rest[1], on]
}

/// The name, the folder and the PC, each cut to its share of the width.
fn agent_title(ui: &Ui, line: &Line, width: f32, palette: Palette) -> [Arc<Galley>; 3] {
    let folder = if line.folder.is_empty() { String::new() } else { format!(" {}", line.folder) };
    let quiet = |text| RichText::new(text).size(12.0).color(palette.secondary);
    let parts = [medium(line.pane, palette.primary), quiet(folder), quiet(on_host(line.host))];
    let whole = parts.clone().map(|part| lines(ui, [part], f32::INFINITY, 1));
    let room = shares([0, 1, 2].map(|i| whole[i].size().x), width.max(1.0));
    let cut = |i: usize| {
        let mut job = LayoutJob::clone(&whole[i].job);
        // at any letter, so that " on studio" never ends after its "on"
        job.wrap = egui::text::TextWrapping::truncate_at_width(room[i]);
        ui.fonts_mut(|fonts| fonts.layout_job(job))
    };
    [0, 1, 2].map(|i| if room[i] < whole[i].size().x { cut(i) } else { whole[i].clone() })
}

fn agent_line(ui: &mut Ui, line: &Line, icons: &Icons, palette: Palette) -> Response {
    let left = line.padding.x + line.icon + 8.0;
    let width = (ui.available_width() - left - line.padding.x).max(1.0);
    let quiet = palette.secondary;
    let state = lines(ui, [small(&line.state, line.state_color)], width, 1);
    let title = agent_title(ui, line, width - state.size().x - 8.0, palette);
    let top = title[0].size().y.max(state.size().y);
    let second = (!line.detail.is_empty() || line.clears || !line.end.is_empty()).then(|| {
        let end = lines(ui, [small(line.end, quiet)], width, 1);
        let taken = if line.clears { 21.0 } else { 0.0 } + if line.end.is_empty() { 0.0 } else { end.size().x + 8.0 };
        (lines(ui, [small(line.detail, quiet)], width - taken, 1), end)
    });
    let height = top + second.as_ref().map_or(0.0, |(detail, end)| 1.0 + detail.size().y.max(end.size().y).max(12.0));
    let size = vec2(ui.available_width(), height.max(line.icon) + 2.0 * line.padding.y);
    let (rect, response) = ui.allocate_exact_size(size, Sense::CLICK);
    let name = joined(&[line.pane, line.folder], " ") + &on_host(line.host);
    let spoken = joined(&[&name, &line.state, line.detail, line.end], ", ");
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &spoken));
    if !ui.is_rect_visible(rect) {
        return response;
    }
    let lit = if line.selected { 0.18 } else { f32::from(u8::from(response.hovered())) * 0.1 };
    ui.painter().rect_filled(rect, 9, if lit > 0.0 { palette.primary.gamma_multiply(lit) } else { CLEAR });
    let mut painter = ui.painter().clone();
    painter.multiply_opacity(line.opacity);
    let origin = rect.min + line.padding;
    let icon = origin + vec2(line.icon / 2.0, line.icon / 2.0 + 1.0);
    icons.paint(&painter, line.app, false, icon, line.icon, palette.primary);
    let (start, right) = (rect.left() + left, rect.right() - line.padding.x);
    let mut x = start;
    for part in title {
        let (at, wide) = (pos2(x, origin.y + (top - part.size().y) / 2.0), part.size().x);
        painter.galley(at, part, palette.primary);
        x += wide;
    }
    let (w, h) = (state.size().x, state.size().y);
    painter.galley(pos2(right - w, origin.y + (top - h) / 2.0), state, quiet);
    if let Some((detail, end)) = second {
        let y = origin.y + top + 1.0;
        painter.galley(pos2(start, y), detail, quiet);
        painter.galley(pos2(right - end.size().x, y), end, quiet);
    }
    response
}

fn on_host(host: &str) -> String {
    if host.is_empty() { String::new() } else { format!(" on {host}") }
}

fn state_color(state: RowState, palette: Palette) -> Color32 {
    match state {
        RowState::Waiting => palette.waiting,
        RowState::Failed => palette.alert,
        _ => palette.secondary,
    }
}

fn row_heading(ui: &mut Ui, screen: bool, name: &str, rest: &str, palette: Palette) {
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.add_space(8.0);
        if screen {
            let (rect, _) = ui.allocate_exact_size(vec2(17.0, 12.0), Sense::hover());
            icons::screen(ui.painter(), rect.left_center() + vec2(6.0, 0.0), 11.0, palette.secondary);
        }
        // a long name gives way, its counts never do
        let bold = |text: &str| small(text, palette.secondary).variation(b"wght", 600.0);
        let rest = lines(ui, [bold(rest)], f32::INFINITY, 1);
        let name = lines(ui, [bold(name)], ui.available_width() - rest.size().x - 8.0, 1);
        ui.label(name);
        ui.label(rest);
    });
    ui.add_space(2.0);
}

/// What the rows of the card and the alert are drawn from.
pub struct Rows<'a> {
    pub now: SystemTime,
    pub contexts: &'a HashMap<String, AgentContext>,
    /// The row the keyboard is on, and whether to bring it into view.
    pub selected: Option<&'a str>,
    pub follow: bool,
    /// The card, not the alert: with a × on its failed rows, and a tip, which would cover the alert's next name.
    pub card: bool,
    pub icons: &'a Icons,
    pub palette: Palette,
}

impl Rows<'_> {
    /// A line between those who need you and the rest, and the idle ones under their own heading. With agents on more
    /// than one PC, each PC's rows come under a heading with its counts.
    fn draw(&self, ui: &mut Ui, rows: &[Row], hosts: &[(String, AgentBoard)]) -> Option<Ask> {
        let palette = self.palette;
        let mut ask = None;
        ui.spacing_mut().item_spacing.y = 0.0;
        for (i, row) in rows.iter().enumerate() {
            let (agent, before) = (&row.agent, i.checked_sub(1).map(|i| &rows[i]));
            let starts = before.is_none_or(|b| b.agent.host != agent.host);
            let host = hosts.iter().find(|(host, _)| starts && *host == agent.host);
            let idle_starts = row.state == RowState::Idle && (starts || before.unwrap().state != RowState::Idle);
            if let Some(before) = before
                && (host.is_some() || idle_starts || (before.needs_you() && !row.needs_you()))
            {
                let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 3.0), Sense::hover());
                let rule = Stroke::new(1.0, palette.primary.gamma_multiply(0.12));
                ui.painter().hline(rect.shrink2(vec2(8.0, 0.0)).x_range(), rect.center().y, rule);
            }
            if let Some((host, board)) = host {
                let name = if host.is_empty() { "This PC" } else { host };
                row_heading(ui, true, name, &format!(" · {}", board.summary()), palette);
            }
            if idle_starts && !starts {
                let same = |r: &&Row| r.agent.host == agent.host;
                row_heading(ui, false, "", &format!("Idle · {}", rows[i..].iter().take_while(same).count()), palette);
            }
            let clears = self.card && row.state == RowState::Failed;
            let context = self.contexts.get(&agent.id).filter(|_| row.state == RowState::Idle);
            let line = Line {
                app: agent.app,
                icon: 17.0,
                pane: pane(agent),
                folder: row.folder(),
                host: if hosts.is_empty() { &agent.host } else { "" },
                state: row.state_text(self.now),
                state_color: state_color(row.state, palette),
                detail: &popup::line(&agent.msg),
                end: &context.map(AgentContext::text).unwrap_or_default(),
                clears,
                opacity: if matches!(row.state, RowState::Working | RowState::Idle) { 0.78 } else { 1.0 },
                selected: self.selected == Some(agent.id.as_str()),
                padding: vec2(8.0, 5.0),
            };
            let mut response = ui.push_id(&agent.id, |ui| agent_line(ui, &line, self.icons, palette)).inner;
            if self.card {
                response = response.on_hover_text("Show in Rex");
            }
            if line.selected && self.follow {
                response.scroll_to_me(None);
            }
            if response.clicked() {
                ask = Some(Ask::Show(agent.clone()));
            }
            if clears {
                let corner = response.rect.right_bottom() - vec2(4.0, 1.0);
                let target = Rect::from_min_max(corner - Vec2::splat(21.0), corner);
                let clear = ui.interact(target, response.id.with("clear"), Sense::CLICK);
                let name = format!("Clear the failed mark on {}", place(agent));
                clear.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
                ui.painter().circle_filled(target.center(), 6.5, palette.primary.gamma_multiply(0.14));
                icons::cross(ui.painter(), target.center(), 5.0, palette.primary);
                if clear.on_hover_text("Clear this failed mark. Nothing changes in Rex.").clicked() {
                    ask = Some(Ask::Clear(agent.clone()));
                }
            }
        }
        ask
    }

    /// The agents card. `hold`: its last line while a quiet rule holds the sound.
    pub fn card(&self, ui: &mut Ui, board: &AgentBoard, hold: Option<&str>) -> Option<Ask> {
        let palette = self.palette;
        header(ui, "Agents", icons::people, &board.summary(), palette);
        ui.add_space(6.0);
        if board.rows.is_empty() {
            ui.label(small("No agents are open in Rex.", palette.secondary));
            return None;
        }
        let ask = list(ui, board.rows.len() > MOST_AGENTS, |ui| self.draw(ui, &board.card_rows(), &board.hosts()));
        if let Some(hold) = hold {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(Vec2::splat(13.0), Sense::hover());
                icons::bell_off(ui.painter(), rect.center(), 11.0, palette.secondary);
                ui.label(small(hold, palette.secondary));
            });
        }
        ask
    }

    /// The agents' part of the alert in the middle of the screen.
    pub fn alert(&self, ui: &mut Ui, rows: &[Row], finished: &[Row], after: Option<&str>) -> Option<Ask> {
        let palette = self.palette;
        ui.vertical_centered(|ui| {
            let (rect, _) = ui.allocate_exact_size(vec2(40.0, 34.0), Sense::hover());
            icons::people(ui.painter(), rect.center(), 34.0, palette.waiting);
            crate::semibold(ui, RichText::new(title(rows.len())).heading(), Sense::hover());
            if let Some(after) = after {
                ui.label(RichText::new(after).color(palette.secondary));
            }
        });
        ui.separator();
        let ask = ui.scope(|ui| self.draw(ui, &rows[..rows.len().min(MOST_ON_ALERT)], &[])).inner;
        let more = if rows.len() > MOST_ON_ALERT { popup::more(rows.len() - MOST_ON_ALERT) } else { String::new() };
        let names = finished.iter().map(|r| place(&r.agent)).collect::<Vec<_>>().join(", ");
        let done =
            if finished.is_empty() { String::new() } else { format!("{} more finished: {names}", finished.len()) };
        let more = joined(&[&more, &done], ". ");
        if !more.is_empty() {
            ui.add_space(4.0);
            ui.vertical_centered(|ui| ui.add(egui::Label::new(small(more, palette.secondary)).wrap()));
        }
        ask
    }
}

/// Rows whose highlight reaches past the text's edges. More than fit a small screen scroll.
fn list<R>(ui: &mut Ui, scrolls: bool, rows: impl FnOnce(&mut Ui) -> R) -> R {
    let wide = |ui: &mut Ui| egui::Frame::NONE.outer_margin(egui::Margin::symmetric(-8, 0)).show(ui, rows).inner;
    if scrolls {
        // its full height even while the window is still growing to it
        let area = egui::ScrollArea::vertical().min_scrolled_height(LIST_HEIGHT).max_height(LIST_HEIGHT);
        area.show(ui, wide).inner
    } else {
        ui.scope(wide).inner
    }
}

/// The pop-up: whoever needs you, one row each with what it waits on. The × shows while the pointer is on it.
pub fn popup(
    ui: &mut Ui,
    rows: &[Row],
    details: &HashMap<String, String>,
    now: SystemTime,
    icons: &Icons,
    palette: Palette,
) -> Option<Ask> {
    let body = ui.max_rect();
    let mut ask = None;
    egui::Frame::NONE.inner_margin(egui::Margin::symmetric(5, 7)).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 1.0;
        for row in rows.iter().take(popup::MOST) {
            let agent = &row.agent;
            let line = Line {
                app: agent.app,
                icon: 15.0,
                pane: pane(agent),
                folder: row.folder(),
                host: &agent.host,
                state: row.short_state(now),
                state_color: state_color(row.state, palette),
                detail: details.get(&agent.id).map_or("", String::as_str),
                end: "",
                clears: false,
                opacity: 1.0,
                selected: false,
                padding: vec2(8.0, 4.0),
            };
            if ui.push_id(&agent.id, |ui| agent_line(ui, &line, icons, palette)).inner.clicked() {
                ask = Some(Ask::Show(agent.clone()));
            }
        }
        if rows.len() > popup::MOST {
            let text = small(popup::more(rows.len() - popup::MOST), palette.secondary);
            let more = ui.horizontal(|ui| {
                ui.add_space(8.0);
                ui.add(egui::Label::new(text).selectable(false).sense(Sense::CLICK))
            });
            if more.inner.clicked() {
                ask = Some(Ask::OpenCard);
            }
        }
    });
    if ui.rect_contains_pointer(body) {
        let target = Rect::from_min_size(body.min, Vec2::splat(15.0));
        let close = ui.interact(target, ui.scope_id().with("close pop-up"), Sense::CLICK);
        close.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Close the agents pop-up"));
        let rim = Stroke::new(0.6, palette.primary.gamma_multiply(0.3));
        ui.painter().circle(target.center(), 7.2, palette.surface, rim);
        icons::cross(ui.painter(), target.center(), 5.0, palette.primary);
        if close.on_hover_text("Close until another agent needs you").clicked() {
            ask = Some(Ask::Close);
        }
    }
    ask
}

// The Inbox's card

/// `Some(None)`: open the Inbox itself.
pub fn inbox_card(
    ui: &mut Ui,
    board: Option<&InboxBoard>,
    now: SystemTime,
    palette: Palette,
) -> Option<Option<String>> {
    let count = board.map_or(0, InboxBoard::number);
    let right = if count > 0 { format!("{count} waiting") } else { String::new() };
    header(ui, "Plannotator Inbox", icons::tray, &right, palette);
    ui.add_space(6.0);
    let mut open = None;
    match board {
        Some(board) if count > 0 => list(ui, count > MOST_THREADS, |ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            for thread in &board.threads {
                if thread_row(ui, thread, now, palette).clicked() {
                    open = Some(Some(thread.id.clone()));
                }
            }
        }),
        _ => {
            let text =
                if board.is_none() { "Pulse can't read the Inbox right now." } else { "Nothing is waiting on you." };
            ui.label(small(text, palette.secondary));
        }
    }
    ui.add_space(6.0);
    let button = RichText::new("Open the Inbox").small().variation(b"wght", 500.0).color(palette.toggle_on);
    let button = ui.add(egui::Label::new(button).selectable(false).sense(Sense::click()));
    if button.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
        open = Some(None);
    }
    open
}

fn thread_row(ui: &mut Ui, thread: &inbox::Thread, now: SystemTime, palette: Palette) -> Response {
    let detail = thread.detail(now);
    let width = ui.available_width() - 31.0;
    let title = lines(ui, [medium(&thread.title, palette.primary)], width, 2);
    let below = (!detail.is_empty()).then(|| lines(ui, [small(&detail, palette.secondary)], width, 1));
    let height = title.size().y + below.as_ref().map_or(0.0, |g| 2.0 + g.size().y) + 8.0;
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::CLICK);
    let spoken = joined(&[&thread.title, thread.tone.words(), &detail], ", ");
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &spoken));
    if response.hovered() {
        ui.painter().rect(rect, 9, palette.primary.gamma_multiply(0.1), Stroke::NONE, StrokeKind::Inside);
    }
    let origin = rect.min + vec2(8.0, 4.0);
    ui.painter().circle_filled(origin + vec2(3.5, 8.0), 3.5, thread_color(thread.tone, palette));
    let text = origin + vec2(15.0, 0.0);
    let y = title.size().y + 2.0;
    ui.painter().galley(text, title, palette.primary);
    if let Some(below) = below {
        ui.painter().galley(text + vec2(0.0, y), below, palette.secondary);
    }
    response.on_hover_text("Open in the Inbox")
}

/// One of a few choices, for the pane: the index picked.
pub fn pick(ui: &mut Ui, name: &str, selected: &str, choices: &[String]) -> Option<usize> {
    let mut picked = None;
    let list = egui::ComboBox::from_id_salt(name).width(104.0).wrap_mode(TextWrapMode::Extend).selected_text(selected);
    let list = list.show_ui(ui, |ui| {
        for (i, choice) in choices.iter().enumerate() {
            if ui.selectable_label(choice == selected, choice).clicked() {
                picked = Some(i);
            }
        }
    });
    ui.ctx().accesskit_node_builder(list.response.id, |node| node.set_label(name));
    picked
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What shows of the name, the folder and the PC in this width.
    fn shown(name: &str, folder: &str, host: &str, width: f32) -> [String; 3] {
        let mut shown = Default::default();
        let mut out = egui::Context::default().run_ui(Default::default(), |ui| {
            let line = Line {
                app: App::Claude,
                icon: 17.0,
                pane: name,
                folder,
                host,
                state: String::new(),
                state_color: CLEAR,
                detail: "",
                end: "",
                clears: false,
                opacity: 1.0,
                selected: false,
                padding: Vec2::ZERO,
            };
            let title = agent_title(ui, &line, width, Palette::of(Default::default(), true));
            let wide: f32 = title.iter().map(|part| part.size().x).sum();
            assert!(wide <= width + 0.5, "{wide} in {width}");
            assert!(title.iter().all(|part| part.rows.len() == 1));
            shown = title.map(|part| part.rows[0].text());
        });
        out.textures_delta.clear();
        shown
    }

    const LONG: &str = "Fix search results after switching tabs";
    const DEEP: &str = "search-results-after-switching-tabs";

    /// The start of each part that has to be in sight, "" for one that isn't there.
    fn starts(shown: &[String; 3], with: [&str; 3]) {
        for (part, start) in shown.iter().zip(with) {
            assert!(part.starts_with(start) && part.is_empty() == start.is_empty(), "{shown:?}, not {with:?}");
        }
    }

    #[test]
    fn a_long_name_leaves_its_folder_and_pc_in_sight() {
        assert_eq!(shown("Search", "garden", "", 145.0), ["Search", " garden", ""]);
        let long = shown(LONG, "garden", "", 145.0);
        assert!(long[0].starts_with("Fix search") && long[0].ends_with('…') && long[1] == " garden", "{long:?}");
        starts(&shown(LONG, "garden", "studio", 145.0), ["F", " garden", " on s"]);
        starts(&shown(LONG, DEEP, "", 145.0), ["Fix sea", " search", ""]);
    }

    #[test]
    fn a_long_pc_name_leaves_the_name_and_folder_in_sight() {
        starts(&shown("Search", "garden", "studio-macbook", 145.0), ["Search", " garden", " on st"]);
    }

    #[test]
    fn a_long_wait_leaves_a_letter_of_the_pc_after_its_on() {
        for width in [109.0, 100.0] {
            starts(&shown(LONG, DEEP, "studio-macbook", width), ["F", " s", " on s"]);
        }
    }
}

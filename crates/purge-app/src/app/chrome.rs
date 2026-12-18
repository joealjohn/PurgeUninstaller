//! Window chrome (title bar, tabs, summary, status bar), as in Veyron.

use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, CursorIcon, Key, Layout, Modifiers, Rect, ResizeDirection, Sense, Stroke,
    StrokeKind, ViewportCommand, pos2, vec2,
};
use purge_core::programs::Kind;

use super::{App, Tab};
use crate::theme;
use crate::widgets::{self, Glyph, fmt_bytes};

const EDGE: f32 = 5.0;

const TABS: [(Tab, &str); 7] = [
    (Tab::Programs, "Programs"),
    (Tab::Games, "Games"),
    (Tab::Store, "Store apps"),
    (Tab::Leftovers, "Leftovers"),
    (Tab::Startup, "Startup"),
    (Tab::History, "History"),
    (Tab::Settings, "Settings"),
];

fn edge_at(ctx: &egui::Context) -> Option<ResizeDirection> {
    if ctx.input(|i| i.viewport().maximized.unwrap_or(false)) {
        return None;
    }
    let pos = ctx.input(|i| i.pointer.hover_pos())?;
    let r = ctx.viewport_rect();
    let (l, rt, t, b) = (pos.x < r.left() + EDGE, pos.x > r.right() - EDGE, pos.y < r.top() + EDGE, pos.y > r.bottom() - EDGE);
    Some(match (l, rt, t, b) {
        (true, _, true, _) => ResizeDirection::NorthWest,
        (_, true, true, _) => ResizeDirection::NorthEast,
        (true, _, _, true) => ResizeDirection::SouthWest,
        (_, true, _, true) => ResizeDirection::SouthEast,
        (true, ..) => ResizeDirection::West,
        (_, true, ..) => ResizeDirection::East,
        (_, _, true, _) => ResizeDirection::North,
        (_, _, _, true) => ResizeDirection::South,
        _ => return None,
    })
}

pub fn resize_edges(ctx: &egui::Context) {
    let Some(dir) = edge_at(ctx) else { return };
    ctx.set_cursor_icon(match dir {
        ResizeDirection::North | ResizeDirection::South => CursorIcon::ResizeVertical,
        ResizeDirection::East | ResizeDirection::West => CursorIcon::ResizeHorizontal,
        ResizeDirection::NorthWest | ResizeDirection::SouthEast => CursorIcon::ResizeNwSe,
        ResizeDirection::NorthEast | ResizeDirection::SouthWest => CursorIcon::ResizeNeSw,
    });
    if ctx.input(|i| i.pointer.primary_pressed()) {
        ctx.send_viewport_cmd(ViewportCommand::BeginResize(dir));
    }
}

/// A filled accent button (the page's main action).
pub fn accent_button(ui: &mut egui::Ui, text: &str, enabled: bool) -> egui::Response {
    let galley = ui.painter().layout_no_wrap(text.into(), theme::strong(13.0), theme::INK);
    let (r, resp) = ui.allocate_exact_size(vec2(galley.size().x + 32.0, 34.0), if enabled { Sense::click() } else { Sense::hover() });
    let fill = match (enabled, resp.hovered()) {
        (false, _) => theme::HOVER_STRONG,
        (true, true) => Color32::from_rgb(0x6c, 0xcd, 0xff),
        (true, false) => theme::ACCENT,
    };
    ui.painter().rect_filled(r, CornerRadius::same(6), fill);
    let ink = if enabled { Color32::from_rgb(0x0b, 0x1a, 0x24) } else { theme::INK3 };
    ui.painter().text(r.center(), Align2::CENTER_CENTER, text, theme::strong(13.0), ink);
    if enabled { resp.on_hover_cursor(CursorIcon::PointingHand) } else { resp }
}

/// A quiet outlined button.
pub fn plain_button(ui: &mut egui::Ui, text: &str) -> egui::Response {
    let galley = ui.painter().layout_no_wrap(text.into(), theme::text(13.0), theme::INK);
    let (r, resp) = ui.allocate_exact_size(vec2(galley.size().x + 28.0, 34.0), Sense::click());
    ui.painter().rect_filled(r, CornerRadius::same(6), if resp.hovered() { theme::HOVER_STRONG } else { theme::CONTROL });
    ui.painter().rect_stroke(r, CornerRadius::same(6), Stroke::new(1.0, theme::STROKE_STRONG), StrokeKind::Inside);
    ui.painter().text(r.center(), Align2::CENTER_CENTER, text, theme::text(13.0), theme::INK);
    resp
}

impl App {
    pub(super) fn shortcuts(&mut self, ctx: &egui::Context) {
        if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::F)) {
            ctx.memory_mut(|m| m.request_focus(self.search_id));
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::F5)) {
            match self.tab {
                Tab::Leftovers => self.start_scan(),
                Tab::Startup => self.load_startup(),
                Tab::History => self.load_history(),
                _ if !self.loading => self.reload(),
                _ => {}
            }
        }
        if ctx.memory(|m| m.has_focus(self.search_id)) && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            self.search.clear();
        }
    }

    pub(super) fn toolbar(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let rect = ui.max_rect();
        let bar = ui.interact(rect, egui::Id::unique("titlebar"), Sense::click_and_drag());
        let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
        if bar.drag_started() && edge_at(&ctx).is_none() {
            ctx.send_viewport_cmd(ViewportCommand::StartDrag);
        }
        if bar.double_clicked() {
            ctx.send_viewport_cmd(ViewportCommand::Maximized(!maximized));
        }

        let p = ui.painter();
        let icon = Rect::from_center_size(pos2(rect.left() + 24.0, rect.center().y), vec2(22.0, 22.0));
        p.image(self.logo.id(), icon, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        p.text(pos2(rect.left() + 42.0, rect.center().y), Align2::LEFT_CENTER, "Purge", theme::text(14.0), theme::INK);

        let mut x = rect.right();
        for g in [Glyph::Close, if maximized { Glyph::Restore } else { Glyph::Maximize }, Glyph::Minimize] {
            let r = Rect::from_min_size(pos2(x - 46.0, rect.top()), vec2(46.0, 32.0));
            let resp = ui.interact(r, egui::Id::unique(("winbtn", g as u8)), Sense::click());
            if resp.hovered() {
                ui.painter().rect_filled(r, CornerRadius::ZERO, if g == Glyph::Close { theme::CLOSE_HOVER } else { theme::HOVER_STRONG });
            }
            widgets::glyph(ui.painter(), r.center(), g, theme::INK);
            if resp.clicked() {
                ctx.send_viewport_cmd(match g {
                    Glyph::Close => ViewportCommand::Close,
                    Glyph::Minimize => ViewportCommand::Minimized(true),
                    _ => ViewportCommand::Maximized(!maximized),
                });
            }
            x -= 46.0;
        }

        let w = theme::SEARCH_W.min(rect.width() - 2.0 * 170.0).max(160.0);
        let sr = Rect::from_center_size(rect.center(), vec2(w, 32.0));
        let focused = ctx.memory(|m| m.has_focus(self.search_id));
        ui.painter().rect_filled(sr, CornerRadius::same(6), theme::CONTROL);
        ui.painter().rect_stroke(sr, CornerRadius::same(6), Stroke::new(1.0, if focused { theme::ACCENT } else { theme::STROKE }), StrokeKind::Inside);
        widgets::magnifier(ui.painter(), pos2(sr.left() + 17.0, sr.center().y), theme::INK2);
        let edit = egui::TextEdit::singleline(&mut self.search)
            .id(self.search_id)
            .hint_text(egui::RichText::new("Search name, publisher or folder").color(theme::INK3))
            .frame(egui::Frame::NONE)
            .background_color(Color32::TRANSPARENT)
            .font(theme::text(13.0))
            .margin(egui::Margin::ZERO);
        ui.put(Rect::from_min_max(pos2(sr.left() + 32.0, sr.top() + 7.0), pos2(sr.right() - 64.0, sr.bottom() - 6.0)), edit);
        if !focused && self.search.is_empty() {
            let kr = Rect::from_min_size(pos2(sr.right() - 52.0, sr.center().y - 9.0), vec2(44.0, 18.0));
            ui.painter().rect_stroke(kr, CornerRadius::same(4), Stroke::new(1.0, theme::STROKE_STRONG), StrokeKind::Inside);
            ui.painter().text(kr.center(), Align2::CENTER_CENTER, "Ctrl+F", theme::text(11.0), theme::INK3);
        }
    }

    pub(super) fn nav(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            for (t, name) in TABS {
                let galley = ui.painter().layout_no_wrap(name.into(), theme::text(14.0), theme::INK);
                let (r, resp) = ui.allocate_exact_size(vec2(galley.size().x + 28.0, 36.0), Sense::click());
                let on = self.tab == t;
                if resp.hovered() && !on {
                    ui.painter().rect_filled(r.shrink2(vec2(0.0, 2.0)), CornerRadius::same(4), theme::HOVER);
                }
                ui.painter().galley(
                    pos2(r.center().x - galley.size().x / 2.0, r.center().y - galley.size().y / 2.0 - 2.0),
                    galley,
                    if on { theme::INK } else { theme::INK2 },
                );
                if on {
                    let ind = Rect::from_center_size(pos2(r.center().x, r.bottom() - 3.0), vec2(16.0, 3.0));
                    ui.painter().rect_filled(ind, CornerRadius::same(2), theme::ACCENT);
                }
                if resp.clicked() && self.tab != t {
                    self.tab = t;
                    self.search.clear();
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let label = if self.clean_after_scan { "Scanning…" } else { "Clean all junk" };
                if accent_button(ui, label, self.busy.is_none() && !self.clean_after_scan)
                    .on_hover_text(
                        "Moves everything rated Safe into quarantine in one click: shortcuts and startup entries\nto missing programs, empty leftover folders, dead uninstall entries, old temporary files.\nNothing rated Review is touched. Undo it any time from History.",
                    )
                    .clicked()
                {
                    self.clean_all_junk();
                }
            });
        });
    }

    pub(super) fn summary(&self, ui: &mut egui::Ui) {
        let rect = ui.max_rect();
        let p = ui.painter();
        p.rect_filled(rect, theme::RADIUS, theme::LAYER);
        p.rect_stroke(rect, theme::RADIUS, Stroke::new(1.0, theme::STROKE), StrokeKind::Inside);

        let desktop: Vec<_> = self.programs.iter().filter(|p| p.kind != Kind::Store).collect();
        let total: u64 = desktop.iter().map(|p| p.size).sum();
        let games: Vec<_> = self.programs.iter().filter(|p| p.kind == Kind::Game).collect();
        let game_size: u64 = games.iter().map(|p| p.size).sum();
        let (free, disk_total) = self.disk.unwrap_or((0, 0));
        let split = |s: String| -> (String, String) {
            match s.rsplit_once(' ') {
                Some((a, b)) => (a.to_owned(), b.to_owned()),
                None => (s, String::new()),
            }
        };
        let (t_big, t_unit) = split(fmt_bytes(total));
        let (g_big, g_unit) = split(fmt_bytes(game_size));
        let (f_big, f_unit) = split(fmt_bytes(free));
        let found: u64 = self.leftovers.iter().map(|l| l.size).sum();
        let safe = self.leftovers.iter().filter(|l| l.rating == purge_core::leftovers::Rating::Safe).count();
        let (l_big, l_unit, l_sub) = if self.scanning {
            ("…".to_owned(), String::new(), "Scanning…".to_owned())
        } else if self.scanned.is_some() {
            let (a, b) = split(fmt_bytes(found));
            (a, b, format!("{} found · {safe} rated Safe", self.leftovers.len()))
        } else {
            ("—".to_owned(), String::new(), "Not scanned yet: open Leftovers".to_owned())
        };
        let cells = [
            ("Installed", theme::CPU, t_big, t_unit, crate::widgets::count(desktop.len(), "programs"), String::new()),
            ("Games", theme::GPU, g_big, g_unit, crate::widgets::count(games.len(), "games"), String::new()),
            ("Leftovers", theme::IO, l_big, l_unit, l_sub, String::new()),
            (
                "Disk",
                theme::NET,
                f_big,
                format!("{f_unit} free"),
                format!("{} total", fmt_bytes(disk_total)),
                purge_core::disk::system_drive_letter(),
            ),
        ];
        let w = rect.width() / cells.len() as f32;
        for (i, (label, color, big, unit, sub, cap)) in cells.iter().enumerate() {
            let c = Rect::from_min_size(pos2(rect.left() + w * i as f32, rect.top()), vec2(w, rect.height()));
            if i > 0 {
                p.line_segment([pos2(c.left(), c.top() + 1.0), pos2(c.left(), c.bottom() - 1.0)], Stroke::new(1.0, theme::STROKE));
            }
            let x = c.left() + 16.0;
            p.line_segment([pos2(x, c.top() + 30.0), pos2(c.right() - 12.0, c.top() + 30.0)], Stroke::new(1.0, theme::alpha(*color, 0.35)));
            p.circle_filled(pos2(x + 3.0, c.top() + 17.0), 3.0, *color);
            p.text(pos2(x + 12.0, c.top() + 17.0), Align2::LEFT_CENTER, *label, theme::text(13.0), theme::INK2);
            p.text(pos2(c.right() - 12.0, c.top() + 17.0), Align2::RIGHT_CENTER, cap, theme::text(11.0), theme::INK3);
            let big = if self.loading { "…".to_owned() } else { big.clone() };
            let fig = p.text(pos2(x, c.top() + 58.0), Align2::LEFT_CENTER, big, theme::text(theme::FIGURE - 4.0), theme::INK);
            p.text(pos2(fig.right() + 5.0, fig.bottom() - 6.0), Align2::LEFT_BOTTOM, unit, theme::text(14.0), theme::INK2);
            p.text(pos2(x, c.bottom() - 16.0), Align2::LEFT_CENTER, sub, theme::text(12.0), theme::INK2);
        }
    }

    pub(super) fn status_bar(&self, ui: &mut egui::Ui) {
        fn pill(ui: &mut egui::Ui, text: &str, dot: Option<Color32>) {
            let galley = ui.painter().layout_no_wrap(text.into(), theme::text(12.0), theme::INK2);
            let extra = if dot.is_some() { 12.0 } else { 0.0 };
            let (r, _) = ui.allocate_exact_size(vec2(galley.size().x + 20.0 + extra, 24.0), Sense::hover());
            ui.painter().rect_stroke(r, CornerRadius::same(12), Stroke::new(1.0, theme::STROKE_STRONG), StrokeKind::Inside);
            if let Some(c) = dot {
                ui.painter().circle_filled(pos2(r.left() + 12.0, r.center().y), 3.0, c);
            }
            ui.painter().galley(pos2(r.left() + 10.0 + extra, r.center().y - galley.size().y / 2.0), galley, theme::INK2);
        }
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            pill(ui, &format!("v{}", env!("CARGO_PKG_VERSION")), None);
            if self.elevated {
                pill(ui, "Administrator", Some(theme::ACCENT));
            }
            if let Some(b) = self.busy.clone() {
                pill(ui, &b, Some(theme::IO));
            } else if !self.status.is_empty() {
                ui.label(egui::RichText::new(&self.status).size(12.0).color(theme::INK2));
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                pill(ui, "Free · no ads · no tracking", Some(theme::NET));
                pill(ui, "F5 refresh", None);
            });
        });
    }
}

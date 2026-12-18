//! The program list: header with totals, coloured group rows, icon + name +
//! publisher per row, and the size cell shaded by how much room it takes.

use eframe::egui::{self, Align2, Color32, CornerRadius, Rect, Sense, Stroke, StrokeKind, pos2, vec2};

use super::{App, Group, Row, SortCol};
use crate::theme;
use crate::widgets::{self, fmt_bytes, fmt_date};

const COLS: [(&str, SortCol, f32); 4] = [
    ("Size", SortCol::Size, 104.0),
    ("Version", SortCol::Version, 150.0),
    ("Installed", SortCol::Installed, 118.0),
    ("Type", SortCol::Source, 96.0),
];
const PAD: f32 = 16.0;
const HEADER_H: f32 = 56.0;
/// Denser than Veyron's 36 so more programs fit, as Revo's list does.
const ROW_H: f32 = 32.0;

fn group_style(g: Group) -> (&'static str, Color32) {
    match g {
        Group::Programs => ("Programs", theme::GROUP_APPS),
        Group::Games => ("Games", theme::GPU),
        Group::System => ("System components", theme::GROUP_WINDOWS),
        Group::Store => ("Store apps", theme::MEM),
        Group::BuiltIn => ("Built into Windows", theme::GROUP_WINDOWS),
    }
}

/// The Type column: where the entry lives.
fn source(p: &purge_core::programs::Program) -> &'static str {
    match (p.kind, p.builtin) {
        (purge_core::programs::Kind::Store, true) => "Built-in",
        _ => p.hive.label(),
    }
}


impl App {
    pub(super) fn table(&mut self, ui: &mut egui::Ui) {
        let rows = self.build_rows();
        let outer = ui.max_rect();
        ui.painter().rect_filled(outer, theme::RADIUS, theme::LAYER);
        ui.painter().rect_stroke(outer, theme::RADIUS, Stroke::new(1.0, theme::STROKE), StrokeKind::Inside);
        let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(outer.shrink2(vec2(1.0, 1.0))));

        self.header(&mut ui);
        let top = ui.cursor().top();
        ui.painter().line_segment([pos2(outer.left() + 1.0, top), pos2(outer.right() - 1.0, top)], Stroke::new(1.0, theme::STROKE));

        if self.loading && self.programs.is_empty() {
            ui.add_space(24.0);
            ui.horizontal(|ui| {
                ui.add_space(PAD);
                ui.label(egui::RichText::new("Reading installed programs…").color(theme::INK2));
            });
            return;
        }
        if rows.is_empty() {
            ui.add_space(24.0);
            ui.horizontal(|ui| {
                ui.add_space(PAD);
                ui.label(egui::RichText::new("Nothing matches the search.").color(theme::INK2));
            });
            return;
        }

        let ctx = ui.ctx().clone();
        let mut toggle = None;
        let mut select = None;
        egui::ScrollArea::vertical().id_salt(self.tab as u8).auto_shrink([false, false]).show_rows(&mut ui, ROW_H, rows.len(), |ui, range| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for row in &rows[range] {
                match *row {
                    Row::Group(g, n, size) => {
                        if self.group_row(ui, g, n, size) {
                            toggle = Some(g);
                        }
                    }
                    Row::Item(i) => {
                        if self.item_row(ui, &ctx, i) {
                            select = Some(self.programs[i].id.clone());
                        }
                    }
                }
            }
        });
        if let Some(g) = toggle
            && !self.collapsed.remove(&g)
        {
            self.collapsed.insert(g);
        }
        if let Some(id) = select {
            self.selected = Some(id);
        }
    }

    fn header(&mut self, ui: &mut egui::Ui) {
        let (hr, _) = ui.allocate_exact_size(vec2(ui.available_width(), HEADER_H), Sense::hover());
        let p = ui.painter().clone();
        let on_page = |p: &purge_core::programs::Program| match self.tab {
            super::Tab::Games => p.kind == purge_core::programs::Kind::Game,
            super::Tab::Store => p.kind == purge_core::programs::Kind::Store,
            _ => p.kind != purge_core::programs::Kind::Store,
        };
        let rows_total: u64 = self.programs.iter().filter(|p| on_page(p)).map(|p| p.size).sum();
        let count = self.programs.iter().filter(|p| on_page(p)).count();

        let mut clicked = None;
        let mut right = hr.right() - PAD;
        for (name, col, w) in COLS.iter().rev() {
            let r = Rect::from_min_max(pos2(right - w, hr.top()), pos2(right, hr.bottom()));
            let resp = ui.interact(r, egui::Id::unique(("col", *name)), Sense::click());
            if resp.hovered() {
                p.rect_filled(r.shrink(3.0), CornerRadius::same(4), theme::HOVER);
            }
            if *col == SortCol::Size {
                p.text(pos2(right - 8.0, hr.top() + 20.0), Align2::RIGHT_CENTER, fmt_bytes(rows_total), theme::strong(16.0), theme::INK);
            }
            let on = self.sort == *col;
            let lr = p.text(pos2(right - 8.0, hr.top() + 41.0), Align2::RIGHT_CENTER, *name, theme::text(12.0), if on { theme::INK } else { theme::INK2 });
            if on {
                widgets::sort_arrow(&p, pos2(lr.left() - 8.0, lr.center().y), self.desc, theme::INK2);
            }
            if resp.clicked() {
                clicked = Some(*col);
            }
            right -= w;
        }
        let noun = match self.tab {
            super::Tab::Games => "games",
            super::Tab::Store => "apps",
            _ => "programs",
        };
        p.text(pos2(hr.left() + PAD, hr.top() + 20.0), Align2::LEFT_CENTER, crate::widgets::count(count, noun), theme::strong(16.0), theme::INK);
        let nr = Rect::from_min_max(pos2(hr.left() + 8.0, hr.top() + 30.0), pos2(hr.left() + 90.0, hr.bottom() - 4.0));
        let resp = ui.interact(nr, egui::Id::unique("col-name"), Sense::click());
        let on = self.sort == SortCol::Name;
        let lr = p.text(pos2(hr.left() + PAD, hr.top() + 41.0), Align2::LEFT_CENTER, "Name", theme::text(12.0), if on { theme::INK } else { theme::INK2 });
        if on {
            widgets::sort_arrow(&p, pos2(lr.right() + 8.0, lr.center().y), self.desc, theme::INK2);
        }
        if resp.clicked() {
            clicked = Some(SortCol::Name);
        }
        if let Some(c) = clicked {
            if self.sort == c {
                self.desc = !self.desc;
            } else {
                self.sort = c;
                // Names read A→Z; numbers and dates biggest/newest first.
                self.desc = !matches!(c, SortCol::Name | SortCol::Source);
            }
        }
    }

    /// True when clicked (open/close the group).
    fn group_row(&self, ui: &mut egui::Ui, g: Group, n: usize, size: u64) -> bool {
        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H + 4.0), Sense::click());
        let (name, color) = group_style(g);
        let p = ui.painter();
        p.rect_filled(r, CornerRadius::ZERO, theme::alpha(color, if resp.hovered() { 0.09 } else { 0.06 }));
        let open = !self.collapsed.contains(&g) || !self.search.trim().is_empty();
        widgets::chevron(p, pos2(r.left() + PAD + 4.0, r.center().y), open, theme::INK2);
        p.rect_filled(Rect::from_center_size(pos2(r.left() + PAD + 22.0, r.center().y), vec2(9.0, 9.0)), CornerRadius::same(3), color);
        let t = p.text(pos2(r.left() + PAD + 34.0, r.center().y), Align2::LEFT_CENTER, name, theme::strong(15.0), theme::INK);
        let end = widgets::badge(p, pos2(t.right() + 10.0, r.center().y), n);
        let line_end = (end + 220.0).min(r.right() - PAD - COLS.iter().map(|c| c.2).sum::<f32>() - 12.0);
        if line_end > end + 24.0 {
            p.line_segment([pos2(end + 12.0, r.center().y), pos2(line_end, r.center().y)], Stroke::new(1.0, theme::alpha(color, 0.45)));
        }
        let size_right = r.right() - PAD - COLS[1..].iter().map(|c| c.2).sum::<f32>();
        p.text(pos2(size_right - 8.0, r.center().y), Align2::RIGHT_CENTER, fmt_bytes(size), theme::text(13.0), theme::INK2);
        resp.clicked()
    }

    /// True when clicked (select it).
    fn item_row(&mut self, ui: &mut egui::Ui, _ctx: &egui::Context, i: usize) -> bool {
        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::click());
        let prog = self.programs[i].clone();
        self.measure(&prog);
        let selected = self.selected.as_deref() == Some(prog.id.as_str());
        let icon = self.icon(&prog);
        let p = ui.painter();
        if selected {
            p.rect_filled(r, CornerRadius::ZERO, theme::alpha(theme::ACCENT, 0.14));
        } else if resp.hovered() {
            p.rect_filled(r, CornerRadius::ZERO, theme::HOVER);
        }

        // Fixed columns, right to left.
        let mut right = r.right() - PAD;
        let cells: [(String, Color32); 4] = [
            (source(&prog).to_owned(), theme::INK2),
            (fmt_date(prog.installed), theme::INK2),
            (if prog.version.is_empty() { "—".into() } else { prog.version.clone() }, theme::INK2),
            (fmt_bytes(prog.size), theme::INK),
        ];
        for ((_, col, w), (text, color)) in COLS.iter().rev().zip(cells) {
            let cell = Rect::from_min_max(pos2(right - w, r.top()), pos2(right, r.bottom()));
            if *col == SortCol::Size && !selected {
                p.rect_filled(cell, CornerRadius::ZERO, theme::heat_size(prog.size));
            }
            let g = crate::widgets::truncate(p, &text, 13.0, color, w - 16.0);
            p.galley(pos2(right - 8.0 - g.size().x, r.center().y - g.size().y / 2.0), g, color);
            right -= w;
        }

        // Name column: icon, name, publisher.
        let left = r.left() + PAD + 26.0;
        let ir = Rect::from_center_size(pos2(left + 10.0, r.center().y), vec2(20.0, 20.0));
        match icon {
            Some(t) => {
                p.image(t, ir, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            }
            None => widgets::generic_exe(p, ir),
        }
        let room = right - (left + 32.0) - 8.0;
        let name = crate::widgets::truncate(p, &prog.name, 14.0, theme::INK, room);
        let nw = name.size().x;
        p.galley(pos2(left + 32.0, r.center().y - name.size().y / 2.0), name, theme::INK);
        if !prog.publisher.is_empty() && room - nw > 60.0 {
            let pubg = crate::widgets::truncate(p, &prog.publisher, 12.0, theme::INK3, room - nw - 10.0);
            p.galley(pos2(left + 32.0 + nw + 10.0, r.center().y - pubg.size().y / 2.0 + 1.0), pubg, theme::INK3);
        }
        if resp.double_clicked() && self.busy.is_none() {
            self.dialog = Some(if prog.hive == purge_core::programs::Hive::Store { super::Dialog::store(&prog) } else { super::Dialog::Confirm(prog.id.clone()) });
        }
        resp.clicked() || resp.secondary_clicked()
    }
}

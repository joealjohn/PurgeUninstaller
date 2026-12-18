//! The Leftovers, Startup, History and Settings pages.

use eframe::egui::{self, Align2, Color32, CornerRadius, Rect, Sense, Stroke, StrokeKind, pos2, vec2};
use purge_core::leftovers::{Leftover, Rating};
use purge_core::quarantine::State;

use super::chrome::{accent_button, plain_button};
use super::dialogs::rating_color;
use super::{App, Dialog};
use crate::theme;
use crate::widgets::{self, fmt_bytes, truncate};

const PAD: f32 = 16.0;
const ROW_H: f32 = 40.0;

/// The rounded card every page draws its table in.
fn card(ui: &mut egui::Ui, rect: Rect) {
    ui.painter().rect_filled(rect, theme::RADIUS, theme::LAYER);
    ui.painter().rect_stroke(rect, theme::RADIUS, Stroke::new(1.0, theme::STROKE), StrokeKind::Inside);
}

/// Page title with a sub-line, and room on the right for buttons.
fn heading(ui: &mut egui::Ui, title: &str, sub: &str) -> Rect {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 56.0), Sense::hover());
    ui.painter().text(pos2(r.left() + 4.0, r.top() + 16.0), Align2::LEFT_CENTER, title, theme::strong(18.0), theme::INK);
    ui.painter().text(pos2(r.left() + 4.0, r.top() + 40.0), Align2::LEFT_CENTER, sub, theme::text(12.5), theme::INK2);
    r
}

fn empty_note(ui: &mut egui::Ui, text: &str) {
    ui.add_space(24.0);
    ui.horizontal(|ui| {
        ui.add_space(PAD);
        ui.label(egui::RichText::new(text).size(13.0).color(theme::INK2));
    });
}

fn ago(t: std::time::Instant) -> String {
    let s = t.elapsed().as_secs();
    match s {
        0..=59 => "just now".into(),
        60..=3599 => format!("{} min ago", s / 60),
        _ => format!("{} h ago", s / 3600),
    }
}

/// "18 Dec 2026, 14:05" from seconds since 1970 (local time is not needed
/// for a history list; UTC is shown with no surprise offsets).
fn when(secs: u64) -> String {
    let (y, m, d) = purge_core::programs::civil((secs / 86_400) as i64);
    let hm = secs % 86_400;
    format!("{}, {:02}:{:02} UTC", crate::widgets::fmt_date(Some((y, m, d))), hm / 3600, hm % 3600 / 60)
}

impl App {
    // ------------------------------------------------------------ Leftovers

    pub(super) fn leftovers_page(&mut self, ui: &mut egui::Ui) {
        if self.leftovers.is_empty() && !self.scanning && self.scanned.is_none() {
            self.start_scan();
        }
        let pick: Vec<Leftover> = self.leftovers.iter().filter(|l| self.checked.contains(&l.id())).cloned().collect();
        let pick_size: u64 = pick.iter().map(|l| l.size).sum();

        let sub = if self.scanning {
            "Comparing every folder, registry key, shortcut and startup entry against what is installed…".to_owned()
        } else if let Some(t) = self.scanned {
            let installed = self.programs.iter().filter(|p| p.kind != purge_core::programs::Kind::Store).count();
            format!("Compared against {installed} installed programs, running software and services · scanned {}", ago(t))
        } else {
            String::new()
        };
        let head = heading(ui, "Leftovers", &sub);
        let mut bui = ui.new_child(egui::UiBuilder::new().max_rect(head.shrink2(vec2(0.0, 11.0))).layout(egui::Layout::right_to_left(egui::Align::Center)));
        let free = self.busy.is_none();
        let label = if pick.is_empty() { "Remove selected".to_owned() } else { format!("Remove {} ({})", pick.len(), fmt_bytes(pick_size)) };
        if accent_button(&mut bui, &label, free && !pick.is_empty()).clicked() {
            self.run_quarantine(purge_core::quarantine::Action::Leftovers, "Leftovers".into(), pick.clone());
        }
        bui.add_space(8.0);
        if plain_button(&mut bui, if self.scanning { "Scanning…" } else { "Scan again" }).clicked() && !self.scanning {
            self.start_scan();
        }
        bui.add_space(8.0);
        if plain_button(&mut bui, "Select Safe").on_hover_text("Tick every item rated Safe, untick the rest").clicked() {
            self.checked = self.leftovers.iter().filter(|l| l.rating == Rating::Safe).map(Leftover::id).collect();
        }
        if !self.elevated {
            bui.add_space(8.0);
            if plain_button(&mut bui, "Restart as administrator").on_hover_text("Items in Program Files, ProgramData and HKLM need administrator rights to move").clicked() {
                self.restart_as_admin();
            }
        }
        let q = self.search.trim().to_lowercase();
        let shown: Vec<&Leftover> = self
            .leftovers
            .iter()
            .filter(|l| q.is_empty() || l.label.to_lowercase().contains(&q) || l.path.to_lowercase().contains(&q) || l.reason.to_lowercase().contains(&q))
            .collect();
        ui.add_space(8.0);

        let outer = ui.available_rect_before_wrap();
        card(ui, outer);
        let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(outer.shrink2(vec2(1.0, 1.0))));
        if self.scanning && self.leftovers.is_empty() {
            ui.add_space(24.0);
            ui.horizontal(|ui| {
                ui.add_space(PAD);
                ui.add(egui::Spinner::new().size(16.0).color(theme::ACCENT));
                ui.label(egui::RichText::new("Scanning…").color(theme::INK2));
            });
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(50));
            return;
        }
        if shown.is_empty() {
            empty_note(&mut ui, if self.leftovers.is_empty() { "Nothing left behind. This PC is clean." } else { "Nothing matches the search." });
            return;
        }

        // Rows: a group per rating, then its items.
        enum R {
            Group(Rating, usize, u64),
            Item(usize),
        }
        let mut rows = Vec::new();
        for rating in [Rating::Safe, Rating::Review] {
            let idx: Vec<usize> = (0..shown.len()).filter(|&i| shown[i].rating == rating).collect();
            if idx.is_empty() {
                continue;
            }
            rows.push(R::Group(rating, idx.len(), idx.iter().map(|&i| shown[i].size).sum()));
            if !self.rating_collapsed.contains(&rating) {
                rows.extend(idx.into_iter().map(R::Item));
            }
        }
        let mut toggle_group = None;
        let mut toggle_all = None;
        let mut toggle_item = None;
        let mut open = None;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show_rows(&mut ui, ROW_H, rows.len(), |ui, range| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for row in &rows[range] {
                let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::click());
                let p = ui.painter();
                match *row {
                    R::Group(rating, n, size) => {
                        let color = rating_color(rating);
                        p.rect_filled(r, CornerRadius::ZERO, theme::alpha(color, if resp.hovered() { 0.09 } else { 0.06 }));
                        let members: Vec<String> = shown.iter().filter(|l| l.rating == rating).map(|l| l.id()).collect();
                        let on = members.iter().filter(|m| self.checked.contains(*m)).count();
                        let cb = pos2(r.left() + PAD + 8.0, r.center().y);
                        let cb_hit = Rect::from_center_size(cb, vec2(28.0, 28.0));
                        let over_cb = resp.hover_pos().is_some_and(|h| cb_hit.contains(h));
                        widgets::checkbox(p, cb, on == members.len(), on > 0 && on < members.len(), over_cb);
                        widgets::chevron(p, pos2(r.left() + PAD + 30.0, r.center().y), !self.rating_collapsed.contains(&rating), theme::INK2);
                        let (name, what) = match rating {
                            Rating::Safe => ("Safe", "Dead or empty: removed by Clean all junk"),
                            Rating::Review => ("Review", "Probably left over, but may hold settings or saves"),
                        };
                        let t = p.text(pos2(r.left() + PAD + 44.0, r.center().y), Align2::LEFT_CENTER, name, theme::strong(15.0), color);
                        let end = widgets::badge(p, pos2(t.right() + 10.0, r.center().y), n);
                        p.text(pos2(end + 12.0, r.center().y), Align2::LEFT_CENTER, what, theme::text(12.0), theme::INK2);
                        p.text(pos2(r.right() - PAD - 8.0, r.center().y), Align2::RIGHT_CENTER, fmt_bytes(size), theme::text(13.0), theme::INK2);
                        if resp.clicked() {
                            if over_cb {
                                toggle_all = Some((members, on < members_len(&shown, rating)));
                            } else {
                                toggle_group = Some(rating);
                            }
                        }
                    }
                    R::Item(i) => {
                        let l = shown[i];
                        let id = l.id();
                        let on = self.checked.contains(&id);
                        if on {
                            p.rect_filled(r, CornerRadius::ZERO, theme::alpha(theme::ACCENT, 0.08));
                        } else if resp.hovered() {
                            p.rect_filled(r, CornerRadius::ZERO, theme::HOVER);
                        }
                        widgets::checkbox(p, pos2(r.left() + PAD + 8.0, r.center().y), on, false, resp.hovered());
                        // Right to left: size (shaded), type.
                        let size_r = Rect::from_min_max(pos2(r.right() - PAD - 104.0, r.top()), pos2(r.right() - PAD, r.bottom()));
                        p.rect_filled(size_r, CornerRadius::ZERO, theme::heat_size(l.size));
                        p.text(pos2(size_r.right() - 8.0, r.center().y), Align2::RIGHT_CENTER, fmt_bytes(l.size), theme::text(13.0), theme::INK);
                        let type_x = size_r.left() - 12.0;
                        p.text(pos2(type_x, r.center().y), Align2::RIGHT_CENTER, l.what.label(), theme::text(12.0), theme::INK2);
                        let left = r.left() + PAD + 30.0;
                        let room = type_x - 120.0 - left;
                        let reason_w = (room * 0.42).clamp(120.0, 420.0);
                        let name_w = room - reason_w;
                        let g = truncate(p, &l.label, 13.5, theme::INK, name_w);
                        p.galley(pos2(left, r.top() + 4.0), g, theme::INK);
                        let sub = match &l.value {
                            Some(v) => format!("{}  [{v}]", l.path),
                            None => l.path.clone(),
                        };
                        let g = truncate(p, &sub, 11.5, theme::INK3, name_w);
                        p.galley(pos2(left, r.top() + 22.0), g, theme::INK3);
                        let g = truncate(p, &l.reason, 12.0, theme::INK2, reason_w);
                        p.galley(pos2(left + name_w + 16.0, r.center().y - g.size().y / 2.0), g, theme::INK2);
                        let resp = resp.on_hover_text(format!("{}\n{}\nDouble-click to show it in Explorer", l.reason, sub));
                        if resp.double_clicked() {
                            open = Some(l.clone());
                        } else if resp.clicked() {
                            toggle_item = Some(id);
                        }
                    }
                }
            }
        });
        if let Some(r) = toggle_group
            && !self.rating_collapsed.remove(&r)
        {
            self.rating_collapsed.insert(r);
        }
        if let Some((members, on)) = toggle_all {
            for m in members {
                if on {
                    self.checked.insert(m);
                } else {
                    self.checked.remove(&m);
                }
            }
        }
        if let Some(id) = toggle_item
            && !self.checked.remove(&id)
        {
            self.checked.insert(id);
        }
        if let Some(l) = open {
            reveal(&l);
        }
    }

    // ------------------------------------------------------------ Startup

    pub(super) fn startup_page(&mut self, ui: &mut egui::Ui) {
        let on = self.startup.iter().filter(|s| s.enabled).count();
        let broken = self.startup.iter().filter(|s| !s.exists).count();
        let sub = if self.startup_loading && self.startup.is_empty() {
            "Reading startup entries…".to_owned()
        } else {
            format!("{} entries · {on} start with Windows · {broken} point to missing programs · the same switches as Task Manager", self.startup.len())
        };
        heading(ui, "Startup", &sub);
        ui.add_space(8.0);
        let outer = ui.available_rect_before_wrap();
        card(ui, outer);
        let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(outer.shrink2(vec2(1.0, 1.0))));
        if self.startup.is_empty() {
            empty_note(&mut ui, if self.startup_loading { "Reading…" } else { "Nothing starts with Windows." });
            return;
        }
        let q = self.search.trim().to_lowercase();
        let items: Vec<usize> = (0..self.startup.len())
            .filter(|&i| {
                let s = &self.startup[i];
                q.is_empty() || s.name.to_lowercase().contains(&q) || s.command.to_lowercase().contains(&q)
            })
            .collect();
        let mut toggle = None;
        let mut remove = None;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show_rows(&mut ui, ROW_H + 4.0, items.len(), |ui, range| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for &i in &items[range] {
                let s = &self.startup[i];
                let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H + 4.0), Sense::click());
                let p = ui.painter();
                if resp.hovered() {
                    p.rect_filled(r, CornerRadius::ZERO, theme::HOVER);
                }
                let sw = pos2(r.left() + PAD + 20.0, r.center().y);
                let sw_hit = Rect::from_center_size(sw, vec2(48.0, 28.0));
                let over_sw = resp.hover_pos().is_some_and(|h| sw_hit.contains(h));
                widgets::switch(p, sw, s.enabled, over_sw, s.exists);
                // Right: remove link, location, status.
                let rm = Rect::from_min_max(pos2(r.right() - PAD - 70.0, r.top()), pos2(r.right() - PAD, r.bottom()));
                let over_rm = resp.hover_pos().is_some_and(|h| rm.contains(h));
                if resp.hovered() || !s.exists {
                    p.text(rm.right_center(), Align2::RIGHT_CENTER, "Remove", theme::text(12.5), if over_rm { theme::DANGER } else { theme::INK2 });
                }
                let loc_x = rm.left() - 16.0;
                p.text(pos2(loc_x, r.center().y), Align2::RIGHT_CENTER, s.location.label(), theme::text(12.0), theme::INK3);
                let mut name_left = r.left() + PAD + 56.0;
                if !s.exists {
                    let t = widgets::tag(p, pos2(name_left, r.center().y), "Missing", theme::DANGER, false);
                    name_left = t.right() + 8.0;
                }
                let room = loc_x - 190.0 - name_left;
                let title = match &s.publisher {
                    Some(pb) => format!("{}  ·  {pb}", s.name),
                    None => s.name.clone(),
                };
                let g = truncate(p, &title, 13.5, if s.enabled { theme::INK } else { theme::INK2 }, room);
                p.galley(pos2(name_left, r.top() + 5.0), g, theme::INK);
                let g = truncate(p, &s.command, 11.5, theme::INK3, room);
                p.galley(pos2(name_left, r.top() + 24.0), g, theme::INK3);
                if resp.clicked() {
                    if over_sw && s.exists {
                        toggle = Some(i);
                    } else if over_rm {
                        remove = Some(i);
                    }
                }
            }
        });
        if let Some(i) = toggle {
            let s = self.startup[i].clone();
            match purge_core::startup::set_enabled(s.location, &s.entry, !s.enabled) {
                Ok(()) => self.startup[i].enabled = !s.enabled,
                Err(e) => self.status = format!("{}: {e}", s.name),
            }
        }
        if let Some(i) = remove {
            let s = self.startup[i].clone();
            self.run_quarantine(purge_core::quarantine::Action::Leftovers, format!("Startup entry {}", s.name), vec![s.as_leftover()]);
        }
    }

    // ------------------------------------------------------------ History

    pub(super) fn history_page(&mut self, ui: &mut egui::Ui) {
        let held: u64 = self.history.iter().filter(|e| e.state == State::Held).map(|e| e.bytes).sum();
        let n_held = self.history.iter().filter(|e| e.state == State::Held).count();
        let keep = match self.settings.keep_days {
            0 => "until you empty it".to_owned(),
            d => format!("for {d} days"),
        };
        let sub = if n_held == 0 {
            format!("Quarantine is empty. Removed items are kept {keep}; Restore puts them back where they were.")
        } else {
            format!("Quarantine holds {} from {n_held} operations, kept {keep}. Restore puts everything back where it was.", fmt_bytes(held))
        };
        let head = heading(ui, "History", &sub);
        let mut bui = ui.new_child(egui::UiBuilder::new().max_rect(head.shrink2(vec2(0.0, 11.0))).layout(egui::Layout::right_to_left(egui::Align::Center)));
        if plain_button(&mut bui, "Empty quarantine").clicked() && n_held > 0 && self.busy.is_none() {
            self.dialog = Some(Dialog::EmptyConfirm(None));
        }
        ui.add_space(8.0);
        let outer = ui.available_rect_before_wrap();
        card(ui, outer);
        let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(outer.shrink2(vec2(1.0, 1.0))));
        if self.history.is_empty() {
            empty_note(&mut ui, "Nothing yet. Every uninstall, clean and removal shows here, with Restore for what is held in quarantine.");
            return;
        }
        let entries = self.history.clone();
        let mut restore = None;
        let mut delete = None;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show_rows(&mut ui, ROW_H + 4.0, entries.len(), |ui, range| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for e in &entries[range] {
                let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H + 4.0), Sense::click());
                let p = ui.painter();
                if resp.hovered() {
                    p.rect_filled(r, CornerRadius::ZERO, theme::HOVER);
                }
                let (state, color) = match e.state {
                    State::Held => ("In quarantine", theme::ACCENT),
                    State::Restored => ("Restored", theme::NET),
                    State::Emptied => ("Deleted", theme::INK3),
                    State::Logged => ("Done", theme::INK3),
                };
                let mut right = r.right() - PAD;
                // Actions for held operations.
                if e.state == State::Held {
                    let del = Rect::from_min_max(pos2(right - 64.0, r.top()), pos2(right, r.bottom()));
                    let over_del = resp.hover_pos().is_some_and(|h| del.contains(h));
                    p.text(del.right_center(), Align2::RIGHT_CENTER, "Delete", theme::text(12.5), if over_del { theme::DANGER } else { theme::INK2 });
                    let res = Rect::from_min_max(pos2(del.left() - 84.0, r.center().y - 14.0), pos2(del.left() - 12.0, r.center().y + 14.0));
                    let over_res = resp.hover_pos().is_some_and(|h| res.contains(h));
                    p.rect_filled(res, CornerRadius::same(6), if over_res { theme::HOVER_STRONG } else { theme::CONTROL });
                    p.rect_stroke(res, CornerRadius::same(6), Stroke::new(1.0, theme::STROKE_STRONG), StrokeKind::Inside);
                    p.text(res.center(), Align2::CENTER_CENTER, "Restore", theme::text(12.5), theme::INK);
                    if resp.clicked() && over_res {
                        restore = Some(e.clone());
                    }
                    if resp.clicked() && over_del {
                        delete = Some(e.id.clone());
                    }
                    right = res.left() - 16.0;
                } else {
                    right -= 160.0;
                }
                let t = widgets::tag(p, pos2(right, r.center().y), state, color, true);
                let size_x = t.left() - 16.0;
                p.text(pos2(size_x, r.center().y), Align2::RIGHT_CENTER, if e.count > 0 { format!("{} items · {}", e.count, fmt_bytes(e.bytes)) } else { String::new() }, theme::text(12.5), theme::INK2);
                let left = r.left() + PAD;
                let g = truncate(p, &format!("{}: {}", e.action.label(), e.title), 13.5, theme::INK, size_x - 140.0 - left);
                p.galley(pos2(left, r.top() + 5.0), g, theme::INK);
                p.text(pos2(left, r.top() + 31.0), Align2::LEFT_CENTER, when(e.time), theme::text(11.5), theme::INK3);
            }
        });
        if let Some(e) = restore
            && self.busy.is_none()
        {
            self.restore(&e);
        }
        if let Some(id) = delete
            && self.busy.is_none()
        {
            self.dialog = Some(Dialog::EmptyConfirm(Some(id)));
        }
    }

    // ------------------------------------------------------------ Settings

    pub(super) fn settings_page(&mut self, ui: &mut egui::Ui) {
        heading(ui, "Settings", "Free, with no ads, accounts, upsells or tracking. Nothing leaves this PC.");
        ui.add_space(8.0);
        let before = self.settings.clone();
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            let section = |ui: &mut egui::Ui, title: &str, rows: &mut dyn FnMut(&mut egui::Ui)| {
                let top = ui.cursor().top();
                ui.add_space(14.0);
                ui.horizontal(|ui| {
                    ui.add_space(PAD);
                    ui.label(egui::RichText::new(title).font(theme::strong(14.0)).color(theme::INK));
                });
                ui.add_space(6.0);
                rows(ui);
                ui.add_space(10.0);
                let r = Rect::from_min_max(pos2(ui.max_rect().left(), top), pos2(ui.max_rect().right(), ui.cursor().top()));
                ui.painter().rect_stroke(r, theme::RADIUS, Stroke::new(1.0, theme::STROKE), StrokeKind::Inside);
                ui.add_space(12.0);
            };
            let switch_row = |ui: &mut egui::Ui, label: &str, help: &str, value: &mut bool, enabled: bool| {
                let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 46.0), if enabled { Sense::click() } else { Sense::hover() });
                if resp.hovered() && enabled {
                    ui.painter().rect_filled(r.shrink2(vec2(6.0, 0.0)), CornerRadius::same(6), theme::HOVER);
                }
                widgets::switch(ui.painter(), pos2(r.right() - PAD - 24.0, r.center().y), *value, resp.hovered(), enabled);
                ui.painter().text(pos2(r.left() + PAD, r.top() + 15.0), Align2::LEFT_CENTER, label, theme::text(13.5), if enabled { theme::INK } else { theme::INK3 });
                ui.painter().text(pos2(r.left() + PAD, r.top() + 33.0), Align2::LEFT_CENTER, help, theme::text(12.0), theme::INK3);
                if resp.clicked() {
                    *value = !*value;
                }
            };

            let mut keep = self.settings.keep_days;
            section(ui, "Quarantine", &mut |ui| {
                ui.horizontal(|ui| {
                    ui.add_space(PAD);
                    ui.label(egui::RichText::new("Keep removed items for").size(13.5).color(theme::INK));
                    ui.add_space(12.0);
                    for (d, label) in [(7u64, "7 days"), (30, "30 days"), (90, "90 days"), (0, "Until I empty it")] {
                        let galley = ui.painter().layout_no_wrap(label.into(), theme::text(12.5), theme::INK);
                        let (r, resp) = ui.allocate_exact_size(vec2(galley.size().x + 24.0, 30.0), Sense::click());
                        let on = keep == d;
                        ui.painter().rect_filled(r, CornerRadius::same(6), if on { theme::alpha(theme::ACCENT, 0.18) } else if resp.hovered() { theme::HOVER_STRONG } else { theme::CONTROL });
                        ui.painter().rect_stroke(r, CornerRadius::same(6), Stroke::new(1.0, if on { theme::ACCENT } else { theme::STROKE_STRONG }), StrokeKind::Inside);
                        ui.painter().text(r.center(), Align2::CENTER_CENTER, label, theme::text(12.5), if on { theme::INK } else { theme::INK2 });
                        if resp.clicked() {
                            keep = d;
                        }
                    }
                });
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.add_space(PAD);
                    ui.label(egui::RichText::new("Held items stay on the same drive, so moving them is instant and costs no extra space until they are emptied.").size(12.0).color(theme::INK3));
                });
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.add_space(PAD);
                    if plain_button(ui, "Open quarantine folder").clicked() {
                        let dir = purge_core::quarantine::home().join("Quarantine");
                        let _ = std::fs::create_dir_all(&dir);
                        let _ = std::process::Command::new("explorer.exe").arg(dir).spawn();
                    }
                });
            });
            self.settings.keep_days = keep;

            let mut s = self.settings.clone();
            let elevated = self.elevated;
            section(ui, "Uninstalling", &mut |ui| {
                switch_row(ui, "Scan for leftovers after every uninstall", "When a program's uninstaller finishes, Purge shows what it left behind", &mut s.scan_after_uninstall, true);
                switch_row(
                    ui,
                    "Create a restore point before Force remove",
                    if elevated { "Windows makes at most one a day; Purge says when it skipped one" } else { "Needs Purge to run as administrator" },
                    &mut s.restore_point,
                    true,
                );
                switch_row(ui, "Show hidden system components", "Runtimes, drivers and parts of suites that Windows' own list hides", &mut s.show_system, true);
            });
            section(ui, "Leftover scan", &mut |ui| {
                switch_row(ui, "Include registry keys", "Software keys of vendors and products nothing installed uses (always rated Review)", &mut s.scan_registry, true);
            });
            s.keep_days = self.settings.keep_days;
            self.settings = s;

            let mut admin = false;
            section(ui, "Administrator", &mut |ui| {
                ui.horizontal(|ui| {
                    ui.add_space(PAD);
                    let text = if elevated {
                        "Purge is running as administrator: it can remove machine-wide leftovers, services and apps for every user."
                    } else {
                        "Purge is running as a standard user. Program Files, ProgramData, HKLM and services need administrator rights."
                    };
                    ui.label(egui::RichText::new(text).size(13.0).color(theme::INK2));
                });
                if !elevated {
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.add_space(PAD);
                        if accent_button(ui, "Restart as administrator", true).clicked() {
                            admin = true;
                        }
                    });
                }
            });
            if admin {
                self.restart_as_admin();
            }
            section(ui, "About", &mut |ui| {
                ui.horizontal(|ui| {
                    ui.add_space(PAD);
                    ui.label(
                        egui::RichText::new(format!(
                            "Purge {} · written in Rust · free forever: no Pro tier, no ads, no bundled offers, no telemetry.",
                            env!("CARGO_PKG_VERSION")
                        ))
                        .size(13.0)
                        .color(theme::INK2),
                    );
                });
            });
        });
        if self.settings != before {
            self.settings.save();
        }
        let _ = Color32::WHITE;
    }
}

fn members_len(shown: &[&Leftover], rating: Rating) -> usize {
    shown.iter().filter(|l| l.rating == rating).count()
}

/// Shows a leftover in Explorer (files) or Registry Editor (keys).
fn reveal(l: &Leftover) {
    if l.what.is_registry() {
        // Registry Editor opens at the key it last showed.
        let key = l.path.replacen("HKCU", "HKEY_CURRENT_USER", 1).replacen("HKLM", "HKEY_LOCAL_MACHINE", 1);
        let _ = purge_core::reg::set_value(
            r"HKCU\Software\Microsoft\Windows\CurrentVersion\Applets\Regedit",
            "LastKey",
            1,
            &format!("Computer\\{key}").encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect::<Vec<u8>>(),
        );
        let _ = std::process::Command::new("regedit.exe").spawn();
    } else if std::path::Path::new(&l.path).exists() {
        let _ = std::process::Command::new("explorer.exe").arg(format!("/select,{}", l.path)).spawn();
    }
}

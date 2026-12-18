//! The details panel for the selected program, with its actions.

use eframe::egui::{self, Align2, Color32, Rect, Stroke, StrokeKind, pos2, vec2};
use purge_core::programs::{Installer, Kind};

use super::chrome::{accent_button, plain_button};
use super::{App, Dialog};
use crate::theme;
use crate::widgets::{self, fmt_bytes, fmt_date};

impl App {
    pub(super) fn details(&mut self, ui: &mut egui::Ui) {
        let outer = ui.max_rect();
        ui.painter().rect_filled(outer, theme::RADIUS, theme::LAYER);
        ui.painter().rect_stroke(outer, theme::RADIUS, Stroke::new(1.0, theme::STROKE), StrokeKind::Inside);
        let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(outer.shrink(20.0)));
        let ui = &mut ui;

        let Some(prog) = self.selected.as_ref().and_then(|id| self.programs.iter().find(|p| &p.id == id)).cloned() else {
            let (title, body) = if self.tab == super::Tab::Store {
                ("Select an app", "Store and built-in Windows apps. Removing one takes it off this account (every account when Purge runs as administrator).")
            } else {
                ("Select a program", "Its folder, size and uninstaller show here. Double-click a row to uninstall it; Purge then scans for what it left behind.")
            };
            ui.label(egui::RichText::new(title).font(theme::strong(16.0)).color(theme::INK));
            ui.add_space(6.0);
            ui.label(egui::RichText::new(body).size(13.0).color(theme::INK2));
            return;
        };

        // Icon and name.
        let (head, _) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), egui::Sense::hover());
        let ir = Rect::from_min_size(head.min, vec2(40.0, 40.0));
        match self.icon(&prog) {
            Some(t) => {
                ui.painter().image(t, ir, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            }
            None => widgets::generic_exe(ui.painter(), ir.shrink(6.0)),
        }
        let mut job = egui::text::LayoutJob::simple(prog.name.clone(), theme::strong(16.0), theme::INK, head.width() - 52.0);
        job.wrap.max_rows = 2;
        let g = ui.painter().layout_job(job);
        ui.painter().galley(pos2(ir.right() + 12.0, head.top()), g, theme::INK);
        ui.add_space(8.0);
        let sub = [prog.publisher.as_str(), prog.version.as_str()].iter().filter(|s| !s.is_empty()).copied().collect::<Vec<_>>().join(" · ");
        if !sub.is_empty() {
            ui.label(egui::RichText::new(sub).size(12.0).color(theme::INK2));
        }
        ui.add_space(14.0);

        let field = |ui: &mut egui::Ui, k: &str, v: &str, mono: bool| {
            ui.horizontal_top(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(92.0, 18.0), egui::Sense::hover());
                ui.painter().text(r.left_top(), Align2::LEFT_TOP, k, theme::text(13.0), theme::INK2);
                let text = egui::RichText::new(v).size(if mono { 12.0 } else { 13.0 }).color(theme::INK);
                ui.add(egui::Label::new(if mono { text.monospace() } else { text }).wrap());
            });
            ui.add_space(4.0);
        };
        field(ui, "Folder", prog.location.as_deref().unwrap_or("Not registered"), prog.location.is_some());
        field(ui, "Size", &fmt_bytes(prog.size), false);
        field(ui, "Installed", &fmt_date(prog.installed), false);
        if prog.hive == purge_core::programs::Hive::Store {
            field(ui, "Package", &prog.key, true);
        } else if prog.reg_path().is_some() {
            field(ui, "Registry", &format!("{} · {}", prog.hive.label(), prog.key), false);
        }
        field(ui, "Uninstaller", prog.installer.label(), false);
        let note = match (prog.kind, prog.builtin) {
            (Kind::System, _) => Some("Windows hides this entry from Installed apps. It is often part of another program or a runtime other programs need."),
            (Kind::Store, true) => Some("Ships with Windows. Purge removes it like any other app; Windows features that use it may stop working."),
            _ => None,
        };
        if let Some(n) = note {
            ui.add_space(4.0);
            ui.label(egui::RichText::new(n).size(12.0).color(theme::IO));
        }

        ui.add_space(12.0);
        ui.painter().line_segment([pos2(ui.min_rect().left(), ui.cursor().top()), pos2(ui.max_rect().right(), ui.cursor().top())], Stroke::new(1.0, theme::STROKE));
        ui.add_space(12.0);
        let how = match prog.installer {
            Installer::Store => "Removed through Windows' own package manager, together with its settings and saved data. That cannot be undone; the app itself can be installed again from the Microsoft Store.",
            Installer::Epic => "Epic's launcher has no uninstall command: Purge moves the game folder and the launcher's record of it into quarantine.",
            Installer::Steam => "Steam removes the game. Force remove instead moves its folder into quarantine.",
            _ if self.settings.scan_after_uninstall => "Uninstall runs the program's own uninstaller, then Purge scans for what it left behind. Force remove skips the uninstaller and takes everything into quarantine.",
            _ => "Uninstall runs the program's own uninstaller. Force remove skips it and takes everything into quarantine.",
        };
        ui.label(egui::RichText::new(how).size(12.0).color(theme::INK2));

        // Buttons pinned to the bottom of the panel.
        let bottom = ui.max_rect().bottom();
        let row = Rect::from_min_max(pos2(ui.max_rect().left(), bottom - 34.0), pos2(ui.max_rect().right(), bottom));
        let mut bui = ui.new_child(egui::UiBuilder::new().max_rect(row).layout(egui::Layout::right_to_left(egui::Align::Center)));
        let free = self.busy.is_none();
        if prog.hive == purge_core::programs::Hive::Store {
            if accent_button(&mut bui, "Remove", free).clicked() {
                self.dialog = Some(Dialog::store(&prog));
            }
        } else {
            let has_uninstaller = !matches!(prog.installer, Installer::None | Installer::Epic);
            if has_uninstaller && accent_button(&mut bui, "Uninstall", free).clicked() {
                self.dialog = Some(Dialog::Confirm(prog.id.clone()));
            }
            bui.add_space(8.0);
            let force = if has_uninstaller { plain_button(&mut bui, "Force remove") } else { accent_button(&mut bui, "Remove", free) };
            if force.on_hover_text("Skip the uninstaller: close it, then move its folder, registry keys, shortcuts and services into quarantine.").clicked() && free {
                self.start_force(&prog.id);
            }
        }
        bui.add_space(8.0);
        if let Some(loc) = &prog.location
            && bui.available_width() > 120.0
            && plain_button(&mut bui, "Open folder").clicked()
        {
            let _ = std::process::Command::new("explorer.exe").arg(loc).spawn();
        }
    }
}

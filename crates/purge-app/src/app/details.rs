//! The details panel for the selected program, and the uninstall prompt.

use eframe::egui::{self, Align2, Color32, Rect, Stroke, StrokeKind, pos2, vec2};
use purge_core::programs::{Installer, Kind};

use super::App;
use super::chrome::{accent_button, plain_button};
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
            ui.label(egui::RichText::new("Select a program").font(theme::strong(16.0)).color(theme::INK));
            ui.add_space(6.0);
            ui.label(egui::RichText::new("Its folder, size and uninstaller show here. Double-click a row to uninstall it.").size(13.0).color(theme::INK2));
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
        field(ui, "Registry", &format!("{} · {}", prog.hive.label(), prog.key), false);
        field(ui, "Uninstaller", prog.installer.label(), false);
        if prog.kind == Kind::System {
            ui.add_space(4.0);
            ui.label(egui::RichText::new("Windows hides this entry from Installed apps. It is often part of another program or a runtime other programs need.").size(12.0).color(theme::IO));
        }

        ui.add_space(12.0);
        ui.painter().line_segment([pos2(ui.min_rect().left(), ui.cursor().top()), pos2(ui.max_rect().right(), ui.cursor().top())], Stroke::new(1.0, theme::STROKE));
        ui.add_space(12.0);
        ui.label(egui::RichText::new("After the uninstaller finishes, Purge will scan for what it left behind (next build).").size(12.0).color(theme::INK2));

        // Buttons pinned to the bottom of the panel.
        let bottom = ui.max_rect().bottom();
        let row = Rect::from_min_max(pos2(ui.max_rect().left(), bottom - 34.0), pos2(ui.max_rect().right(), bottom));
        let mut bui = ui.new_child(egui::UiBuilder::new().max_rect(row).layout(egui::Layout::right_to_left(egui::Align::Center)));
        let can = prog.installer != Installer::None && self.busy.is_none();
        let label = if self.busy.is_some() { "Uninstalling…" } else { "Uninstall" };
        if accent_button(&mut bui, label, can).clicked() {
            self.confirm = Some(prog.id.clone());
        }
        bui.add_space(8.0);
        if let Some(loc) = &prog.location
            && plain_button(&mut bui, "Open folder").clicked()
        {
            let _ = std::process::Command::new("explorer.exe").arg(loc).spawn();
        }
    }

    pub(super) fn confirm_dialog(&mut self, ctx: &egui::Context) {
        let Some(id) = self.confirm.clone() else { return };
        let Some(prog) = self.programs.iter().find(|p| p.id == id).cloned() else {
            self.confirm = None;
            return;
        };
        let mut go = false;
        let modal = egui::Modal::new(egui::Id::unique("confirm-uninstall"))
            .frame(egui::Frame::new().fill(Color32::from_rgb(0x2c, 0x2d, 0x34)).corner_radius(8).inner_margin(24).stroke(Stroke::new(1.0, theme::STROKE_STRONG)))
            .show(ctx, |ui| {
                ui.set_width(420.0);
                ui.label(egui::RichText::new(format!("Uninstall {}?", prog.name)).font(theme::strong(18.0)).color(theme::INK));
                ui.add_space(8.0);
                let body = match prog.installer {
                    Installer::None => "This program registers no uninstaller. Force remove arrives with the leftover scan.".to_owned(),
                    Installer::Steam => "Steam will open and remove the game.".to_owned(),
                    _ => format!("Purge runs the program's own uninstaller. Windows may ask for administrator rights.\n\nIt frees about {}.", fmt_bytes(prog.size)),
                };
                ui.label(egui::RichText::new(body).size(13.0).color(theme::INK2));
                ui.add_space(20.0);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if accent_button(ui, "Uninstall", prog.installer != Installer::None && self.busy.is_none()).clicked() {
                        go = true;
                    }
                    ui.add_space(8.0);
                    if plain_button(ui, "Cancel").clicked() {
                        ui.close();
                    }
                });
            });
        if go {
            self.confirm = None;
            self.start_uninstall(&id);
        } else if modal.should_close() {
            self.confirm = None;
        }
    }
}

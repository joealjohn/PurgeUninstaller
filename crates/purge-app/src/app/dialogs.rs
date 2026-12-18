//! The modal dialogs: confirm, wait, leftovers after an uninstall, Force
//! remove with its warnings, results, Store removal, permanent delete.

use std::collections::HashSet;

use eframe::egui::{self, Align2, Color32, CornerRadius, Rect, Sense, Stroke, pos2, vec2};
use purge_core::leftovers::{Leftover, Rating};
use purge_core::programs::Installer;

use super::chrome::{accent_button, plain_button};
use super::{App, Dialog};
use crate::theme;
use crate::widgets::{self, fmt_bytes};

fn frame() -> egui::Frame {
    egui::Frame::new().fill(Color32::from_rgb(0x2c, 0x2d, 0x34)).corner_radius(8).inner_margin(24).stroke(Stroke::new(1.0, theme::STROKE_STRONG))
}

fn title(ui: &mut egui::Ui, t: &str) {
    ui.label(egui::RichText::new(t).font(theme::strong(18.0)).color(theme::INK));
    ui.add_space(8.0);
}

fn body(ui: &mut egui::Ui, t: &str) {
    ui.label(egui::RichText::new(t).size(13.0).color(theme::INK2));
}

pub fn rating_color(r: Rating) -> Color32 {
    match r {
        Rating::Safe => theme::NET,
        Rating::Review => theme::IO,
    }
}

/// A checkable list of leftovers, at most `max_h` tall.
fn item_list(ui: &mut egui::Ui, items: &[Leftover], checked: &mut HashSet<String>, max_h: f32) {
    egui::ScrollArea::vertical().max_height(max_h).auto_shrink([false, true]).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for l in items {
            let id = l.id();
            let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::click());
            let p = ui.painter();
            if resp.hovered() {
                p.rect_filled(r, CornerRadius::same(4), theme::HOVER);
            }
            let on = checked.contains(&id);
            widgets::checkbox(p, pos2(r.left() + 14.0, r.center().y), on, false, resp.hovered());
            let tag = widgets::tag(p, pos2(r.right() - 76.0, r.center().y), if l.rating == Rating::Safe { "Safe" } else { "Review" }, rating_color(l.rating), true);
            p.text(pos2(r.right() - 6.0, r.center().y), Align2::RIGHT_CENTER, fmt_bytes(l.size), theme::text(12.0), theme::INK2);
            let room = tag.left() - (r.left() + 34.0) - 10.0;
            let name = format!("{} · {}", l.what.label(), l.label);
            let g = widgets::truncate(p, &name, 13.0, theme::INK, room);
            p.galley(pos2(r.left() + 34.0, r.top() + 4.0), g, theme::INK);
            let sub = match &l.value {
                Some(v) => format!("{}  [{v}]", l.path),
                None if l.path != l.label => l.path.clone(),
                None => l.reason.clone(),
            };
            let g = widgets::truncate(p, &sub, 11.5, theme::INK3, room);
            p.galley(pos2(r.left() + 34.0, r.top() + 22.0), g, theme::INK3);
            let resp = resp.on_hover_text(&l.reason);
            if resp.clicked() && !checked.remove(&id) {
                checked.insert(id);
            }
        }
    });
}

fn chosen(items: &[Leftover], checked: &HashSet<String>) -> Vec<Leftover> {
    items.iter().filter(|l| checked.contains(&l.id())).cloned().collect()
}

impl App {
    pub(super) fn dialogs(&mut self, ctx: &egui::Context) {
        let Some(mut dialog) = self.dialog.take() else { return };
        // What to do once the modal is drawn (needs `self` mutably).
        enum Then {
            Keep,
            Close,
            Uninstall(String),
            Force(String),
            RunForce(Box<purge_core::programs::Program>, Vec<Leftover>, bool),
            Quarantine(String, Vec<Leftover>),
            RemoveStore(String),
            Empty(Option<String>),
            Admin,
        }
        let mut then = Then::Keep;
        let width = match dialog {
            Dialog::AfterUninstall { .. } | Dialog::Force { .. } => 620.0,
            _ => 440.0,
        };
        let busy = self.busy.is_none();
        let elevated = self.elevated;
        let modal = egui::Modal::new(egui::Id::unique("purge-dialog")).frame(frame()).show(ctx, |ui| {
            ui.set_width(width);
            match &mut dialog {
                Dialog::Confirm(id) => {
                    let Some(p) = self.programs.iter().find(|p| &p.id == id).cloned() else {
                        then = Then::Close;
                        return;
                    };
                    title(ui, &format!("Uninstall {}?", p.name));
                    let text = match p.installer {
                        Installer::Steam => "Steam will open and remove the game.".to_owned(),
                        _ if self.settings.scan_after_uninstall => format!(
                            "Purge runs the program's own uninstaller (Windows may ask for administrator rights), then scans for what it left behind.\n\nIt frees about {}.",
                            fmt_bytes(p.size)
                        ),
                        _ => format!("Purge runs the program's own uninstaller. Windows may ask for administrator rights.\n\nIt frees about {}.", fmt_bytes(p.size)),
                    };
                    body(ui, &text);
                    ui.add_space(20.0);
                    ui.allocate_ui_with_layout(vec2(ui.available_width(), 36.0), egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if accent_button(ui, "Uninstall", busy).clicked() {
                            then = Then::Uninstall(p.id.clone());
                        }
                        ui.add_space(8.0);
                        if plain_button(ui, "Force remove").on_hover_text("Skip the uninstaller and take everything into quarantine").clicked() {
                            then = Then::Force(p.id.clone());
                        }
                        ui.add_space(8.0);
                        if plain_button(ui, "Cancel").clicked() {
                            then = Then::Close;
                        }
                    });
                }
                Dialog::Working(text) => {
                    ui.horizontal(|ui| {
                        ui.add(egui::Spinner::new().size(20.0).color(theme::ACCENT));
                        ui.add_space(10.0);
                        ui.label(egui::RichText::new(text.as_str()).size(14.0).color(theme::INK));
                    });
                    // The spinner animates; keep frames coming only while this shows.
                    ui.ctx().request_repaint_after(std::time::Duration::from_millis(50));
                }
                Dialog::AfterUninstall { program, items, checked, still, outcome } => {
                    if *still {
                        title(ui, &format!("{} is still installed", program.name));
                        body(ui, &format!("{outcome} The program is still listed, so its uninstaller did not remove it (it may refuse, as Microsoft Edge does)."));
                        ui.add_space(6.0);
                        body(ui, "Force remove closes it and moves everything it has into quarantine, where you can restore it from History.");
                        ui.add_space(20.0);
                        ui.allocate_ui_with_layout(vec2(ui.available_width(), 36.0), egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if accent_button(ui, "Force remove", busy).clicked() {
                                then = Then::Force(program.id.clone());
                            }
                            ui.add_space(8.0);
                            if plain_button(ui, "Close").clicked() {
                                then = Then::Close;
                            }
                        });
                        return;
                    }
                    let size: u64 = items.iter().map(|l| l.size).sum();
                    title(ui, &format!("{} left {} things behind", program.name, items.len()));
                    body(ui, &format!("{outcome} Purge found these leftovers ({}). Safe ones are ticked; tick Review ones if you no longer need their settings.", fmt_bytes(size)));
                    ui.add_space(12.0);
                    item_list(ui, items, checked, 300.0);
                    ui.add_space(16.0);
                    let pick = chosen(items, checked);
                    ui.allocate_ui_with_layout(vec2(ui.available_width(), 36.0), egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let label = format!("Move {} to quarantine", pick.len());
                        if accent_button(ui, &label, busy && !pick.is_empty()).clicked() {
                            then = Then::Quarantine(format!("Leftovers of {}", program.name), pick);
                        }
                        ui.add_space(8.0);
                        if plain_button(ui, "Keep them").clicked() {
                            then = Then::Close;
                        }
                    });
                }
                Dialog::Force { program, items, checked, warnings, restore_point } => {
                    title(ui, &format!("Force remove {}?", program.name));
                    body(ui, "Purge closes it and moves everything below into quarantine instead of running its uninstaller. You can put it all back from History.");
                    for w in warnings.iter() {
                        ui.add_space(6.0);
                        ui.label(egui::RichText::new(format!("⚠ {w}")).size(12.5).color(theme::IO));
                    }
                    ui.add_space(12.0);
                    if items.is_empty() {
                        body(ui, "Purge found nothing of it on disk or in the registry.");
                    } else {
                        item_list(ui, items, checked, 260.0);
                    }
                    ui.add_space(12.0);
                    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), if elevated { Sense::click() } else { Sense::hover() });
                    widgets::switch(ui.painter(), pos2(r.left() + 20.0, r.center().y), *restore_point, resp.hovered(), elevated);
                    let text = if elevated { "Create a restore point first" } else { "Restore point needs administrator rights" };
                    ui.painter().text(pos2(r.left() + 52.0, r.center().y), Align2::LEFT_CENTER, text, theme::text(13.0), if elevated { theme::INK } else { theme::INK3 });
                    if resp.clicked() {
                        *restore_point = !*restore_point;
                    }
                    ui.add_space(16.0);
                    let pick = chosen(items, checked);
                    ui.allocate_ui_with_layout(vec2(ui.available_width(), 36.0), egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if accent_button(ui, &format!("Force remove ({})", pick.len()), busy && !pick.is_empty()).clicked() {
                            then = Then::RunForce(Box::new(program.clone()), pick, *restore_point);
                        }
                        ui.add_space(8.0);
                        if plain_button(ui, "Cancel").clicked() {
                            then = Then::Close;
                        }
                        if !elevated {
                            ui.add_space(8.0);
                            if plain_button(ui, "Restart as administrator").clicked() {
                                then = Then::Admin;
                            }
                        }
                    });
                }
                Dialog::Result { title: t, lines } => {
                    title(ui, t);
                    for l in lines.iter() {
                        body(ui, l);
                        ui.add_space(2.0);
                    }
                    ui.add_space(18.0);
                    ui.allocate_ui_with_layout(vec2(ui.available_width(), 36.0), egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if accent_button(ui, "OK", true).clicked() {
                            then = Then::Close;
                        }
                    });
                }
                Dialog::StoreConfirm { id, distros, understood } => {
                    let Some(p) = self.programs.iter().find(|p| &p.id == id).cloned() else {
                        then = Then::Close;
                        return;
                    };
                    title(ui, &format!("Remove {}?", p.name));
                    let who = if elevated { "for every account on this PC, and new accounts will not get it" } else { "for your account" };
                    body(ui, &format!(
                        "Windows removes the app {who}, and deletes its settings and everything it saved with it. \
                         Store apps cannot be held in quarantine, so this cannot be undone from History. \
                         The app itself can be installed again from the Microsoft Store; its data cannot."
                    ));
                    if p.builtin {
                        ui.add_space(6.0);
                        ui.label(egui::RichText::new("⚠ It ships with Windows. Features that use it may stop working.").size(12.5).color(theme::IO));
                    }
                    let needs_tick = !distros.is_empty();
                    if needs_tick {
                        ui.add_space(8.0);
                        ui.label(
                            egui::RichText::new(format!(
                                "⚠ This is a Linux system for WSL ({}). Removing it permanently deletes that Linux installation and every file in it: \
                                 your home folder, projects and installed packages. Copy anything you need out of it first \
                                 (or run: wsl --export <name> <file.tar>).",
                                distros.join(", ")
                            ))
                            .size(12.5)
                            .color(theme::DANGER),
                        );
                        ui.add_space(8.0);
                        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::click());
                        widgets::checkbox(ui.painter(), pos2(r.left() + 10.0, r.center().y), *understood, false, resp.hovered());
                        ui.painter().text(pos2(r.left() + 30.0, r.center().y), Align2::LEFT_CENTER, "I understand my Linux files will be deleted", theme::text(13.0), theme::INK);
                        if resp.clicked() {
                            *understood = !*understood;
                        }
                    }
                    let ok = !needs_tick || *understood;
                    ui.add_space(20.0);
                    ui.allocate_ui_with_layout(vec2(ui.available_width(), 36.0), egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if accent_button(ui, "Remove", busy && ok).clicked() && ok {
                            then = Then::RemoveStore(p.id.clone());
                        }
                        ui.add_space(8.0);
                        if plain_button(ui, "Cancel").clicked() {
                            then = Then::Close;
                        }
                    });
                }
                Dialog::EmptyConfirm(which) => {
                    let (t, b) = match which {
                        Some(_) => ("Delete this for good?", "Its files and registry backups are deleted permanently and it can no longer be restored."),
                        None => ("Empty the quarantine?", "Everything held is deleted permanently and can no longer be restored."),
                    };
                    title(ui, t);
                    body(ui, b);
                    ui.add_space(20.0);
                    ui.allocate_ui_with_layout(vec2(ui.available_width(), 36.0), egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if accent_button(ui, "Delete permanently", busy).clicked() {
                            then = Then::Empty(which.clone());
                        }
                        ui.add_space(8.0);
                        if plain_button(ui, "Cancel").clicked() {
                            then = Then::Close;
                        }
                    });
                }
            }
        });
        let waiting = matches!(dialog, Dialog::Working(_));
        if modal.should_close() && !waiting && matches!(then, Then::Keep) {
            then = Then::Close;
        }
        match then {
            Then::Keep => self.dialog = Some(dialog),
            Then::Close => {}
            Then::Uninstall(id) => self.start_uninstall(&id),
            Then::Force(id) => self.start_force(&id),
            Then::RunForce(p, items, rp) => self.run_force(*p, items, rp),
            Then::Quarantine(t, items) => self.run_quarantine(purge_core::quarantine::Action::Leftovers, t, items),
            Then::RemoveStore(id) => self.remove_store_app(&id),
            Then::Empty(which) => self.empty_quarantine(which),
            Then::Admin => self.restart_as_admin(),
        }
        let _ = Rect::NOTHING;
    }
}

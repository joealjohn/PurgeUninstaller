//! Window state, background work and the page layout.

mod chrome;
mod details;
mod list;

use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{Receiver, Sender, channel};

use eframe::egui::{self, ColorImage, TextureHandle, TextureOptions};
use purge_core::icon::IconImage;
use purge_core::programs::{self, Kind, Program};
use purge_core::uninstall::{self, Outcome};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Programs,
    Games,
    Store,
    Leftovers,
    Startup,
    History,
    Settings,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Group {
    Programs,
    Games,
    System,
}

impl Group {
    fn of(k: Kind) -> Group {
        match k {
            Kind::Program => Group::Programs,
            Kind::Game => Group::Games,
            Kind::System => Group::System,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SortCol {
    Name,
    Size,
    Version,
    Installed,
    Source,
}

pub enum Row {
    Group(Group, usize, u64),
    Item(usize),
}

enum Msg {
    Programs(Vec<Program>),
    Size(String, u64),
    Icon(String, Option<IconImage>),
    Uninstalled(String, Outcome),
}

enum IconState {
    Pending,
    Ready(TextureHandle),
    Missing,
}

pub struct App {
    ctx: egui::Context,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    jobs: Sender<Job>,
    measured: HashSet<String>,
    last_frame: std::time::Instant,
    started: std::time::Instant,
    trimmed: bool,
    minimized: bool,

    programs: Vec<Program>,
    loading: bool,
    icons: HashMap<String, IconState>,
    disk: Option<(u64, u64)>,

    tab: Tab,
    search: String,
    search_id: egui::Id,
    sort: SortCol,
    desc: bool,
    collapsed: HashSet<Group>,
    selected: Option<String>,
    confirm: Option<String>,
    busy: Option<String>,
    status: String,
}

impl App {
    pub fn new(ctx: &egui::Context) -> Self {
        let (tx, rx) = channel();
        let jobs = spawn_worker(ctx.clone(), tx.clone());
        let mut app = Self {
            ctx: ctx.clone(),
            tx,
            rx,
            jobs,
            measured: HashSet::new(),
            last_frame: std::time::Instant::now(),
            started: std::time::Instant::now(),
            trimmed: false,
            minimized: false,
            programs: Vec::new(),
            loading: true,
            icons: HashMap::new(),
            disk: purge_core::disk::system_drive(),
            tab: Tab::Programs,
            search: String::new(),
            search_id: egui::Id::unique("search"),
            sort: SortCol::Size,
            desc: true,
            collapsed: HashSet::from([Group::System]),
            selected: None,
            confirm: None,
            busy: None,
            status: String::new(),
        };
        app.reload();
        app
    }

    /// Read the installed programs again, off the UI thread.
    fn reload(&mut self) {
        self.loading = true;
        self.measured.clear();
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            low_priority();
            let _ = tx.send(Msg::Programs(programs::list()));
            ctx.request_repaint();
        });
    }

    /// A program that reports no size gets its folder measured, once, when
    /// its row first shows: no disk walk for rows nobody looks at.
    fn measure(&mut self, p: &Program) {
        if p.size == 0
            && let Some(loc) = &p.location
            && self.measured.insert(p.id.clone())
        {
            let _ = self.jobs.send(Job::Size(p.id.clone(), loc.clone()));
        }
    }

    /// Veyron's cap: egui draws on every input event, and some OpenGL drivers
    /// do not wait for vsync, so a moving mouse could draw hundreds of frames
    /// a second. Never more than 60; idle, nothing is drawn at all.
    fn cap_frame_rate(&mut self) {
        const MIN_FRAME: std::time::Duration = std::time::Duration::from_micros(16_667);
        let since = self.last_frame.elapsed();
        if since < MIN_FRAME {
            std::thread::sleep(MIN_FRAME - since);
        }
        self.last_frame = std::time::Instant::now();
    }

    fn receive(&mut self) {
        while let Ok(m) = self.rx.try_recv() {
            match m {
                Msg::Programs(list) => {
                    self.programs = list;
                    self.loading = false;
                    // Programs and games that report no size are measured now, once,
                    // on the low-priority worker, so sorting by size is right from the
                    // start (Office and Visual Studio report none). Hidden system
                    // components wait until their row is shown.
                    let todo: Vec<Program> = self.programs.iter().filter(|p| p.kind != Kind::System && p.size == 0).cloned().collect();
                    for p in &todo {
                        self.measure(p);
                    }
                    if self.selected.as_ref().is_some_and(|s| !self.programs.iter().any(|p| &p.id == s)) {
                        self.selected = None;
                    }
                    self.disk = purge_core::disk::system_drive();
                }
                Msg::Size(id, size) => {
                    if let Some(p) = self.programs.iter_mut().find(|p| p.id == id) {
                        p.size = size;
                    }
                }
                Msg::Icon(id, img) => {
                    let state = match img {
                        Some(img) => {
                            let color = ColorImage::from_rgba_unmultiplied([img.width as usize, img.height as usize], &img.rgba);
                            IconState::Ready(self.ctx.load_texture(format!("icon-{id}"), color, TextureOptions::LINEAR))
                        }
                        None => IconState::Missing,
                    };
                    self.icons.insert(id, state);
                }
                Msg::Uninstalled(name, outcome) => {
                    self.busy = None;
                    self.status = match outcome {
                        Outcome::Finished(0) => format!("{name}: uninstaller finished"),
                        Outcome::Finished(code) => format!("{name}: uninstaller exited with code {code}"),
                        Outcome::Cancelled => format!("{name}: cancelled at the administrator prompt"),
                        Outcome::Failed(e) => format!("{name}: could not start the uninstaller ({})", e.trim()),
                    };
                    self.reload();
                }
            }
        }
    }

    /// The icon texture for a program, asking the worker for it the first time.
    fn icon(&mut self, p: &Program) -> Option<egui::TextureId> {
        match self.icons.get(&p.id) {
            Some(IconState::Ready(t)) => Some(t.id()),
            Some(_) => None,
            None => {
                if let Some((file, idx)) = &p.icon {
                    let _ = self.jobs.send(Job::Icon(p.id.clone(), file.clone(), *idx));
                    self.icons.insert(p.id.clone(), IconState::Pending);
                } else {
                    self.icons.insert(p.id.clone(), IconState::Missing);
                }
                None
            }
        }
    }

    fn start_uninstall(&mut self, id: &str) {
        let Some(p) = self.programs.iter().find(|p| p.id == id) else { return };
        let Some((exe, args)) = uninstall::command(p) else {
            self.status = format!("{}: no uninstaller is registered (Force remove arrives with the leftover scan)", p.name);
            return;
        };
        let name = p.name.clone();
        self.busy = Some(name.clone());
        self.status = format!("Uninstalling {name}…");
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let outcome = uninstall::run(&exe, &args);
            let _ = tx.send(Msg::Uninstalled(name, outcome));
            ctx.request_repaint();
        });
    }

    /// Rows for the current page, grouped, filtered by the search and sorted.
    fn build_rows(&self) -> Vec<Row> {
        let q = self.search.trim().to_lowercase();
        let groups: &[Group] = match self.tab {
            Tab::Games => &[Group::Games],
            _ => &[Group::Programs, Group::Games, Group::System],
        };
        let mut rows = Vec::new();
        for &g in groups {
            let mut items: Vec<usize> = (0..self.programs.len())
                .filter(|&i| {
                    let p = &self.programs[i];
                    Group::of(p.kind) == g
                        && (q.is_empty()
                            || p.name.to_lowercase().contains(&q)
                            || p.publisher.to_lowercase().contains(&q)
                            || p.location.as_deref().is_some_and(|l| l.to_lowercase().contains(&q)))
                })
                .collect();
            if items.is_empty() {
                continue;
            }
            items.sort_by(|&a, &b| {
                let (a, b) = (&self.programs[a], &self.programs[b]);
                let o = match self.sort {
                    SortCol::Name => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
                    SortCol::Size => a.size.cmp(&b.size),
                    SortCol::Version => a.version.cmp(&b.version),
                    SortCol::Installed => a.installed.cmp(&b.installed),
                    SortCol::Source => a.hive.label().cmp(b.hive.label()),
                };
                if self.desc { o.reverse() } else { o }
            });
            let total = items.iter().map(|&i| self.programs[i].size).sum();
            rows.push(Row::Group(g, items.len(), total));
            if !self.collapsed.contains(&g) || !q.is_empty() {
                rows.extend(items.into_iter().map(Row::Item));
            }
        }
        rows
    }
}

/// Veyron's trim: drop every page Windows can page back in on demand.
fn trim_own_memory() {
    use windows::Win32::System::Threading::{GetCurrentProcess, SetProcessWorkingSetSize};
    let _ = unsafe { SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX) };
}

fn low_priority() {
    use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL};
    unsafe {
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
    }
}

enum Job {
    Icon(String, String, i32),
    Size(String, String),
}

/// One low-priority thread reads icons and folder sizes as rows first show
/// them, so the list never waits and nothing runs for rows never seen.
fn spawn_worker(ctx: egui::Context, tx: Sender<Msg>) -> Sender<Job> {
    let (req_tx, req_rx) = channel::<Job>();
    std::thread::spawn(move || {
        low_priority();
        // The shell's icon calls want COM on this thread.
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED);
        }
        let size = (32.0 * ctx.pixels_per_point()).round().clamp(16.0, 64.0) as i32;
        while let Ok(job) = req_rx.recv() {
            let msg = match job {
                Job::Icon(id, file, idx) => Msg::Icon(id, purge_core::icon::extract(&file, idx, size)),
                Job::Size(id, loc) => Msg::Size(id, programs::folder_size(std::path::Path::new(&loc))),
            };
            if tx.send(msg).is_err() {
                break;
            }
            ctx.request_repaint();
        }
    });
    req_tx
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        use crate::theme::{TOOLBAR_H, WINDOW};
        let ctx = ui.ctx().clone();
        self.cap_frame_rate();
        self.receive();
        // Give one-time start-up memory (fonts, the registry read, the first
        // icons) back to Windows once the list is up, and again on minimize.
        let minimized = ctx.input(|i| i.viewport().minimized.unwrap_or(false));
        if (!self.trimmed && !self.loading && self.started.elapsed() > std::time::Duration::from_secs(3)) || (minimized && !self.minimized) {
            trim_own_memory();
            self.trimmed = true;
        } else if !self.trimmed {
            ctx.request_repaint_after(std::time::Duration::from_secs(1));
        }
        self.minimized = minimized;
        self.shortcuts(&ctx);
        let bg = egui::Frame::new().fill(WINDOW);

        egui::Panel::top("toolbar").exact_size(TOOLBAR_H).frame(bg).show_separator_line(false).show(ui, |ui| self.toolbar(ui));
        egui::Panel::top("nav")
            .frame(bg.inner_margin(egui::Margin { left: 16, right: 16, top: 0, bottom: 8 }))
            .show_separator_line(false)
            .show(ui, |ui| self.nav(ui));
        egui::Panel::bottom("status")
            .frame(bg.inner_margin(egui::Margin { left: 16, right: 16, top: 6, bottom: 8 }))
            .show_separator_line(false)
            .show(ui, |ui| self.status_bar(ui));

        match self.tab {
            Tab::Programs | Tab::Games => {
                egui::Panel::top("summary")
                    .exact_size(108.0)
                    .frame(bg.inner_margin(egui::Margin { left: 16, right: 16, top: 0, bottom: 8 }))
                    .show_separator_line(false)
                    .show(ui, |ui| self.summary(ui));
                if ui.available_width() - crate::theme::DETAILS_W >= 760.0 {
                    egui::Panel::right("details")
                        .exact_size(crate::theme::DETAILS_W)
                        .frame(bg.inner_margin(egui::Margin { left: 0, right: 16, top: 0, bottom: 0 }))
                        .show_separator_line(false)
                        .show(ui, |ui| self.details(ui));
                }
                egui::CentralPanel::default()
                    .frame(bg.inner_margin(egui::Margin { left: 16, right: 8, top: 0, bottom: 0 }))
                    .show(ui, |ui| self.table(ui));
            }
            _ => {
                egui::CentralPanel::default()
                    .frame(bg.inner_margin(egui::Margin { left: 16, right: 16, top: 0, bottom: 0 }))
                    .show(ui, |ui| self.coming_soon(ui));
            }
        }
        self.confirm_dialog(&ctx);
        chrome::resize_edges(&ctx);
    }
}

//! Window state, background work and the page layout.

mod chrome;
mod details;
mod dialogs;
mod list;
mod pages;

use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{Receiver, Sender, channel};

use eframe::egui::{self, ColorImage, TextureHandle, TextureOptions};
use purge_core::icon::IconImage;
use purge_core::leftovers::{self, Leftover, Rating};
use purge_core::programs::{self, Hive, Installer, Kind, Program};
use purge_core::quarantine::{self, Action, Entry, Report};
use purge_core::startup::{self, StartupItem};
use purge_core::uninstall::{self, Outcome};

use crate::settings::Settings;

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
    Store,
    BuiltIn,
}

impl Group {
    fn of(p: &Program) -> Group {
        match p.kind {
            Kind::Program => Group::Programs,
            Kind::Game => Group::Games,
            Kind::System => Group::System,
            Kind::Store if p.builtin => Group::BuiltIn,
            Kind::Store => Group::Store,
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

/// Results coming back from worker threads.
enum Msg {
    Programs(Vec<Program>),
    Store(Vec<Program>),
    Size(String, u64),
    Icon(String, Option<IconImage>),
    /// An uninstaller finished: was the program still there, and what it left.
    Uninstalled { program: Program, outcome: Outcome, still: bool, items: Vec<Leftover> },
    /// What Force remove would take, and what to warn about.
    ForcePlan { program: Program, items: Vec<Leftover>, warnings: Vec<String> },
    /// The whole-PC compare scan.
    Scan(Vec<Leftover>),
    /// A quarantine operation finished.
    Done { title: String, report: Report, note: Option<String> },
    Restored { title: String, report: Report },
    StoreRemoved { name: String, result: Result<(), String> },
    History(Vec<Entry>),
    Startup(Vec<StartupItem>),
    /// Quarantine was emptied: say so and show History again.
    Emptied(String),
}

enum IconState {
    Pending,
    Ready(TextureHandle),
    Missing,
}

/// The one modal at a time.
pub enum Dialog {
    /// Uninstall this program (by id)?
    Confirm(String),
    /// Work in progress that the user waits for.
    Working(String),
    AfterUninstall { program: Program, items: Vec<Leftover>, checked: HashSet<String>, still: bool, outcome: String },
    Force { program: Program, items: Vec<Leftover>, checked: HashSet<String>, warnings: Vec<String>, restore_point: bool },
    Result { title: String, lines: Vec<String> },
    /// Remove this Store app (by id)?
    StoreConfirm { id: String, distros: Vec<String>, understood: bool },
    /// Empty one held operation (Some) or all of quarantine (None) for good?
    EmptyConfirm(Option<String>),
}

impl Dialog {
    /// The Store removal question, with any Linux systems the package would take with it.
    pub fn store(p: &Program) -> Dialog {
        let distros = p.uninstall.as_deref().map(purge_core::store::wsl_distros).unwrap_or_default();
        Dialog::StoreConfirm { id: p.id.clone(), distros, understood: false }
    }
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
    elevated: bool,
    settings: Settings,

    programs: Vec<Program>,
    loading: bool,
    store_loaded: bool,
    /// The Store list has arrived (a leftover scan waits for it).
    store_ready: bool,
    scan_waiting: bool,
    icons: HashMap<String, IconState>,
    disk: Option<(u64, u64)>,
    /// Purge's own icon, for the title bar.
    logo: TextureHandle,

    tab: Tab,
    search: String,
    search_id: egui::Id,
    sort: SortCol,
    desc: bool,
    collapsed: HashSet<Group>,
    selected: Option<String>,
    dialog: Option<Dialog>,
    busy: Option<String>,
    status: String,

    // Leftovers page
    leftovers: Vec<Leftover>,
    scanning: bool,
    scanned: Option<std::time::Instant>,
    checked: HashSet<String>,
    clean_after_scan: bool,
    rating_collapsed: HashSet<Rating>,

    // Startup and History pages
    startup: Vec<StartupItem>,
    startup_loading: bool,
    history: Vec<Entry>,
}

impl App {
    pub fn new(ctx: &egui::Context) -> Self {
        let (tx, rx) = channel();
        let jobs = spawn_worker(ctx.clone(), tx.clone());
        let settings = Settings::load();
        let mut collapsed = HashSet::from([Group::System, Group::BuiltIn]);
        if !settings.show_system {
            collapsed.insert(Group::System);
        }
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
            elevated: purge_core::system::is_elevated(),
            programs: Vec::new(),
            loading: true,
            store_loaded: false,
            store_ready: false,
            scan_waiting: false,
            icons: HashMap::new(),
            disk: purge_core::disk::system_drive(),
            logo: ctx.load_texture("purge-logo", ColorImage::from_rgba_unmultiplied([64, 64], crate::theme::ICON_64), TextureOptions::LINEAR),
            tab: Tab::Programs,
            search: String::new(),
            search_id: egui::Id::unique("search"),
            sort: SortCol::Size,
            desc: true,
            collapsed,
            selected: None,
            dialog: None,
            busy: None,
            status: String::new(),
            leftovers: Vec::new(),
            scanning: false,
            scanned: None,
            checked: HashSet::new(),
            clean_after_scan: false,
            rating_collapsed: HashSet::new(),
            startup: Vec::new(),
            startup_loading: false,
            history: Vec::new(),
            settings,
        };
        app.reload();
        // Quarantine older than the setting is emptied once, at start, in the background.
        let keep = app.settings.keep_days;
        app.spawn(move || {
            quarantine::expire(keep);
            Some(Msg::History(quarantine::history()))
        });
        app
    }

    /// Runs `work` on a low-priority thread; its message, if any, comes back
    /// through `receive` and wakes the window.
    fn spawn(&self, work: impl FnOnce() -> Option<Msg> + Send + 'static) {
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            low_priority();
            unsafe {
                let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
            }
            if let Some(m) = work() {
                let _ = tx.send(m);
            }
            ctx.request_repaint();
        });
    }

    /// Read the installed programs again, off the UI thread.
    fn reload(&mut self) {
        self.loading = true;
        self.measured.clear();
        self.spawn(|| Some(Msg::Programs(programs::list())));
    }

    fn load_store(&mut self) {
        self.store_loaded = true;
        self.spawn(|| Some(Msg::Store(purge_core::store::list())));
    }

    fn load_startup(&mut self) {
        self.startup_loading = true;
        self.spawn(|| Some(Msg::Startup(startup::list())));
    }

    fn load_history(&self) {
        self.spawn(|| Some(Msg::History(quarantine::history())));
    }

    /// Everything installed, Store apps included: what the leftover scans
    /// compare against (a Store app's data folder is not a leftover).
    fn installed(&self) -> Vec<Program> {
        self.programs.clone()
    }

    fn start_scan(&mut self) {
        if self.scanning {
            return;
        }
        self.scanning = true;
        // Compare against the full list only: wait for programs and Store apps.
        if self.loading || !self.store_ready {
            self.scan_waiting = true;
            return;
        }
        self.run_scan();
    }

    fn run_scan(&mut self) {
        self.scan_waiting = false;
        let programs = self.installed();
        let registry = self.settings.scan_registry;
        self.spawn(move || Some(Msg::Scan(leftovers::scan_all(&programs, registry))));
    }

    /// One click: scan if needed, then move every Safe item to quarantine.
    fn clean_all_junk(&mut self) {
        if self.busy.is_some() {
            return;
        }
        let fresh = self.scanned.is_some_and(|t| t.elapsed() < std::time::Duration::from_secs(120)) && !self.scanning;
        if !fresh {
            self.clean_after_scan = true;
            self.dialog = Some(Dialog::Working("Scanning for junk…".into()));
            self.start_scan();
            return;
        }
        let items: Vec<Leftover> = self.leftovers.iter().filter(|l| l.rating == Rating::Safe).cloned().collect();
        if items.is_empty() {
            self.dialog = Some(Dialog::Result { title: "No junk found".into(), lines: vec!["Nothing rated Safe is left to clean.".into()] });
            return;
        }
        self.run_quarantine(Action::Clean, "Junk".into(), items);
    }

    /// Moves items to quarantine on a worker and shows the outcome.
    fn run_quarantine(&mut self, action: Action, title: String, items: Vec<Leftover>) {
        let n = items.len();
        self.busy = Some(format!("Moving {n} items to quarantine…"));
        self.dialog = Some(Dialog::Working(format!("Moving {n} items to quarantine…")));
        self.spawn(move || {
            let report = quarantine::store(action, &title, &items);
            Some(Msg::Done { title, report, note: None })
        });
    }

    /// A program that reports no size gets its folder measured, once.
    fn measure(&mut self, p: &Program) {
        if p.size == 0
            && let Some(loc) = &p.location
            && self.measured.insert(p.id.clone())
        {
            let _ = self.jobs.send(Job::Size(p.id.clone(), loc.clone()));
        }
    }

    /// Veyron's cap: never more than 60 frames a second; idle, none at all.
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
                    let store: Vec<Program> = self.programs.drain(..).filter(|p| p.hive == Hive::Store).collect();
                    self.programs = list;
                    self.programs.extend(store);
                    self.loading = false;
                    let todo: Vec<Program> = self.programs.iter().filter(|p| matches!(p.kind, Kind::Program | Kind::Game) && p.size == 0).cloned().collect();
                    for p in &todo {
                        self.measure(p);
                    }
                    self.drop_stale_selection();
                    self.disk = purge_core::disk::system_drive();
                }
                Msg::Store(list) => {
                    self.programs.retain(|p| p.hive != Hive::Store);
                    self.programs.extend(list);
                    self.store_ready = true;
                    self.drop_stale_selection();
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
                Msg::Uninstalled { program, outcome, still, items } => {
                    self.busy = None;
                    let outcome = match outcome {
                        Outcome::Finished(0) => "The uninstaller finished.".to_owned(),
                        Outcome::Finished(code) => format!("The uninstaller finished with code {code}."),
                        Outcome::Cancelled => "Cancelled at the administrator prompt.".to_owned(),
                        Outcome::Failed(e) => format!("The uninstaller could not start: {}", e.trim()),
                    };
                    self.status = format!("{}: {}", program.name, outcome.trim_end_matches('.'));
                    if !still {
                        quarantine::log(Action::Uninstall, &program.name);
                    }
                    let checked = items.iter().filter(|l| l.rating == Rating::Safe).map(Leftover::id).collect();
                    if still || !items.is_empty() {
                        self.dialog = Some(Dialog::AfterUninstall { program, items, checked, still, outcome });
                    } else {
                        self.dialog = Some(Dialog::Result { title: format!("{} is uninstalled", program.name), lines: vec![outcome, "Nothing was left behind.".into()] });
                    }
                    self.reload();
                    self.load_history();
                }
                Msg::ForcePlan { program, items, warnings } => {
                    self.busy = None;
                    let checked = items.iter().map(Leftover::id).collect();
                    let restore_point = self.settings.restore_point && self.elevated;
                    self.dialog = Some(Dialog::Force { program, items, checked, warnings, restore_point });
                }
                Msg::Scan(items) => {
                    self.scanning = false;
                    self.scanned = Some(std::time::Instant::now());
                    // Keep what was ticked if it is still there; Safe items start ticked.
                    let ids: HashSet<String> = items.iter().map(Leftover::id).collect();
                    let first = self.leftovers.is_empty();
                    self.checked.retain(|c| ids.contains(c));
                    if first {
                        self.checked = items.iter().filter(|l| l.rating == Rating::Safe).map(Leftover::id).collect();
                    }
                    self.leftovers = items;
                    if self.clean_after_scan {
                        self.clean_after_scan = false;
                        self.dialog = None;
                        self.clean_all_junk();
                    } else if matches!(self.dialog, Some(Dialog::Working(_))) {
                        self.dialog = None;
                    }
                }
                Msg::Done { title, report, note } => {
                    self.busy = None;
                    let mut lines = vec![match (report.done, report.bytes) {
                        (0, _) => "Nothing could be moved to quarantine.".to_owned(),
                        (n, 0) => format!("{} moved to quarantine.", crate::widgets::count(n, "items")),
                        (n, b) => format!("{} moved to quarantine, {}.", crate::widgets::count(n, "items"), crate::widgets::fmt_bytes(b)),
                    }];
                    if report.done > 0 {
                        lines.push("Undo it any time from History.".into());
                    }
                    if let Some(n) = note {
                        lines.push(n);
                    }
                    for (what, why) in report.failed.iter().take(8) {
                        lines.push(format!("Not moved: {what} ({why})"));
                    }
                    if report.failed.len() > 8 {
                        lines.push(format!("…and {} more not moved.", report.failed.len() - 8));
                    }
                    if !self.elevated && report.failed.iter().any(|(_, w)| w.contains("administrator")) {
                        lines.push("Restart Purge as administrator to remove machine-wide items.".into());
                    }
                    self.status = format!("{title}: {} items to quarantine", report.done);
                    self.dialog = Some(Dialog::Result { title: if report.done > 0 { format!("{title} removed") } else { "Nothing was removed".into() }, lines });
                    self.reload();
                    self.load_history();
                    if self.scanned.is_some() {
                        self.start_scan();
                    }
                    if !self.startup.is_empty() {
                        self.load_startup();
                    }
                    self.disk = purge_core::disk::system_drive();
                }
                Msg::Restored { title, report } => {
                    self.busy = None;
                    let mut lines = vec![format!("{} items put back.", report.done)];
                    for (what, why) in report.failed.iter().take(8) {
                        lines.push(format!("Not restored: {what} ({why})"));
                    }
                    self.dialog = Some(Dialog::Result { title: format!("{title} restored"), lines });
                    self.reload();
                    self.load_history();
                }
                Msg::StoreRemoved { name, result } => {
                    self.busy = None;
                    match result {
                        Ok(()) => {
                            quarantine::log(Action::StoreRemove, &name);
                            self.status = format!("{name} removed");
                    if matches!(self.dialog, Some(Dialog::Working(_))) {
                        self.dialog = None;
                    }
                            self.load_history();
                        }
                        Err(e) => {
                            self.dialog = Some(Dialog::Result { title: format!("{name} was not removed"), lines: vec![e, store_hint(self.elevated)] });
                        }
                    }
                    self.load_store();
                }
                Msg::History(h) => self.history = h,
                Msg::Startup(s) => {
                    self.startup = s;
                    self.startup_loading = false;
                }
                Msg::Emptied(s) => {
                    self.busy = None;
                    self.status = s;
                    self.load_history();
                }
            }
        }
    }

    fn drop_stale_selection(&mut self) {
        if self.selected.as_ref().is_some_and(|s| !self.programs.iter().any(|p| &p.id == s)) {
            self.selected = None;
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

    /// Runs the program's own uninstaller, waits for it (and the copies it
    /// starts), then scans for what it left behind.
    fn start_uninstall(&mut self, id: &str) {
        let Some(p) = self.programs.iter().find(|p| p.id == id).cloned() else { return };
        if p.hive == Hive::Store {
            self.dialog = Some(Dialog::store(&p));
            return;
        }
        let Some((exe, args)) = uninstall::command(&p) else {
            // Nothing to run (no uninstaller, Epic): Force remove is the way.
            self.start_force(id);
            return;
        };
        self.busy = Some(format!("Uninstalling {}…", p.name));
        self.status = format!("Uninstalling {}…", p.name);
        self.dialog = Some(Dialog::Working(format!("Waiting for the {} uninstaller…", p.name)));
        let scan = self.settings.scan_after_uninstall && p.installer != Installer::Steam;
        self.spawn(move || {
            let started = purge_core::system::now_filetime();
            let outcome = uninstall::run(&exe, &args);
            if matches!(outcome, Outcome::Finished(_)) && p.installer != Installer::Steam {
                uninstall::wait_for_helpers(started, p.location.as_deref());
            }
            let now = programs::list();
            let still = match p.hive {
                Hive::Launcher | Hive::Store => false,
                _ => now.iter().any(|q| q.id == p.id),
            };
            let items = if scan && !still && !matches!(outcome, Outcome::Cancelled) { leftovers::scan_for(&p, &now) } else { Vec::new() };
            Some(Msg::Uninstalled { program: p, outcome, still, items })
        });
    }

    /// Plans Force remove (what it would take and the warnings) on a worker.
    fn start_force(&mut self, id: &str) {
        let Some(p) = self.programs.iter().find(|p| p.id == id).cloned() else { return };
        if p.hive == Hive::Store {
            self.dialog = Some(Dialog::store(&p));
            return;
        }
        self.busy = Some(format!("Looking at everything {} has…", p.name));
        self.dialog = Some(Dialog::Working(format!("Finding everything that belongs to {}…", p.name)));
        let programs = self.installed();
        self.spawn(move || {
            let items = leftovers::scan_for(&p, &programs);
            let warnings = uninstall::warnings(&p, &programs);
            Some(Msg::ForcePlan { program: p, items, warnings })
        });
    }

    fn run_force(&mut self, program: Program, items: Vec<Leftover>, restore_point: bool) {
        self.busy = Some(format!("Removing {}…", program.name));
        self.dialog = Some(Dialog::Working(format!("Removing {}…", program.name)));
        self.spawn(move || {
            let (report, note) = uninstall::force_remove(&program, &items, restore_point);
            Some(Msg::Done { title: program.name.clone(), report, note })
        });
    }

    fn remove_store_app(&mut self, id: &str) {
        let Some(p) = self.programs.iter().find(|p| p.id == id).cloned() else { return };
        self.busy = Some(format!("Removing {}…", p.name));
        self.dialog = Some(Dialog::Working(format!("Removing {}…", p.name)));
        let all = self.elevated;
        self.spawn(move || {
            let result = purge_core::store::remove(&p.key, p.uninstall.as_deref(), all);
            Some(Msg::StoreRemoved { name: p.name, result })
        });
    }

    fn restore(&mut self, e: &Entry) {
        self.busy = Some(format!("Restoring {}…", e.title));
        self.dialog = Some(Dialog::Working(format!("Putting {} back…", e.title)));
        let (id, title) = (e.id.clone(), e.title.clone());
        self.spawn(move || Some(Msg::Restored { report: quarantine::restore(&id), title }));
    }

    fn empty_quarantine(&mut self, which: Option<String>) {
        self.busy = Some("Emptying quarantine…".into());
        self.spawn(move || {
            let before = quarantine::held_bytes();
            match which {
                Some(id) => quarantine::empty(&id),
                None => {
                    for e in quarantine::history().iter().filter(|e| e.state == quarantine::State::Held) {
                        quarantine::empty(&e.id);
                    }
                }
            }
            let freed = before.saturating_sub(quarantine::held_bytes());
            Some(Msg::Emptied(format!("Quarantine emptied: {} freed", crate::widgets::fmt_bytes(freed))))
        });
    }

    /// Rows for the current page, grouped, filtered by the search and sorted.
    fn build_rows(&self) -> Vec<Row> {
        let q = self.search.trim().to_lowercase();
        let groups: &[Group] = match self.tab {
            Tab::Games => &[Group::Games],
            Tab::Store => &[Group::Store, Group::BuiltIn],
            _ if self.settings.show_system => &[Group::Programs, Group::Games, Group::System],
            _ => &[Group::Programs, Group::Games],
        };
        let mut rows = Vec::new();
        for &g in groups {
            let mut items: Vec<usize> = (0..self.programs.len())
                .filter(|&i| {
                    let p = &self.programs[i];
                    Group::of(p) == g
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

    fn restart_as_admin(&mut self) {
        if purge_core::system::relaunch_elevated() {
            self.ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        } else {
            self.status = "Restart as administrator was cancelled".into();
        }
    }
}

fn store_hint(elevated: bool) -> String {
    if elevated {
        "Some apps are part of Windows and refuse removal even for administrators.".into()
    } else {
        "Restart Purge as administrator to remove apps for every user; some built-in apps need it.".into()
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
        // Give one-time start-up memory back to Windows once the list is up,
        // and again on minimize.
        let minimized = ctx.input(|i| i.viewport().minimized.unwrap_or(false));
        if (!self.trimmed && !self.loading && self.started.elapsed() > std::time::Duration::from_secs(3)) || (minimized && !self.minimized) {
            trim_own_memory();
            self.trimmed = true;
        } else if !self.trimmed {
            ctx.request_repaint_after(std::time::Duration::from_secs(1));
        }
        self.minimized = minimized;
        // Store apps load once the desktop programs are in, not at start.
        if !self.store_loaded && !self.loading {
            self.load_store();
        }
        if self.scan_waiting && !self.loading && self.store_ready {
            self.run_scan();
        }
        if self.tab == Tab::Startup && self.startup.is_empty() && !self.startup_loading {
            self.load_startup();
        }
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
            Tab::Programs | Tab::Games | Tab::Store => {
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
            tab => {
                egui::CentralPanel::default().frame(bg.inner_margin(egui::Margin { left: 16, right: 16, top: 0, bottom: 0 })).show(ui, |ui| match tab {
                    Tab::Leftovers => self.leftovers_page(ui),
                    Tab::Startup => self.startup_page(ui),
                    Tab::History => self.history_page(ui),
                    _ => self.settings_page(ui),
                });
            }
        }
        self.dialogs(&ctx);
        chrome::resize_edges(&ctx);
    }
}

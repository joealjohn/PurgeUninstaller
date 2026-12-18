//! The compare scan. Everything installed programs, running processes,
//! services, startup entries and working shortcuts own is gathered into an
//! owner index; folders, registry keys, shortcuts and entries that nothing
//! owns any more are leftovers.
//!
//! Every leftover is rated:
//! - **Safe**: provably dead. A shortcut or startup entry to a missing file,
//!   an uninstall entry whose uninstaller and folder are gone, an empty
//!   folder, a program folder with no program files left, temporary files.
//!   "Clean all junk" removes only these.
//! - **Review**: probably a leftover, but it may hold settings or saves.
//!   Shown with the reason; the user decides.
//!
//! Windows itself (the Windows folder, Microsoft and Windows vendor
//! folders and keys, drivers) is never offered.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use windows::Win32::System::Registry::KEY_READ;

use crate::programs::{Installer, Kind, Program, folder_size};
use crate::system::inside;
use crate::{games, reg, shell, system};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Rating {
    Safe,
    Review,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum What {
    Folder,
    File,
    Shortcut,
    /// A registry key and everything under it.
    Registry,
    /// One registry value (a startup entry).
    Value,
    UninstallEntry,
    /// A service or driver registration (stopped before it is removed).
    Service,
    /// A group of temporary files.
    Temp,
}

impl What {
    pub fn label(self) -> &'static str {
        match self {
            What::Folder => "Folder",
            What::File => "File",
            What::Shortcut => "Shortcut",
            What::Registry => "Registry key",
            What::Value => "Startup entry",
            What::UninstallEntry => "Uninstall entry",
            What::Service => "Service",
            What::Temp => "Temporary files",
        }
    }
    pub fn is_registry(self) -> bool {
        matches!(self, What::Registry | What::Value | What::UninstallEntry | What::Service)
    }
}

#[derive(Clone, Debug)]
pub struct Leftover {
    pub what: What,
    /// A file or folder path, or a registry key as `HKCU\…` / `HKLM\…`.
    pub path: String,
    /// The value name, for `What::Value`.
    pub value: Option<String>,
    /// For `What::Temp`: every file and folder in the group.
    pub paths: Vec<String>,
    pub label: String,
    pub reason: String,
    pub rating: Rating,
    pub size: u64,
}

impl Leftover {
    /// Stable identity, for selection.
    pub fn id(&self) -> String {
        match &self.value {
            Some(v) => format!("{}\u{1}{v}", self.path),
            None => self.path.clone(),
        }
    }
    /// The paths that are moved for this item (files and folders only).
    pub fn files(&self) -> Vec<String> {
        if self.paths.is_empty() { vec![self.path.clone()] } else { self.paths.clone() }
    }
}

// ---------------------------------------------------------------- names

/// Lower-case letters and digits only: "Brave Software" → "bravesoftware".
pub fn norm(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// Words that say nothing about which program something belongs to.
const STOP: &[&str] = &[
    "microsoft", "windows", "the", "and", "for", "with", "update", "updates", "updater", "runtime", "redistributable", "version", "edition",
    "setup", "install", "installer", "tools", "tool", "driver", "drivers", "service", "services", "software", "inc", "llc", "ltd", "corporation",
    "corp", "company", "gmbh", "limited", "technologies", "technology", "games", "game", "studio", "studios", "app", "apps", "application",
    "desktop", "client", "user", "core", "plus", "pro", "free", "sdk", "kit", "development", "package", "components", "component", "module",
    "library", "framework", "platform", "system", "systems", "online", "launcher", "manager", "helper", "support", "shared", "common", "data",
    "files", "program", "programs", "english", "bit", "x64", "x86", "amd64", "arm64", "beta", "preview", "stable", "portable", "host", "java",
    "net", "visual", "build", "web", "office", "home", "student", "personal",
];

/// Folder and key names under vendor folders that are part of almost every
/// program and never a leftover on their own.
const GENERIC_CHILD: &[&str] = &[
    "update", "updater", "updates", "common", "shared", "logs", "log", "cache", "caches", "crashpad", "crashreports", "userdata", "config",
    "configs", "settings", "data", "temp", "tmp", "plugins", "runtime", "installer", "installers", "downloads", "backup", "backups", "profiles",
    "default", "storage", "licenses", "license", "machine", "user", "users", "setup", "bin", "lib",
];

/// Top-level folder and key names (normalised) that belong to Windows, to
/// drivers, to every program, or to tools that keep no Uninstall entry.
/// (installed token, data folder names it also uses).
const ALIASES: &[(&str, &[&str])] = &[
    ("minecraft", &["mojang", "minecraftbedrock", "minecraftlauncher"]),
    ("grammarly", &["superhuman", "superhumanplatform", "iterablegrammarlyweb"]),
    ("omen", &["hpomenservices", "ogh", "omencommandcenter"]),
    ("cloudflare", &["comcloudflare", "cloudflarewarp"]),
];

const PROTECTED: &[&str] = &[
    "voiceaccess", "toastnotificationmanagercompat", "common", "productdata",
    "microsoft", "windows", "windowsapps", "packages", "temp", "tmp", "commonfiles", "internetexplorer", "windowsdefender", "windowsmail",
    "windowsmediaplayer", "windowsnt", "windowsphotoviewer", "windowsportabledevices", "windowssecurity", "windowssidebar", "windowspowershell",
    "modifiablewindowsapps", "referenceassemblies", "msbuild", "dotnet", "packagecache", "ssh", "usoshared", "usoprivate", "programs",
    "connecteddevicesplatform", "comms", "d3dscache", "crashdumps", "placeholdertilelogofolder", "publishers", "virtualstore", "history",
    "temporaryinternetfiles", "applicationdata", "packagemanagement", "nuget", "npm", "npmcache", "pnpm", "yarn", "pip", "uv", "cache",
    "fontcache", "iconcache", "elevateddiagnostics", "peerdistrepub", "desktopini", "uninstallinformation", "softwaredistribution", "intel",
    "nvidia", "nvidiacorporation", "amd", "ati", "atitechnologies", "realtek", "dolby", "waves", "synaptics", "elantech", "conexant",
    "qualcomm", "broadcom", "mediatek", "killernetworking", "dts", "nahimic", "maxxaudio", "alps", "oem", "purge", "hp", "hewlettpackard", "hpinc", "lenovo", "dell", "asus", "asustek", "acer", "msi", "samsung", "toshiba",
    "huawei", "razer", "alienware", "omen", "narrator", "wowaa32node", "qtproject", "vbandvbaprogramsettings", "mtkbt", "mtk", "soundresearch",
    "ageiatechnologies", "syncintegrationclients", "speech", "isolatedstorage", "shared", "cef", "netscape", "gsettings", "uuid", "classes", "clients",
    "policies", "registeredapplications", "wow6432node", "odbc", "khronos", "partner", "defaultuserenvironment", "appdatalow", "description",
    "hardware", "javasoft", "chromium", "wow64", "ms", "sysinternals", "gnu", "python", "pythoncore", "git", "nodejs", "rustup", "cargo",
    "dotnetcore", "netframework", "vstudio", "visualstudio", "vscode", "jetbrains", "systemprofile", "googleupdate", "github",
];

fn protected(name: &str) -> bool {
    let n = norm(name);
    n.is_empty()
        || name.starts_with('.')
        || name.starts_with('{')
        || name.starts_with('$')
        || n.starts_with("microsoft")
        || n.starts_with("windows")
        || n.starts_with("regid")
        || looks_like_guid(name)
        || PROTECTED.contains(&n.as_str())
}

/// `f73268a5-4451-5bb0-…` style names: machine-generated, owner unknowable.
fn looks_like_guid(name: &str) -> bool {
    let n = name.trim_matches(['{', '}']);
    n.len() >= 32 && n.chars().all(|c| c.is_ascii_hexdigit() || c == '-')
}

/// The name before its version: "7-Zip 24.09 (x64)" → "7zip",
/// "Git" → "git". A folder or key that starts with it is the program's.
fn lead(name: &str) -> String {
    let mut out = String::new();
    for (i, w) in name.split_whitespace().enumerate() {
        if i > 0 && (w.starts_with(|c: char| c.is_ascii_digit()) || w.starts_with('(') || w.starts_with('-')) {
            break;
        }
        out.push_str(w);
    }
    norm(&out)
}

/// Tokens that name a program: its full name without version words, its
/// distinctive words, neighbouring word pairs, and the same for publisher.
fn tokens(text: &str, out: &mut HashSet<String>) {
    let words: Vec<String> = text.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_lowercase).collect();
    let plain: Vec<&String> = words.iter().filter(|w| !w.chars().any(|c| c.is_ascii_digit())).collect();
    let full: String = plain.iter().map(|s| s.as_str()).collect();
    if full.len() >= 3 {
        out.insert(full);
    }
    let all = norm(text);
    if all.len() >= 3 {
        out.insert(all);
    }
    for w in &plain {
        if w.len() >= 4 && !STOP.contains(&w.as_str()) {
            out.insert((*w).clone());
        }
    }
    for pair in plain.windows(2) {
        let p = format!("{}{}", pair[0], pair[1]);
        if p.len() >= 6 {
            out.insert(p);
        }
    }
}

// ---------------------------------------------------------------- owners

/// What the installed and running software owns.
pub struct Owners {
    names: HashSet<String>,
    /// Tokens of program names (not publishers) and running executables.
    products: HashSet<String>,
    /// Program names before their version (`lead`); names starting with
    /// one belong to it ("gitforwindows" to "git").
    leads: HashSet<String>,
    /// Lower-case folders that are in use.
    paths: Vec<String>,
}

fn parent(p: &str) -> Option<String> {
    Path::new(p).parent().map(|d| d.to_string_lossy().into_owned()).filter(|d| d.len() > 3)
}

impl Owners {
    /// Everything except the program `skip` (for the scan after it is removed).
    pub fn build(programs: &[Program], skip: Option<&str>) -> Owners {
        let windir = shell::env("SystemRoot").unwrap_or_else(|| r"C:\Windows".into()).to_lowercase();
        let mut names = HashSet::new();
        let mut products = HashSet::new();
        let mut leads = HashSet::new();
        let mut paths = Vec::new();
        // The skipped program's own folder: its running processes, services,
        // shortcuts and startup entries live there and are its, not others'.
        let own: Vec<String> = programs
            .iter()
            .filter(|p| Some(p.id.as_str()) == skip)
            .filter_map(|p| p.location.as_deref())
            .flat_map(|l| {
                let l = l.to_lowercase();
                let generic = Path::new(&l).file_name().is_some_and(|n| matches!(norm(&n.to_string_lossy()).as_str(), "application" | "bin" | "app" | "program" | "x64" | "x86"));
                let up = if generic { parent(&l) } else { None };
                std::iter::once(l).chain(up)
            })
            .collect();
        let mut add_path = |p: &str| {
            let l = p.to_lowercase().trim_end_matches('\\').to_owned();
            if l.len() > 3 && !l.starts_with(&windir) && !own.iter().any(|o| inside(&l, o)) {
                paths.push(l);
            }
        };
        for p in programs.iter().filter(|p| Some(p.id.as_str()) != skip) {
            tokens(&p.name, &mut names);
            tokens(&p.name, &mut products);
            leads.insert(lead(&p.name));
            tokens(&p.publisher, &mut names);
            if let Some(l) = &p.location {
                add_path(l);
                if let Some(c) = Path::new(l).file_name() {
                    tokens(&c.to_string_lossy(), &mut products);
                }
                for c in Path::new(l).components().rev().take(2) {
                    tokens(&c.as_os_str().to_string_lossy(), &mut names);
                }
            }
            if let Some(u) = p.uninstall.as_deref().and_then(shell::exe_from_command).and_then(|e| parent(&e)) {
                let l = u.to_lowercase();
                if !l.contains(r"\installer\") && !l.contains(r"\package cache\") {
                    add_path(&u);
                }
            }
            if let Some((icon, _)) = &p.icon
                && let Some(d) = parent(icon)
                && !d.to_lowercase().contains(r"\installer\")
            {
                add_path(&d);
            }
        }
        let mine = own.clone();
        for proc in system::processes() {
            if mine.iter().any(|o| inside(&proc.path, o)) {
                continue;
            }
            if let Some(d) = parent(&proc.path) {
                add_path(&d);
            }
            tokens(&stem(&proc.path), &mut products);
            leads.insert(norm(&stem(&proc.path)));
        }
        for s in system::services() {
            if let Some(d) = s.image.as_deref().and_then(parent) {
                add_path(&d);
            }
            if !s.display.starts_with('@') {
                tokens(&s.display, &mut names);
            }
            tokens(&s.name, &mut names);
        }
        for item in crate::startup::list() {
            if item.exists
                && let Some(d) = item.path.as_deref().and_then(parent)
            {
                add_path(&d);
            }
            // Something set to start with Windows is in use, registered or not:
            // its name and its program's name are taken.
            if item.exists {
                tokens(&item.name, &mut names);
                if let Some(p) = item.path.as_deref() {
                    tokens(&stem(p), &mut names);
                    leads.insert(norm(&stem(p)));
                }
                if let Some(pb) = &item.publisher {
                    tokens(pb, &mut names);
                }
            }
        }
        for lnk in shell::start_menus().iter().chain(shell::desktops().iter()).flat_map(|d| shell::shortcuts_in(d)) {
            if let Some((t, _)) = shell::resolve_shortcut(&lnk)
                && Path::new(&t).exists()
                && let Some(d) = parent(&t)
            {
                add_path(&d);
            }
        }
        for a in games::steam_apps() {
            add_path(&a.dir.to_string_lossy());
        }
        // Data folders some programs keep under another name.
        for (owner, data) in ALIASES {
            if names.contains(*owner) || products.contains(*owner) {
                for d in *data {
                    names.insert((*d).to_owned());
                }
            }
        }
        paths.sort();
        paths.dedup();
        leads.retain(|l| l.len() >= 3);
        Owners { names, products, leads, paths }
    }

    /// A folder is in use when something owned lives in it, or it lives in
    /// something owned.
    pub fn owns_path(&self, dir: &str) -> bool {
        let d = dir.to_lowercase();
        self.paths.iter().any(|p| inside(p, &d) || inside(&d, p))
    }

    /// Something owned lives strictly inside `dir`: it is a vendor's
    /// container, not a program's own folder.
    fn holds_owned(&self, dir: &str) -> bool {
        let d = dir.to_lowercase();
        self.paths.iter().any(|p| *p != d && inside(p, &d))
    }

    /// `dir` is an owned folder or lies inside one.
    fn within_owned(&self, dir: &str) -> bool {
        let d = dir.to_lowercase();
        self.paths.iter().any(|p| inside(&d, p))
    }

    /// The name is a program's, so the folder is that program's own and
    /// everything in it belongs to it.
    fn is_product(&self, name: &str) -> bool {
        let f = norm(name);
        f.len() < 3 || self.products.contains(&f) || self.products.iter().any(|t| t.len() >= 5 && (f.starts_with(t.as_str()) || (f.len() >= 5 && t.starts_with(&f))))
    }

    pub fn owns_name(&self, name: &str) -> bool {
        // Reverse-domain names (`com.grammarly.web-client`): any distinctive part.
        let parts: Vec<&str> = name.split(['.', '-', '_', ' ']).collect();
        if parts.len() > 1
            && name.contains('.')
            && parts.iter().any(|p| p.len() >= 5 && !STOP.contains(&p.to_lowercase().as_str()) && self.owns_one(p))
        {
            return true;
        }
        self.owns_one(name)
    }

    fn owns_one(&self, name: &str) -> bool {
        let f = norm(name);
        if f.len() < 3 {
            return true;
        }
        if self.names.contains(&f) {
            return true;
        }
        // A lead names a program (`superhumanwebui`): its folder may carry
        // the whole name or just the start of it (`Superhuman`).
        self.leads.iter().any(|l| f.starts_with(l.as_str()) || (f.len() >= 6 && l.starts_with(&f)))
            || self.names.iter().any(|t| t.len() >= 5 && (f.starts_with(t.as_str()) || (f.len() >= 4 && t.starts_with(&f))))
    }
}

// ---------------------------------------------------------------- places

/// (folder, holds programs) for the folder scan. Program Files folders
/// with no program files left inside can be rated Safe; data folders cannot.
fn roots() -> Vec<(String, bool)> {
    let mut out = Vec::new();
    for v in ["ProgramFiles", "ProgramFiles(x86)", "ProgramW6432"] {
        if let Some(p) = shell::env(v) {
            out.push((p, true));
        }
    }
    for v in ["ProgramData", "APPDATA", "LOCALAPPDATA"] {
        if let Some(p) = shell::env(v) {
            out.push((p, false));
        }
    }
    if let Some(l) = shell::env("LOCALAPPDATA") {
        out.push((format!(r"{l}\Programs"), true));
    }
    if let Some(u) = shell::env("USERPROFILE") {
        out.push((format!(r"{u}\AppData\LocalLow"), false));
    }
    let mut seen = HashSet::new();
    out.retain(|(p, _)| seen.insert(p.to_lowercase()) && Path::new(p).is_dir());
    out
}

fn subdirs(dir: &str) -> Vec<(String, PathBuf)> {
    let Ok(rd) = std::fs::read_dir(dir) else { return Vec::new() };
    rd.flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir() && !t.is_symlink()))
        .map(|e| (e.file_name().to_string_lossy().into_owned(), e.path()))
        .collect()
}

/// (has any file, has program code) inside a folder, stopping early.
fn contents(dir: &Path) -> (bool, bool) {
    let mut any = false;
    let mut stack = vec![dir.to_path_buf()];
    let mut seen = 0;
    while let Some(d) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else { return (true, true) }; // unreadable: assume the worst
        for e in rd.flatten() {
            seen += 1;
            if seen > 20_000 {
                return (true, true);
            }
            let Ok(t) = e.file_type() else { continue };
            if t.is_dir() && !t.is_symlink() {
                stack.push(e.path());
            } else {
                any = true;
                let x = e.path().extension().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default();
                if matches!(x.as_str(), "exe" | "dll" | "sys" | "msi" | "com" | "scr" | "ocx" | "cpl") {
                    return (true, true);
                }
            }
        }
    }
    (any, false)
}

fn recently_changed(p: &Path, days: u64) -> bool {
    std::fs::metadata(p)
        .and_then(|m| m.modified())
        .is_ok_and(|t| SystemTime::now().duration_since(t).unwrap_or_default() < Duration::from_secs(days * 86_400))
}

/// Something wrote a file in here (a few levels deep) within the last day:
/// a running program or service is using it, so it is not left over.
fn in_use(p: &Path) -> bool {
    let day = Duration::from_secs(86_400);
    let fresh = |m: &std::fs::Metadata| m.modified().is_ok_and(|t| SystemTime::now().duration_since(t).unwrap_or_default() < day);
    let mut stack = vec![(p.to_path_buf(), 0)];
    let mut seen = 0;
    while let Some((dir, depth)) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            seen += 1;
            if seen > 4000 {
                return false;
            }
            let Ok(ft) = e.file_type() else { continue };
            if ft.is_symlink() {
                continue;
            }
            if ft.is_dir() {
                if depth < 3 {
                    stack.push((e.path(), depth + 1));
                }
            } else if e.metadata().is_ok_and(|m| fresh(&m)) {
                return true;
            }
        }
    }
    false
}

fn folder_item(path: &Path, label: String, rating: Rating, reason: &str) -> Leftover {
    Leftover {
        what: What::Folder,
        path: path.to_string_lossy().into_owned(),
        value: None,
        paths: Vec::new(),
        label,
        reason: reason.into(),
        rating,
        size: folder_size(path),
    }
}

fn key_item(what: What, path: String, label: String, rating: Rating, reason: &str) -> Leftover {
    Leftover { what, path, value: None, paths: Vec::new(), label, reason: reason.into(), rating, size: 0 }
}

fn simple(what: What, path: String, value: Option<String>, label: String, rating: Rating, reason: String) -> Leftover {
    Leftover { what, path, value, paths: Vec::new(), label, reason, rating, size: 0 }
}

const REG_ROOTS: [&str; 3] = [r"HKCU\Software", r"HKLM\SOFTWARE", r"HKLM\SOFTWARE\WOW6432Node"];
const RUN_KEYS: [&str; 3] = [
    r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run",
    r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Run",
    r"HKLM\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Run",
];

fn reg_subkeys(path: &str) -> Vec<String> {
    reg::open_path(path, KEY_READ).map(|k| k.subkeys().into_iter().map(|(n, _)| n).collect()).unwrap_or_default()
}

fn stem(p: &str) -> String {
    Path::new(p).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
}

// ---------------------------------------------------------------- the full scan

/// The compare scan over the whole PC. `programs` is the installed list.
pub fn scan_all(programs: &[Program], registry: bool) -> Vec<Leftover> {
    let owners = Owners::build(programs, None);
    let mut out = Vec::new();
    folders(&owners, &mut out);
    out.extend(broken_shortcuts());
    out.extend(orphan_uninstall_entries(programs));
    out.extend(broken_startup());
    out.extend(broken_app_paths());
    out.extend(steam_leftovers());
    if registry {
        registry_keys(&owners, &mut out);
    }
    out.extend(temp_groups());
    let mut seen = HashSet::new();
    out.retain(|l| seen.insert(l.id().to_lowercase()));
    out.sort_by(|a, b| a.rating.cmp(&b.rating).then(b.size.cmp(&a.size)).then(a.label.to_lowercase().cmp(&b.label.to_lowercase())));
    out
}

fn folders(owners: &Owners, out: &mut Vec<Leftover>) {
    for (root, program_files) in roots() {
        let root_name = Path::new(&root).file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        for (name, path) in subdirs(&root) {
            if protected(&name) {
                continue;
            }
            let p = path.to_string_lossy().into_owned();
            let named = owners.owns_name(&name);
            let used = owners.owns_path(&p);
            if used || named {
                // A vendor's folder (not a program's own): look one level in
                // for products that are gone.
                if !owners.within_owned(&p) && !owners.is_product(&name) && (named || owners.holds_owned(&p)) {
                    for (child, cpath) in subdirs(&p) {
                        if protected(&child) || GENERIC_CHILD.contains(&norm(&child).as_str()) {
                            continue;
                        }
                        if owners.owns_path(&cpath.to_string_lossy()) || owners.owns_name(&child) {
                            continue;
                        }
                        if in_use(&cpath) {
                            continue;
                        }
                        let (any, code) = contents(&cpath);
                        let (rating, reason) = if !any {
                            (Rating::Safe, "Empty folder")
                        } else if code {
                            (Rating::Review, "No installed program uses it; program files are still inside")
                        } else {
                            (Rating::Review, "No installed program uses it")
                        };
                        out.push(folder_item(&cpath, format!(r"{root_name}\{name}\{child}"), rating, reason));
                    }
                }
                continue;
            }
            if in_use(&path) {
                continue;
            }
            let (any, code) = contents(&path);
            let recent = recently_changed(&path, 14);
            let (rating, reason) = if !any {
                (Rating::Safe, "Empty folder; no installed program uses it")
            } else if program_files && !code && !recent {
                (Rating::Safe, "No installed program uses it and no program files are left inside")
            } else if recent {
                (Rating::Review, "No installed program uses it, but it changed in the last two weeks")
            } else {
                (Rating::Review, "No installed program uses it")
            };
            out.push(folder_item(&path, format!(r"{root_name}\{name}"), rating, reason));
        }
    }
}

fn registry_keys(owners: &Owners, out: &mut Vec<Leftover>) {
    for root in REG_ROOTS {
        for name in reg_subkeys(root) {
            if protected(&name) {
                continue;
            }
            let path = format!(r"{root}\{name}");
            if owners.owns_name(&name) {
                if owners.is_product(&name) {
                    continue;
                }
                for child in reg_subkeys(&path) {
                    if protected(&child) || GENERIC_CHILD.contains(&norm(&child).as_str()) || owners.owns_name(&child) {
                        continue;
                    }
                    out.push(key_item(What::Registry, format!(r"{path}\{child}"), format!(r"{path}\{child}"), Rating::Review, "No installed program uses this key"));
                }
                continue;
            }
            out.push(key_item(What::Registry, path.clone(), path, Rating::Review, "No installed program uses this key"));
        }
    }
}

/// Shortcuts whose target file is gone, and Start menu folders that hold
/// nothing else.
pub fn broken_shortcuts() -> Vec<Leftover> {
    let mut out = Vec::new();
    let mut broken: HashSet<String> = HashSet::new();
    let menus = shell::start_menus();
    for dir in menus.iter().chain(shell::desktops().iter()) {
        for lnk in shell::shortcuts_in(dir) {
            let Some((target, _)) = shell::resolve_shortcut(&lnk) else { continue };
            if shell::judgeable(&target) && !Path::new(&target).exists() {
                broken.insert(lnk.to_lowercase());
                let label = stem(&lnk);
                out.push(simple(What::Shortcut, lnk, None, label, Rating::Safe, format!("Points to {target}, which is gone")));
            }
        }
    }
    // Start menu folders with nothing but broken shortcuts (or nothing at all).
    for (mi, menu) in menus.iter().enumerate() {
        let where_ = if mi == 0 { "Start menu" } else { "Start menu (all users)" };
        for (name, path) in subdirs(menu) {
            let n = norm(&name);
            if n == "startup" || n == "administrativetools" || n == "accessibility" || n == "accessories" || n == "maintenance" || protected(&name) {
                continue;
            }
            let mut files = Vec::new();
            let mut stack = vec![path.clone()];
            while let Some(d) = stack.pop() {
                for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
                    if e.file_type().is_ok_and(|t| t.is_dir()) {
                        stack.push(e.path());
                    } else if !e.file_name().eq_ignore_ascii_case("desktop.ini") {
                        files.push(e.path().to_string_lossy().to_lowercase());
                    }
                }
            }
            if files.iter().all(|f| broken.contains(f)) {
                let p = path.to_string_lossy().into_owned();
                out.retain(|l| !inside(&l.path, &p));
                let reason = if files.is_empty() { "Empty Start menu folder" } else { "Start menu folder whose shortcuts all point to missing programs" };
                out.push(simple(What::Folder, p, None, format!(r"{where_}\{name}"), Rating::Safe, reason.into()));
            }
        }
    }
    out
}

/// Uninstall entries for programs that are no longer there.
fn orphan_uninstall_entries(programs: &[Program]) -> Vec<Leftover> {
    let mut out = Vec::new();
    for p in programs {
        let Some(path) = p.reg_path() else { continue };
        let folder_gone = p.location.as_deref().is_none_or(|l| shell::judgeable(l) && !Path::new(l).exists());
        let (dead, rating, reason) = match p.installer {
            Installer::Exe => {
                let exe = p.uninstall.as_deref().and_then(shell::exe_from_command);
                let gone = exe.as_deref().is_some_and(|e| shell::judgeable(e) && !Path::new(e).exists());
                (gone && folder_gone, Rating::Safe, "Its uninstaller and its folder are gone")
            }
            Installer::Msi => (p.kind != Kind::System && p.key.starts_with('{') && folder_gone && !msi_registered(&p.key), Rating::Review, "Windows Installer no longer knows this product"),
            Installer::None => (p.kind != Kind::System && p.location.is_some() && folder_gone, Rating::Safe, "No uninstaller, and its folder is gone"),
            _ => (false, Rating::Review, ""),
        };
        if dead {
            out.push(key_item(What::UninstallEntry, path, p.name.clone(), rating, reason));
        }
    }
    out
}

/// `{AABBCCDD-EEFF-GGHH-IIJJ-KKLLMMNNOOPP}` in Windows Installer's packed form.
pub fn packed_guid(guid: &str) -> Option<String> {
    let g: String = guid.chars().filter(char::is_ascii_hexdigit).collect();
    if g.len() != 32 {
        return None;
    }
    let rev = |s: &str| s.chars().rev().collect::<String>();
    let mut out = rev(&g[0..8]) + &rev(&g[8..12]) + &rev(&g[12..16]);
    for i in (16..32).step_by(2) {
        out.push_str(&rev(&g[i..i + 2]));
    }
    Some(out.to_uppercase())
}

fn msi_registered(key: &str) -> bool {
    let Some(packed) = packed_guid(key) else { return true };
    [
        format!(r"HKLM\SOFTWARE\Classes\Installer\Products\{packed}"),
        format!(r"HKCU\Software\Microsoft\Installer\Products\{packed}"),
        format!(r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Installer\UserData\S-1-5-18\Products\{packed}"),
    ]
    .iter()
    .any(|p| reg::exists(p))
}

/// Run-key entries that start a file that is gone.
fn broken_startup() -> Vec<Leftover> {
    let mut out = Vec::new();
    for key in RUN_KEYS {
        let Some(k) = reg::open_path(key, KEY_READ) else { continue };
        for (name, kind, data) in k.values() {
            let Some(cmd) = reg::decode_string(kind, &data) else { continue };
            let Some(exe) = shell::exe_from_command(&cmd) else { continue };
            if shell::judgeable(&exe) && !Path::new(&exe).exists() {
                out.push(simple(What::Value, key.into(), Some(name.clone()), name, Rating::Safe, format!("Starts {exe} at sign-in, which is gone")));
            }
        }
    }
    out
}

/// `App Paths` registrations of executables that are gone.
fn broken_app_paths() -> Vec<Leftover> {
    let mut out = Vec::new();
    for base in [
        r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths",
        r"HKLM\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\App Paths",
        r"HKCU\Software\Microsoft\Windows\CurrentVersion\App Paths",
    ] {
        for name in reg_subkeys(base) {
            let path = format!(r"{base}\{name}");
            let Some(target) = reg::open_path(&path, KEY_READ).and_then(|k| k.string("")) else { continue };
            let target = target.trim_matches('"').to_owned();
            if shell::judgeable(&target) && !Path::new(&target).exists() {
                out.push(key_item(What::Registry, path, format!("App path: {name}"), Rating::Safe, &format!("Registers {target}, which is gone")));
            }
        }
    }
    out
}

/// Steam library folders and caches of games Steam no longer has installed.
fn steam_leftovers() -> Vec<Leftover> {
    let apps = games::steam_apps();
    let dirs: HashSet<String> = apps.iter().map(|a| a.dir.to_string_lossy().to_lowercase()).collect();
    let ids: HashSet<&str> = apps.iter().map(|a| a.id.as_str()).collect();
    let mut out = Vec::new();
    for lib in games::steam_libraries() {
        let sa = lib.join("steamapps");
        for (name, path) in subdirs(&sa.join("common").to_string_lossy()) {
            if !dirs.contains(&path.to_string_lossy().to_lowercase()) {
                out.push(folder_item(&path, format!(r"Steam\{name}"), Rating::Review, "Steam no longer lists this game; saves or mods may be inside"));
            }
        }
        for (sub, label, rating) in [("shadercache", "shader cache", Rating::Safe), (r"workshop\content", "workshop items", Rating::Review)] {
            for (id, path) in subdirs(&sa.join(sub).to_string_lossy()) {
                if id.chars().all(|c| c.is_ascii_digit()) && !ids.contains(id.as_str()) {
                    out.push(folder_item(&path, format!("Steam {label} of app {id}"), rating, "The game is no longer installed"));
                }
            }
        }
    }
    out
}

/// Temporary files and crash reports older than a day, one item per kind.
pub fn temp_groups() -> Vec<Leftover> {
    let day = Duration::from_secs(86_400);
    let local = shell::env("LOCALAPPDATA").unwrap_or_default();
    let pd = shell::env("ProgramData").unwrap_or_default();
    let windir = shell::env("SystemRoot").unwrap_or_default();
    let mut groups: Vec<(&str, Vec<String>)> = Vec::new();
    if let Some(t) = shell::env("TEMP") {
        groups.push(("Temporary files", vec![t]));
    }
    groups.push(("Windows temporary files", vec![format!(r"{windir}\Temp")]));
    groups.push(("Crash dumps", vec![format!(r"{local}\CrashDumps")]));
    groups.push((
        "Windows error reports",
        vec![
            format!(r"{pd}\Microsoft\Windows\WER\ReportArchive"),
            format!(r"{pd}\Microsoft\Windows\WER\ReportQueue"),
            format!(r"{local}\Microsoft\Windows\WER\ReportArchive"),
            format!(r"{local}\Microsoft\Windows\WER\ReportQueue"),
        ],
    ));
    let mut out = Vec::new();
    for (label, dirs) in groups {
        let mut paths = Vec::new();
        let mut size = 0;
        for d in &dirs {
            let Ok(rd) = std::fs::read_dir(d) else { continue };
            for e in rd.flatten() {
                let Ok(md) = e.metadata() else { continue };
                let old = md.modified().ok().and_then(|t| SystemTime::now().duration_since(t).ok()).is_some_and(|a| a > day);
                if !old || md.file_type().is_symlink() {
                    continue;
                }
                size += if md.is_dir() { folder_size(&e.path()) } else { md.len() };
                paths.push(e.path().to_string_lossy().into_owned());
            }
        }
        if !paths.is_empty() {
            out.push(Leftover {
                what: What::Temp,
                path: dirs[0].clone(),
                value: None,
                reason: format!("{} items older than a day", paths.len()),
                paths,
                label: label.into(),
                rating: Rating::Safe,
                size,
            });
        }
    }
    out
}

// ---------------------------------------------------------------- one program

/// What one program left behind (after its uninstaller ran), or everything
/// it has (for Force remove, while it is still installed). `programs` is the
/// installed list; `p` is skipped in it.
pub fn scan_for(p: &Program, programs: &[Program]) -> Vec<Leftover> {
    let others = Owners::build(programs, Some(&p.id));
    let mut mine = HashSet::new();
    tokens(&p.name, &mut mine);
    let words: HashSet<String> = p.name.split(|c: char| !c.is_alphanumeric()).map(str::to_lowercase).filter(|w| w.len() >= 4).collect();
    let full: String = p.name.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.chars().any(|c| c.is_ascii_digit())).map(str::to_lowercase).collect();
    let mut publisher = HashSet::new();
    tokens(&p.publisher, &mut publisher);
    let led = lead(&p.name);
    let is_mine = |name: &str| {
        let f = norm(name);
        f.len() >= 3 && (mine.contains(&f) || f == led || (full.len() >= 5 && f.starts_with(&full)))
    };
    // Its one distinctive word, when it has only one: "grammarly" for
    // "Grammarly for Windows".
    let distinct: Vec<&String> = words.iter().filter(|w| w.len() >= 5 && !STOP.contains(&w.as_str()) && !w.chars().any(|c| c.is_ascii_digit())).collect();
    let exact = |name: &str| {
        let f = norm(name);
        f == full || f == led || f == norm(&p.name) || (distinct.len() == 1 && f == *distinct[0])
    };
    // Words of its name the publisher's name does not contain: "edge" for
    // "Microsoft Edge", which matches `Microsoft\Edge` under the publisher.
    let own_words: HashSet<String> = words.iter().filter(|w| !norm(&p.publisher).contains(w.as_str()) && !GENERIC_CHILD.contains(&w.as_str())).cloned().collect();
    let child_mine = |name: &str| is_mine(name) || own_words.contains(&norm(name));
    let is_publisher = |name: &str| {
        let f = norm(name);
        f.len() >= 4 && publisher.contains(&f)
    };
    let mut out = Vec::new();

    // Its own folder (the parent too when the folder is only `Application`/`bin`).
    let mut app_dir: Option<PathBuf> = None;
    if let Some(loc) = p.location.as_deref().filter(|l| shell::judgeable(l)) {
        let mut d = PathBuf::from(loc);
        let leaf = d.file_name().map(|s| norm(&s.to_string_lossy())).unwrap_or_default();
        if matches!(leaf.as_str(), "application" | "bin" | "app" | "program" | "x64" | "x86")
            && let Some(par) = d.parent()
            && par.file_name().is_some_and(|n| {
                let n = norm(&n.to_string_lossy());
                is_mine(&n) || words.contains(&n)
            })
        {
            d = par.to_path_buf();
        }
        let ds = d.to_string_lossy().to_lowercase();
        let windir = shell::env("SystemRoot").unwrap_or_default().to_lowercase();
        let too_wide = roots().iter().any(|(r, _)| r.to_lowercase() == ds) || ds.starts_with(&windir) || ds.len() <= 3;
        if d.is_dir() && !too_wide && !others.paths.iter().any(|o| inside(o, &ds)) {
            out.push(folder_item(&d, d.to_string_lossy().into_owned(), Rating::Safe, "The program's own folder"));
            app_dir = Some(d);
        }
    }
    let app = app_dir.as_ref().map(|d| d.to_string_lossy().into_owned());
    let in_app = |path: &str| app.as_deref().is_some_and(|d| inside(path, d));

    // Folders named after it, directly or under its publisher's folder.
    for (root, _) in roots() {
        for (name, path) in subdirs(&root) {
            let ps = path.to_string_lossy().into_owned();
            if in_app(&ps) || others.owns_path(&ps) && !is_publisher(&name) {
                continue;
            }
            if is_mine(&name) && !others.owns_name(&name) && !protected(&name) && (exact(&name) || !is_publisher(&name)) {
                let rating = if exact(&name) { Rating::Safe } else { Rating::Review };
                out.push(folder_item(&path, ps, rating, "Named after the program"));
            } else if is_publisher(&name) || (protected(&name) && norm(&name) == "microsoft" && publisher.contains("microsoft")) {
                let kids = subdirs(&ps);
                let matched: Vec<_> = kids
                    .iter()
                    .filter(|(c, cp)| child_mine(c) && !others.owns_name(c) && !others.owns_path(&cp.to_string_lossy()) && !in_app(&cp.to_string_lossy()))
                    .collect();
                if matched.is_empty() {
                    continue;
                }
                let has_files = std::fs::read_dir(&path).into_iter().flatten().flatten().any(|e| e.file_type().is_ok_and(|t| t.is_file()));
                if matched.len() == kids.len() && !has_files && !others.owns_name(&name) && !others.owns_path(&ps) && !protected(&name) {
                    out.push(folder_item(&path, ps, Rating::Safe, "The publisher's folder, holding only this program"));
                } else {
                    for (c, cp) in matched {
                        let rating = if exact(c) { Rating::Safe } else { Rating::Review };
                        out.push(folder_item(cp, cp.to_string_lossy().into_owned(), rating, "Named after the program, in its publisher's folder"));
                    }
                }
            }
        }
    }

    // Registry keys named after it, directly or under its publisher's key.
    for root in REG_ROOTS {
        for name in reg_subkeys(root) {
            let path = format!(r"{root}\{name}");
            if is_mine(&name) && !others.owns_name(&name) && !protected(&name) && (exact(&name) || !is_publisher(&name)) {
                let rating = if exact(&name) { Rating::Safe } else { Rating::Review };
                out.push(key_item(What::Registry, path.clone(), path, rating, "Named after the program"));
            } else if is_publisher(&name) || (norm(&name) == "microsoft" && publisher.contains("microsoft")) {
                let kids = reg_subkeys(&path);
                let matched: Vec<_> = kids.iter().filter(|c| child_mine(c) && !others.owns_name(c)).collect();
                if matched.is_empty() {
                    continue;
                }
                if matched.len() == kids.len() && !others.owns_name(&name) && !protected(&name) {
                    out.push(key_item(What::Registry, path.clone(), path, Rating::Safe, "The publisher's key, holding only this program"));
                } else {
                    for c in matched {
                        let cp = format!(r"{path}\{c}");
                        let rating = if exact(c) { Rating::Safe } else { Rating::Review };
                        out.push(key_item(What::Registry, cp.clone(), cp, rating, "Named after the program, under its publisher's key"));
                    }
                }
            }
        }
    }

    // Its Uninstall entry, when still there, and launcher records.
    if let Some(rp) = p.reg_path().filter(|r| reg::exists(r)) {
        out.push(key_item(What::UninstallEntry, rp, format!("{} (uninstall entry)", p.name), Rating::Safe, "Its entry in Installed apps"));
    }
    for f in &p.extra_files {
        if Path::new(f).exists() {
            out.push(simple(What::File, f.clone(), None, f.clone(), Rating::Safe, "The launcher's record of it".into()));
        }
    }

    // Shortcuts into its folder, or to missing files and named after it.
    for dir in shell::start_menus().iter().chain(shell::desktops().iter()) {
        for lnk in shell::shortcuts_in(dir) {
            let Some((target, _)) = shell::resolve_shortcut(&lnk) else { continue };
            let s = stem(&lnk);
            let into = in_app(&target) || p.location.as_deref().is_some_and(|l| inside(&target, l));
            let dead_named = shell::judgeable(&target) && !Path::new(&target).exists() && is_mine(&s);
            if into || dead_named {
                out.push(simple(What::Shortcut, lnk, None, s, Rating::Safe, "Shortcut to the program".into()));
            }
        }
    }
    // Start menu folders named after it.
    for menu in shell::start_menus() {
        for (name, path) in subdirs(&menu) {
            if is_mine(&name) && !others.owns_name(&name) && !protected(&name) && (exact(&name) || !is_publisher(&name)) {
                let ps = path.to_string_lossy().into_owned();
                out.retain(|l| !(l.what == What::Shortcut && inside(&l.path, &ps)));
                out.push(folder_item(&path, format!(r"Start menu\{name}"), Rating::Safe, "The program's Start menu folder"));
            }
        }
    }

    // Startup entries and services that run from its folder.
    if let Some(dir) = app.clone().or_else(|| p.location.clone().filter(|l| shell::judgeable(l))) {
        for key in RUN_KEYS {
            let Some(k) = reg::open_path(key, KEY_READ) else { continue };
            for (name, kind, data) in k.values() {
                if let Some(exe) = reg::decode_string(kind, &data).and_then(|c| shell::exe_from_command(&c))
                    && inside(&exe, &dir)
                {
                    out.push(simple(What::Value, key.into(), Some(name.clone()), name, Rating::Safe, "Starts the program at sign-in".into()));
                }
            }
        }
        for s in system::services() {
            if s.image.as_deref().is_some_and(|i| inside(i, &dir)) {
                let label = if s.display.is_empty() || s.display.starts_with('@') { s.name.clone() } else { s.display.clone() };
                out.push(simple(
                    What::Service,
                    format!(r"HKLM\SYSTEM\CurrentControlSet\Services\{}", s.name),
                    None,
                    label,
                    Rating::Review,
                    "A service that runs from the program's folder".into(),
                ));
            }
        }
    }

    // A folder or key inside another listed one goes with it.
    let dirs: Vec<String> = out.iter().filter(|l| l.what == What::Folder).map(|l| l.path.to_lowercase()).collect();
    out.retain(|l| !matches!(l.what, What::Folder | What::File | What::Shortcut) || !dirs.iter().any(|d| *d != l.path.to_lowercase() && inside(&l.path, d)));
    let keys: Vec<String> = out.iter().filter(|l| l.what == What::Registry).map(|l| l.path.to_lowercase()).collect();
    out.retain(|l| l.what != What::Registry || !keys.iter().any(|k| *k != l.path.to_lowercase() && inside(&l.path, k)));
    let mut seen = HashSet::new();
    out.retain(|l| seen.insert(l.id().to_lowercase()));
    out.sort_by(|a, b| a.rating.cmp(&b.rating).then(b.size.cmp(&a.size)));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packed() {
        assert_eq!(packed_guid("{12345678-ABCD-EF01-2345-6789ABCDEF01}").as_deref(), Some("87654321DCBA10FE32547698BADCFE10"));
    }

    #[test]
    fn names() {
        let mut t = HashSet::new();
        tokens("Brave Software Inc", &mut t);
        assert!(t.contains("brave") && t.contains("bravesoftware"));
        assert!(!t.contains("inc"));
        assert!(protected("Microsoft Office") && protected("WindowsApps") && protected(".config"));
        assert!(!protected("Blockbench"));
    }

    #[test]
    fn owners_match_vendor_folders() {
        let o = Owners { names: ["brave".to_string(), "google".into()].into_iter().collect(), products: HashSet::new(), leads: HashSet::new(), paths: vec![] };
        assert!(o.owns_name("BraveSoftware"));
        assert!(o.owns_name("Google"));
        assert!(!o.owns_name("Blockbench"));
    }
}

/// A real scan of this PC, printed. `cargo test -p purge-core -- --ignored --nocapture scan_this_pc`
#[cfg(test)]
#[test]
#[ignore]
fn scan_this_pc() {
    let t = std::time::Instant::now();
    let programs = crate::programs::list();
    let items = scan_all(&programs, true);
    for l in &items {
        println!("{:?}\t{:?}\t{}\t{}\t{}", l.rating, l.what, crate::programs::folder_size(Path::new("")) + l.size, l.label, l.reason);
    }
    println!("{} items in {:?}", items.len(), t.elapsed());
}

/// What `scan_for` finds for installed programs named in PURGE_SCAN (comma-separated). Read-only.
#[cfg(test)]
#[test]
#[ignore]
fn scan_for_named() {
    let programs = crate::programs::list();
    for want in std::env::var("PURGE_SCAN").unwrap_or_default().split(',') {
        let Some(p) = programs.iter().find(|p| p.name.eq_ignore_ascii_case(want)).or_else(|| programs.iter().find(|p| p.name.to_lowercase().starts_with(&want.to_lowercase()))) else { continue };
        let t = std::time::Instant::now();
        let items = scan_for(p, &programs);
        println!("== {} ({} items, {:?})", p.name, items.len(), t.elapsed());
        for l in &items {
            println!("  {:?}\t{:?}\t{}\t{}{}\t{}", l.rating, l.what, l.size, l.path, l.value.as_deref().map(|v| format!(" [{v}]")).unwrap_or_default(), l.reason);
        }
    }
}

#[cfg(test)]
mod owners_here {
    /// Which of the names in PURGE_NAMES the owners index of this PC claims.
    #[test]
    #[ignore = "reads this PC"]
    fn owners_here() {
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
        }
        let mut programs = crate::programs::list();
        programs.extend(crate::store::list());
        let o = super::Owners::build(&programs, None);
        for n in std::env::var("PURGE_NAMES").unwrap_or_default().split(',') {
            println!("{n}: name {} product {}", o.owns_name(n), o.is_product(n));
        }
    }
}

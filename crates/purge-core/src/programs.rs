//! Installed programs, read from the three Uninstall keys Windows' own
//! "Installed apps" page uses: 64-bit and 32-bit machine-wide, and per-user.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use windows::Win32::Foundation::FILETIME;
use windows::Win32::System::Registry::{HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY};

use crate::reg;

const UNINSTALL: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Hive {
    Machine64,
    Machine32,
    User,
    /// Found in a game launcher's own records, not in the Uninstall keys.
    Launcher,
    /// A Microsoft Store (MSIX/AppX) package.
    Store,
}

impl Hive {
    pub fn label(self) -> &'static str {
        match self {
            Hive::Machine64 => "64-bit",
            Hive::Machine32 => "32-bit",
            Hive::User => "This user",
            Hive::Launcher => "Launcher",
            Hive::Store => "Store",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Program,
    Game,
    /// Hidden by Windows (`SystemComponent`): runtimes, drivers, parts of suites.
    System,
    /// Microsoft Store and built-in Windows apps.
    Store,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Installer {
    Msi,
    Steam,
    /// Epic Games: the launcher has no uninstall command; Purge removes the
    /// game folder and the launcher's manifest, into quarantine.
    Epic,
    /// A Store package, removed through Windows' PackageManager.
    Store,
    Exe,
    None,
}

impl Installer {
    pub fn label(self) -> &'static str {
        match self {
            Installer::Msi => "Windows Installer (MSI)",
            Installer::Steam => "Steam",
            Installer::Epic => "Epic Games (Purge removes it)",
            Installer::Store => "Windows app package",
            Installer::Exe => "Program's own uninstaller",
            Installer::None => "No uninstaller registered",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Program {
    /// Unique across hives: `<hive>\<key name>`.
    pub id: String,
    pub key: String,
    pub hive: Hive,
    pub name: String,
    pub version: String,
    pub publisher: String,
    /// (year, month, day)
    pub installed: Option<(u16, u8, u8)>,
    /// Bytes; from `EstimatedSize`, or measured later when that is missing.
    pub size: u64,
    pub location: Option<String>,
    pub uninstall: Option<String>,
    pub quiet_uninstall: Option<String>,
    /// (file, index) for the list icon.
    pub icon: Option<(String, i32)>,
    pub installer: Installer,
    pub kind: Kind,
    /// Files that belong to the program outside its folder (an Epic manifest).
    pub extra_files: Vec<String>,
    /// A Store app that ships with Windows.
    pub builtin: bool,
}

impl Program {
    /// The full registry path of its Uninstall entry, in Purge's `HKCU\…` form.
    pub fn reg_path(&self) -> Option<String> {
        let base = match self.hive {
            Hive::Machine64 => r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
            Hive::Machine32 => r"HKLM\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall",
            Hive::User => r"HKCU\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
            Hive::Launcher | Hive::Store => return None,
        };
        Some(format!("{base}\\{}", self.key))
    }
}

fn roots() -> [(HKEY, u32, Hive); 3] {
    [
        (HKEY_LOCAL_MACHINE, KEY_WOW64_64KEY.0, Hive::Machine64),
        (HKEY_LOCAL_MACHINE, KEY_WOW64_32KEY.0, Hive::Machine32),
        (HKEY_CURRENT_USER, 0, Hive::User),
    ]
}

/// Every installed program, updates and nameless entries left out.
pub fn list() -> Vec<Program> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let apps = app_paths();
    for (root, view, hive) in roots() {
        let access = windows::Win32::System::Registry::REG_SAM_FLAGS(KEY_READ.0 | view);
        let Some(base) = reg::open(root, UNINSTALL, access) else { continue };
        for (name, written) in base.subkeys() {
            let Some(k) = base.open(&name, access) else { continue };
            if let Some(p) = read(&k, &name, hive, written, &apps)
                && seen.insert((p.name.to_lowercase(), p.version.clone()))
            {
                out.push(p);
            }
        }
    }
    // Games the launchers know about that have no Uninstall entry.
    let keys: HashSet<String> = out.iter().map(|p| p.key.to_lowercase()).collect();
    let names: HashSet<String> = out.iter().map(|p| p.name.to_lowercase()).collect();
    for g in crate::games::steam_extra(&keys).into_iter().chain(crate::games::epic_games()) {
        if !names.contains(&g.name.to_lowercase()) {
            out.push(g);
        }
    }
    out
}

fn read(k: &reg::Key, key: &str, hive: Hive, written: FILETIME, apps: &HashMap<String, String>) -> Option<Program> {
    let name = k.string("DisplayName")?;
    // Windows Update entries and the parts of a suite that point to a parent.
    if k.string("ParentKeyName").is_some() {
        return None;
    }
    if let Some(t) = k.string("ReleaseType")
        && matches!(t.to_lowercase().as_str(), "update" | "hotfix" | "security update" | "service pack")
    {
        return None;
    }
    let uninstall = k.string("UninstallString");
    let quiet_uninstall = k.string("QuietUninstallString");
    let location = k.string("InstallLocation").map(|s| s.trim_matches('"').trim_end_matches('\\').to_owned());
    let msi = k.dword("WindowsInstaller") == Some(1) || uninstall.as_deref().is_some_and(|u| u.to_lowercase().contains("msiexec"));
    let steam = uninstall.as_deref().is_some_and(|u| u.contains("steam://uninstall")) || key.starts_with("Steam App ");
    let installer = match (&uninstall, msi, steam) {
        (_, _, true) => Installer::Steam,
        (_, true, _) => Installer::Msi,
        (Some(_), ..) => Installer::Exe,
        (None, ..) => Installer::None,
    };
    let game = steam
        || location.as_deref().is_some_and(|l| {
            let l = l.to_lowercase();
            l.contains(r"\steamapps\common\") || l.contains(r"\epic games\") || l.contains(r"\gog galaxy\games\") || l.contains(r"\xboxgames\")
        });
    let steam_tool = key.strip_prefix("Steam App ").is_some_and(crate::games::is_steam_tool);
    let kind = if k.dword("SystemComponent") == Some(1) || steam_tool {
        Kind::System
    } else if game {
        Kind::Game
    } else {
        Kind::Program
    };
    let icon = k
        .string("DisplayIcon")
        .map(|s| parse_icon(&s))
        .filter(|(f, _)| Path::new(f).exists())
        // MSI products keep their icon in Windows' installer cache.
        .or_else(|| msi_cached_icon(key))
        // Otherwise the program's own .exe, matched by name, in its folder.
        .or_else(|| exe_in(location.as_deref()?, &name).map(|e| (e, 0)))
        // Last: the uninstaller, which often carries the program's icon.
        .or_else(|| {
            if msi || steam {
                return None;
            }
            Some((command_exe(uninstall.as_deref()?)?, 0))
        });
    let location = location.filter(|l| !l.is_empty()).or_else(|| infer_location(icon.as_ref().map(|(f, _)| f.as_str()), &name, apps));
    let installed = k.string("InstallDate").and_then(|d| parse_date(&d)).or_else(|| filetime_date(written));
    Some(Program {
        id: format!("{}\\{key}", hive.label()),
        key: key.to_owned(),
        hive,
        name,
        version: k.string("DisplayVersion").unwrap_or_default(),
        publisher: k.string("Publisher").unwrap_or_default(),
        installed,
        size: k.dword("EstimatedSize").map_or(0, |kb| kb as u64 * 1024),
        location,
        uninstall,
        quiet_uninstall,
        icon,
        installer,
        kind,
        extra_files: Vec::new(),
        builtin: false,
    })
}

/// `C:\Windows\Installer\{GUID}\*.ico|exe` for an MSI product key.
fn msi_cached_icon(key: &str) -> Option<(String, i32)> {
    if !(key.len() == 38 && key.starts_with('{')) {
        return None;
    }
    let windir = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into());
    let dir = Path::new(&windir).join("Installer").join(key);
    let mut files: Vec<_> = std::fs::read_dir(dir).ok()?.flatten().map(|e| e.path()).collect();
    files.sort();
    files
        .into_iter()
        .find(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("ico") || x.eq_ignore_ascii_case("exe")))
        .map(|p| (p.to_string_lossy().into_owned(), 0))
}

/// An .exe directly in `dir` (or its `bin`/`Application` folder) whose name
/// appears in the program's name: `node.exe` for "Node.js".
fn exe_in(dir: &str, name: &str) -> Option<String> {
    // "Java(TM) SE" → "java tm se": punctuation splits words.
    let lname: String = name.to_lowercase().chars().map(|c| if c.is_alphanumeric() { c } else { ' ' }).collect();
    for sub in ["", "bin", "Application"] {
        let Ok(rd) = std::fs::read_dir(Path::new(dir).join(sub)) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            if !p.extension().is_some_and(|x| x.eq_ignore_ascii_case("exe")) {
                continue;
            }
            let stem = p.file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
            if stem.len() >= 3 && !stem.starts_with("unins") && lname.split_whitespace().any(|w| w == stem || (w.len() >= 4 && stem.starts_with(w))) {
                return Some(p.to_string_lossy().into_owned());
            }
        }
    }
    None
}

/// `"C:\x\app.exe",2` → ("C:\x\app.exe", 2)
fn parse_icon(s: &str) -> (String, i32) {
    let s = s.trim();
    if let Some(rest) = s.strip_prefix('"')
        && let Some(end) = rest.find('"')
    {
        let idx = rest[end + 1..].trim_start_matches(',').trim().parse().unwrap_or(0);
        return (rest[..end].to_owned(), idx);
    }
    match s.rsplit_once(',') {
        Some((path, idx)) if idx.trim().parse::<i32>().is_ok() => (path.trim().to_owned(), idx.trim().parse().unwrap_or(0)),
        _ => (s.to_owned(), 0),
    }
}

/// The executable at the start of a command line.
pub fn command_exe(cmd: &str) -> Option<String> {
    let cmd = cmd.trim();
    if let Some(rest) = cmd.strip_prefix('"') {
        return rest.find('"').map(|e| rest[..e].to_owned());
    }
    let lower = cmd.to_lowercase();
    match lower.find(".exe") {
        Some(i) => Some(cmd[..i + 4].to_owned()),
        None => cmd.split_whitespace().next().map(str::to_owned),
    }
}

fn parse_date(d: &str) -> Option<(u16, u8, u8)> {
    let d: String = d.chars().filter(char::is_ascii_digit).collect();
    if d.len() != 8 {
        return None;
    }
    let (y, m, day) = (d[..4].parse().ok()?, d[4..6].parse().ok()?, d[6..8].parse().ok()?);
    ((1990..=2100).contains(&y) && (1..=12).contains(&m) && (1..=31).contains(&day)).then_some((y, m, day))
}

fn filetime_date(t: FILETIME) -> Option<(u16, u8, u8)> {
    let ticks = ((t.dwHighDateTime as u64) << 32) | t.dwLowDateTime as u64;
    if ticks == 0 {
        return None;
    }
    // 100 ns ticks since 1601 → days since 1970, then a civil date.
    Some(civil((ticks / 10_000_000 / 86_400) as i64 - 134_774))
}

/// (year, month, day) of a day counted from 1970-01-01.
pub fn civil(days: i64) -> (u16, u8, u8) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u8;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u8;
    let y = (yoe + era * 400 + if m <= 2 { 1 } else { 0 }) as u16;
    (y, m, d)
}


/// Executables registered under `App Paths`, by lower-case file stem.
fn app_paths() -> HashMap<String, String> {
    let mut out = HashMap::new();
    for base in [r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths", r"HKCU\Software\Microsoft\Windows\CurrentVersion\App Paths"] {
        let Some(k) = reg::open_path(base, KEY_READ) else { continue };
        for (name, _) in k.subkeys() {
            if let Some(exe) = k.open(&name, KEY_READ).and_then(|s| s.string("")).map(|s| s.trim_matches('"').to_owned())
                && Path::new(&exe).is_file()
            {
                let stem = Path::new(&name).file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
                out.insert(stem, exe);
            }
        }
    }
    out
}

/// A folder for an entry that records none: its icon's folder when the icon
/// is the program's own executable, else the folder of an `App Paths`
/// executable named after one of its words ("chrome" for Google Chrome).
fn infer_location(icon: Option<&str>, name: &str, apps: &HashMap<String, String>) -> Option<String> {
    let windir = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into()).to_lowercase();
    let usable = |p: &str| {
        let l = p.to_lowercase();
        !l.starts_with(&windir) && !l.contains(r"\package cache\") && !l.contains(r"\installer\") && !l.contains(r"\temp\")
    };
    if let Some(i) = icon
        && i.to_lowercase().ends_with(".exe")
        && usable(i)
    {
        return Path::new(i).parent().map(|d| d.to_string_lossy().into_owned());
    }
    let words: Vec<String> = name.split(|c: char| !c.is_alphanumeric()).filter(|w| w.len() >= 4).map(str::to_lowercase).collect();
    words.iter().rev().find_map(|w| apps.get(w)).filter(|e| usable(e)).and_then(|e| Path::new(e).parent().map(|d| d.to_string_lossy().into_owned()))
}

/// Size of a folder, following no links. Used when a program reports none.
pub fn folder_size(path: &Path) -> u64 {
    let mut total = 0;
    let mut stack = vec![path.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            let Ok(ft) = e.file_type() else { continue };
            if ft.is_symlink() {
                continue;
            }
            if ft.is_dir() {
                stack.push(e.path());
            } else if let Ok(md) = e.metadata() {
                total += md.len();
            }
        }
    }
    total
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icons() {
        assert_eq!(parse_icon(r#""C:\a b\x.exe",2"#), (r"C:\a b\x.exe".into(), 2));
        assert_eq!(parse_icon(r"C:\x.exe,-101"), (r"C:\x.exe".into(), -101));
        assert_eq!(parse_icon(r"C:\x.ico"), (r"C:\x.ico".into(), 0));
    }

    #[test]
    fn exes() {
        assert_eq!(command_exe(r#""C:\a b\unins000.exe" /SILENT"#).as_deref(), Some(r"C:\a b\unins000.exe"));
        assert_eq!(command_exe(r"C:\Program Files\Git\unins000.exe /x").as_deref(), Some(r"C:\Program Files\Git\unins000.exe"));
    }

    #[test]
    fn dates() {
        assert_eq!(parse_date("20261216"), Some((2026, 12, 16)));
        assert_eq!(parse_date("bad"), None);
        // 2025-12-18 00:00 UTC is day 20,440 since 1970.
        let ticks: u64 = (20_440 + 134_774) * 86_400 * 10_000_000;
        let t = FILETIME { dwLowDateTime: ticks as u32, dwHighDateTime: (ticks >> 32) as u32 };
        assert_eq!(filetime_date(t), Some((2025, 12, 18)));
    }

    #[test]
    fn lists_something() {
        let l = list();
        assert!(!l.is_empty());
        assert!(l.iter().all(|p| !p.name.is_empty()));
    }
}

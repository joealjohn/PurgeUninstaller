//! Programs that run at sign-in, from the places Task Manager reads: the Run
//! keys and the Startup folders. On and off use Task Manager's own switches
//! (`Explorer\StartupApproved`), so a change here shows there too. Removing
//! an entry goes through quarantine like everything else. (From Veyron.)

use std::path::Path;

use windows::Win32::Foundation::FILETIME;
use windows::Win32::System::Registry::{KEY_READ, REG_BINARY};

use crate::leftovers::{Leftover, Rating, What};
use crate::{reg, shell};

const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved";

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Location {
    UserRun,
    MachineRun,
    MachineRun32,
    UserFolder,
    CommonFolder,
}

impl Location {
    pub const ALL: [Location; 5] = [Self::UserRun, Self::MachineRun, Self::MachineRun32, Self::UserFolder, Self::CommonFolder];

    pub fn label(self) -> &'static str {
        match self {
            Self::UserRun => "Registry, this user",
            Self::MachineRun => "Registry, all users",
            Self::MachineRun32 => "Registry, all users (32-bit)",
            Self::UserFolder => "Startup folder, this user",
            Self::CommonFolder => "Startup folder, all users",
        }
    }

    /// Changing an all-users entry needs administrator rights.
    pub fn machine(self) -> bool {
        !matches!(self, Self::UserRun | Self::UserFolder)
    }

    fn hive(self) -> &'static str {
        if self.machine() { "HKLM" } else { "HKCU" }
    }

    fn run_key(self) -> Option<&'static str> {
        match self {
            Self::UserRun => Some(r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run"),
            Self::MachineRun => Some(r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Run"),
            Self::MachineRun32 => Some(r"HKLM\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Run"),
            _ => None,
        }
    }

    fn folder(self) -> Option<String> {
        match self {
            Self::UserFolder => shell::env("APPDATA").map(|a| format!(r"{a}\Microsoft\Windows\Start Menu\Programs\Startup")),
            Self::CommonFolder => shell::env("ProgramData").map(|p| format!(r"{p}\Microsoft\Windows\Start Menu\Programs\StartUp")),
            _ => None,
        }
    }

    /// The `StartupApproved` key that holds this location's switches.
    fn approved(self) -> String {
        let sub = match self {
            Self::UserRun | Self::MachineRun => "Run",
            Self::MachineRun32 => "Run32",
            Self::UserFolder | Self::CommonFolder => "StartupFolder",
        };
        format!(r"{}\{APPROVED}\{sub}", self.hive())
    }
}

#[derive(Clone, Debug)]
pub struct StartupItem {
    /// Description, file name or entry name, in that order of preference.
    pub name: String,
    /// The registry value name or the file name in the Startup folder.
    pub entry: String,
    pub command: String,
    /// The executable the command runs, when it could be resolved.
    pub path: Option<String>,
    pub location: Location,
    pub enabled: bool,
    /// False when the target executable no longer exists.
    pub exists: bool,
    pub publisher: Option<String>,
}

impl StartupItem {
    /// The entry as a removable item, for quarantine.
    pub fn as_leftover(&self) -> Leftover {
        let (what, path, value) = match (self.location.run_key(), self.location.folder()) {
            (Some(key), _) => (What::Value, key.to_owned(), Some(self.entry.clone())),
            (None, Some(dir)) => (What::File, format!(r"{dir}\{}", self.entry), None),
            _ => (What::File, String::new(), None),
        };
        Leftover {
            what,
            path,
            value,
            paths: Vec::new(),
            label: self.name.clone(),
            reason: if self.exists { "Starts at sign-in".into() } else { "Starts a program that is gone".into() },
            rating: if self.exists { Rating::Review } else { Rating::Safe },
            size: 0,
        }
    }
}

/// (entry, command, executable) for each value of a Run key.
fn registry_entries(key: &str) -> Vec<(String, String, Option<String>)> {
    let Some(k) = reg::open_path(key, KEY_READ) else { return Vec::new() };
    k.values()
        .into_iter()
        .filter_map(|(name, kind, data)| {
            let command = reg::decode_string(kind, &data)?.trim().to_owned();
            if command.is_empty() {
                return None;
            }
            let exe = shell::exe_from_command(&command);
            Some((name, command, exe))
        })
        .collect()
}

fn folder_entries(dir: &str) -> Vec<(String, String, Option<String>)> {
    let Ok(read) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut out = Vec::new();
    for entry in read.flatten() {
        let file = entry.file_name().to_string_lossy().into_owned();
        if file.eq_ignore_ascii_case("desktop.ini") || !entry.path().is_file() {
            continue;
        }
        let full = entry.path().to_string_lossy().into_owned();
        let (command, exe) = if file.to_lowercase().ends_with(".lnk") {
            match shell::resolve_shortcut(&full) {
                Some((target, args)) if args.trim().is_empty() => (format!("\"{target}\""), Some(target)),
                Some((target, args)) => (format!("\"{target}\" {args}"), Some(target)),
                None => (full.clone(), None),
            }
        } else {
            (format!("\"{full}\""), Some(full.clone()))
        };
        out.push((file, command, exe));
    }
    out
}

/// `StartupApproved` values are 12 bytes; an odd first byte means off.
/// No value means on.
fn is_enabled(location: Location, name: &str) -> bool {
    let Some(k) = reg::open_path(&location.approved(), KEY_READ) else { return true };
    match k.values().into_iter().find(|(n, ..)| n.eq_ignore_ascii_case(name)) {
        Some((_, _, data)) => data.first().is_none_or(|b| b & 1 == 0),
        None => true,
    }
}

pub fn list() -> Vec<StartupItem> {
    let mut out = Vec::new();
    for loc in Location::ALL {
        let entries = match (loc.run_key(), loc.folder()) {
            (Some(key), _) => registry_entries(key),
            (None, Some(folder)) => folder_entries(&folder),
            _ => Vec::new(),
        };
        for (entry, command, path) in entries {
            let exists = path.as_deref().is_none_or(|p| !shell::judgeable(p) || Path::new(p).exists());
            let (description, publisher) = match path.as_deref().filter(|p| Path::new(p).is_file()) {
                Some(p) => {
                    let mut v = shell::version_strings(p, &["FileDescription", "CompanyName"]).into_iter();
                    (v.next().flatten(), v.next().flatten())
                }
                None => (None, None),
            };
            let name = if loc.folder().is_some() {
                entry.strip_suffix(".lnk").or_else(|| entry.strip_suffix(".LNK")).unwrap_or(&entry).to_owned()
            } else {
                description
                    .clone()
                    .or_else(|| path.as_deref().and_then(|p| Path::new(p).file_name()).map(|s| s.to_string_lossy().into_owned()))
                    .unwrap_or_else(|| entry.clone())
            };
            out.push(StartupItem { enabled: is_enabled(loc, &entry), name, entry, command, path, location: loc, exists, publisher });
        }
    }
    out.sort_by_cached_key(|i| i.name.to_lowercase());
    out
}

/// Turns an entry on or off the way Task Manager does: by its
/// `StartupApproved` value, never touching the entry itself.
pub fn set_enabled(location: Location, entry: &str, enabled: bool) -> Result<(), String> {
    let mut data = [0u8; 12];
    if enabled {
        data[0] = 0x02;
    } else {
        data[0] = 0x03;
        let ft: FILETIME = unsafe { windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime() };
        data[4..8].copy_from_slice(&ft.dwLowDateTime.to_le_bytes());
        data[8..12].copy_from_slice(&ft.dwHighDateTime.to_le_bytes());
    }
    reg::set_value(&location.approved(), entry, REG_BINARY.0, &data)
}

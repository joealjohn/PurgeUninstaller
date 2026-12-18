//! Quarantine and history. Nothing Purge removes is deleted at once: files
//! and folders are moved (a rename on the same drive, so it is instant and
//! takes no extra room), registry keys are exported to .reg files, values
//! are written down. Each operation gets a folder under
//! `%LOCALAPPDATA%\Purge\Quarantine\<id>` with a manifest, so it can be put
//! back exactly, or emptied for good.
//!
//! Items on another drive are moved to `<drive>:\$Purge.Quarantine\<id>`
//! on that drive, for the same reason.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use windows::Win32::System::Registry::KEY_READ;

use crate::leftovers::{Leftover, What};
use crate::{reg, shell, system};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Uninstall,
    Clean,
    ForceRemove,
    StoreRemove,
    Leftovers,
}

impl Action {
    fn word(self) -> &'static str {
        match self {
            Action::Uninstall => "uninstall",
            Action::Clean => "clean",
            Action::ForceRemove => "force",
            Action::StoreRemove => "store",
            Action::Leftovers => "leftovers",
        }
    }
    fn parse(s: &str) -> Action {
        match s {
            "uninstall" => Action::Uninstall,
            "clean" => Action::Clean,
            "force" => Action::ForceRemove,
            "store" => Action::StoreRemove,
            _ => Action::Leftovers,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Action::Uninstall => "Uninstalled",
            Action::Clean => "Cleaned junk",
            Action::ForceRemove => "Force removed",
            Action::StoreRemove => "Removed Store app",
            Action::Leftovers => "Removed leftovers",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// Held in quarantine; can be restored.
    Held,
    Restored,
    /// Quarantine emptied: gone for good.
    Emptied,
    /// Nothing was held (an uninstaller ran, a Store app was removed).
    Logged,
}

impl State {
    fn word(self) -> &'static str {
        match self {
            State::Held => "held",
            State::Restored => "restored",
            State::Emptied => "emptied",
            State::Logged => "logged",
        }
    }
    fn parse(s: &str) -> State {
        match s {
            "held" => State::Held,
            "restored" => State::Restored,
            "emptied" => State::Emptied,
            _ => State::Logged,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Entry {
    pub id: String,
    /// Seconds since 1970.
    pub time: u64,
    pub action: Action,
    pub state: State,
    pub count: usize,
    pub bytes: u64,
    pub title: String,
}

#[derive(Debug, Default)]
pub struct Report {
    pub id: String,
    pub done: usize,
    pub bytes: u64,
    /// (item, why) for each item that could not be moved.
    pub failed: Vec<(String, String)>,
}

pub fn home() -> PathBuf {
    let base = shell::env("LOCALAPPDATA").unwrap_or_else(|| ".".into());
    PathBuf::from(base).join("Purge")
}

fn qdir(id: &str) -> PathBuf {
    home().join("Quarantine").join(id)
}

fn history_file() -> PathBuf {
    home().join("history.tsv")
}

fn clean(s: &str) -> String {
    s.replace(['\t', '\n', '\r'], " ")
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Every operation, newest first.
pub fn history() -> Vec<Entry> {
    let text = std::fs::read_to_string(history_file()).unwrap_or_default();
    let mut out: Vec<Entry> = text
        .lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.splitn(7, '\t').collect();
            (f.len() == 7).then(|| Entry {
                id: f[0].into(),
                time: f[1].parse().unwrap_or(0),
                action: Action::parse(f[2]),
                state: State::parse(f[3]),
                count: f[4].parse().unwrap_or(0),
                bytes: f[5].parse().unwrap_or(0),
                title: f[6].into(),
            })
        })
        .collect();
    out.reverse();
    out
}

fn save_history(newest_first: &[Entry]) {
    let _ = std::fs::create_dir_all(home());
    let mut s = String::new();
    for e in newest_first.iter().rev() {
        s += &format!("{}\t{}\t{}\t{}\t{}\t{}\t{}\n", e.id, e.time, e.action.word(), e.state.word(), e.count, e.bytes, clean(&e.title));
    }
    let tmp = history_file().with_extension("tmp");
    if std::fs::write(&tmp, s).is_ok() {
        let _ = std::fs::rename(tmp, history_file());
    }
}

fn add(e: Entry) {
    let mut h = history();
    h.insert(0, e);
    save_history(&h);
}

fn set_state(id: &str, state: State) {
    let mut h = history();
    if let Some(e) = h.iter_mut().find(|e| e.id == id) {
        e.state = state;
    }
    save_history(&h);
}

/// Records something that holds nothing in quarantine (an uninstaller run).
pub fn log(action: Action, title: &str) {
    add(Entry { id: new_id(), time: now(), action, state: State::Logged, count: 0, bytes: 0, title: title.into() });
}

fn new_id() -> String {
    let t = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    format!("{}-{:04}", t.as_secs(), t.subsec_millis() * 10 + std::process::id() % 10)
}

/// `reg export` of a key (64-bit view) to a file.
fn export(key: &str, file: &Path) -> Result<(), String> {
    let f = file.to_string_lossy();
    match shell::hidden("reg.exe", &["export", key, &f, "/y", "/reg:64"]) {
        Some(_) => Ok(()),
        None if !reg::exists(key) => Err("Already gone".into()),
        None => Err("Could not read the key".into()),
    }
}

fn hex(data: &[u8]) -> String {
    data.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(s: &str) -> Vec<u8> {
    (0..s.len() / 2).filter_map(|i| u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).ok()).collect()
}

fn io_text(e: &std::io::Error) -> String {
    match e.raw_os_error() {
        // Access denied while moving a file or folder: as administrator, or
        // inside the user's own profile, that is a program holding it open.
        Some(5) if crate::system::is_elevated() => "In use by a running program; close it and try again".into(),
        Some(c) => reg::win_text(c as u32),
        None => e.to_string(),
    }
}

/// Moves `src` into quarantine as `<dir>\<n>`; across drives, into the
/// quarantine folder on the item's own drive.
fn move_in(src: &str, dir: &Path, id: &str, n: usize) -> Result<PathBuf, String> {
    let dest = dir.join("files").join(n.to_string());
    let _ = std::fs::create_dir_all(dest.parent().unwrap_or(dir));
    match std::fs::rename(src, &dest) {
        Ok(()) => Ok(dest),
        Err(e) if e.raw_os_error() == Some(17) => {
            // ERROR_NOT_SAME_DEVICE: hold it on its own drive.
            let drive = &src[..3];
            let other = PathBuf::from(drive).join("$Purge.Quarantine").join(id).join(n.to_string());
            std::fs::create_dir_all(other.parent().unwrap_or(Path::new(drive))).map_err(|e| io_text(&e))?;
            std::fs::rename(src, &other).map_err(|e| io_text(&e))?;
            Ok(other)
        }
        Err(e) if e.raw_os_error() == Some(5) && crate::shell::env("USERPROFILE").is_some_and(|u| crate::system::inside(src, &u)) => {
            Err("In use by a running program; close it and try again".into())
        }
        Err(e) => Err(io_text(&e)),
    }
}

/// Moves every item into a new quarantine operation and records it in
/// History. Items that fail are reported and left where they are.
pub fn store(action: Action, title: &str, items: &[Leftover]) -> Report {
    let id = new_id();
    let dir = qdir(&id);
    let _ = std::fs::create_dir_all(&dir);
    let mut manifest = String::new();
    let mut report = Report { id: id.clone(), ..Default::default() };
    let mut n = 0;
    for item in items {
        let mut item_ok = false;
        let mut item_err = None;
        match item.what {
            What::Folder | What::File | What::Shortcut | What::Temp => {
                let mut skipped = 0;
                for src in item.files() {
                    if !Path::new(&src).exists() {
                        continue;
                    }
                    n += 1;
                    match move_in(&src, &dir, &id, n) {
                        Ok(dest) => {
                            manifest += &format!("path\t{}\t\t{}\n", clean(&src), dest.to_string_lossy());
                            item_ok = true;
                        }
                        Err(e) => {
                            skipped += 1;
                            item_err = Some(e);
                        }
                    }
                }
                // Temporary files in use are expected; one in-use file is not a failure.
                if item.what == What::Temp && item_ok {
                    if skipped > 0 {
                        report.failed.push((item.label.clone(), format!("{skipped} items in use were left")));
                    }
                    item_err = None;
                }
            }
            What::Registry | What::UninstallEntry | What::Service => {
                if item.what == What::Service
                    && let Some(name) = item.path.rsplit('\\').next()
                {
                    system::stop_service(name);
                }
                n += 1;
                let file = dir.join(format!("{n}.reg"));
                match export(&item.path, &file).and_then(|()| reg::delete_tree(&item.path)) {
                    Ok(()) => {
                        manifest += &format!("key\t{}\t\t{}\n", clean(&item.path), file.to_string_lossy());
                        item_ok = true;
                    }
                    Err(e) => item_err = Some(e),
                }
            }
            What::Value => {
                let name = item.value.clone().unwrap_or_default();
                let found = reg::open_path(&item.path, KEY_READ).and_then(|k| k.values().into_iter().find(|(n, ..)| n.eq_ignore_ascii_case(&name)));
                match found {
                    Some((vname, kind, data)) => match reg::delete_value(&item.path, &vname) {
                        Ok(()) => {
                            manifest += &format!("value\t{}\t{}\t{kind}:{}\n", clean(&item.path), clean(&vname), hex(&data));
                            item_ok = true;
                        }
                        Err(e) => item_err = Some(e),
                    },
                    None => item_err = Some("Already gone".into()),
                }
            }
        }
        if item_ok {
            report.done += 1;
            report.bytes += item.size;
        }
        if let Some(e) = item_err {
            report.failed.push((item.label.clone(), e));
        }
    }
    if let Ok(mut f) = std::fs::File::create(dir.join("manifest.tsv")) {
        let _ = f.write_all(manifest.as_bytes());
    }
    if report.done > 0 {
        add(Entry { id: id.clone(), time: now(), action, state: State::Held, count: report.done, bytes: report.bytes, title: title.into() });
    } else {
        let _ = std::fs::remove_dir_all(&dir);
    }
    report
}

/// Puts everything of an operation back where it was.
pub fn restore(id: &str) -> Report {
    let dir = qdir(id);
    let text = std::fs::read_to_string(dir.join("manifest.tsv")).unwrap_or_default();
    let mut report = Report { id: id.into(), ..Default::default() };
    // Last in, first out: a key's values after the key, inner items after outer.
    for line in text.lines().rev() {
        let f: Vec<&str> = line.splitn(4, '\t').collect();
        if f.len() != 4 {
            continue;
        }
        let (kind, original, value, stored) = (f[0], f[1], f[2], f[3]);
        let r = match kind {
            "path" => {
                if Path::new(original).exists() {
                    Err("Something new is in its place".to_owned())
                } else {
                    if let Some(p) = Path::new(original).parent() {
                        let _ = std::fs::create_dir_all(p);
                    }
                    std::fs::rename(stored, original).map_err(|e| io_text(&e))
                }
            }
            "key" => shell::hidden("reg.exe", &["import", stored, "/reg:64"]).map(|_| ()).ok_or_else(|| "Needs administrator rights".to_owned()),
            "value" => {
                let (k, data) = stored.split_once(':').unwrap_or(("1", ""));
                reg::set_value(original, value, k.parse().unwrap_or(1), &unhex(data))
            }
            _ => continue,
        };
        match r {
            Ok(()) => report.done += 1,
            Err(e) => report.failed.push((original.to_owned(), e)),
        }
    }
    if report.failed.is_empty() {
        set_state(id, State::Restored);
        let _ = std::fs::remove_dir_all(&dir);
    }
    report
}

/// Deletes an operation's quarantine for good.
pub fn empty(id: &str) {
    let dir = qdir(id);
    let text = std::fs::read_to_string(dir.join("manifest.tsv")).unwrap_or_default();
    for line in text.lines() {
        let f: Vec<&str> = line.splitn(4, '\t').collect();
        if f.len() == 4 && f[0] == "path" {
            let p = Path::new(f[3]);
            if p.is_dir() {
                let _ = std::fs::remove_dir_all(p);
            } else {
                let _ = std::fs::remove_file(p);
            }
            // The per-drive holder, once empty.
            if let Some(parent) = p.parent() {
                let _ = std::fs::remove_dir(parent);
            }
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
    set_state(id, State::Emptied);
}

/// Empties every operation held longer than `days` (0: never).
pub fn expire(days: u64) {
    if days == 0 {
        return;
    }
    let cutoff = now().saturating_sub(days * 86_400);
    for e in history() {
        if e.state == State::Held && e.time < cutoff {
            empty(&e.id);
        }
    }
}

/// Bytes held in quarantine now.
pub fn held_bytes() -> u64 {
    history().iter().filter(|e| e.state == State::Held).map(|e| e.bytes).sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_round_trip() {
        let d = [0u8, 1, 0xab, 0xff];
        assert_eq!(unhex(&hex(&d)), d);
    }

    /// A real file goes in and comes back out.
    #[test]
    fn file_round_trip() {
        let tmp = std::env::temp_dir().join(format!("purge-test-{}", std::process::id()));
        std::fs::create_dir_all(&tmp).unwrap();
        let f = tmp.join("leftover.txt");
        std::fs::write(&f, "x").unwrap();
        let item = Leftover {
            what: What::File,
            path: f.to_string_lossy().into_owned(),
            value: None,
            paths: Vec::new(),
            label: "test".into(),
            reason: String::new(),
            rating: crate::leftovers::Rating::Safe,
            size: 1,
        };
        let r = store(Action::Leftovers, "Purge self-test", &[item]);
        assert_eq!(r.done, 1, "{:?}", r.failed);
        assert!(!f.exists());
        let back = restore(&r.id);
        assert!(back.failed.is_empty(), "{:?}", back.failed);
        assert!(f.exists());
        let _ = std::fs::remove_dir_all(&tmp);
        // Leave no trace of the test in History.
        let h: Vec<Entry> = history().into_iter().filter(|e| e.id != r.id).collect();
        save_history(&h);
    }
}

//! Games the launchers know about: Steam's library manifests and Epic's
//! install manifests. Steam games usually also have an Uninstall entry;
//! Epic games never do.

use std::path::{Path, PathBuf};

use windows::Win32::System::Registry::{HKEY_CURRENT_USER, KEY_READ};

use crate::programs::{Hive, Installer, Kind, Program};
use crate::reg;

/// Quoted strings and braces of a Valve KeyValues (.vdf / .acf) file, as
/// (key, value) pairs at any depth. Enough for `path`, `name`, `installdir`.
pub fn vdf_pairs(text: &str) -> Vec<(String, String)> {
    let mut tokens: Vec<Option<String>> = Vec::new(); // None = a brace
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                let mut s = String::new();
                while let Some(c) = chars.next() {
                    match c {
                        '\\' => {
                            if let Some(n) = chars.next() {
                                s.push(n);
                            }
                        }
                        '"' => break,
                        c => s.push(c),
                    }
                }
                tokens.push(Some(s));
            }
            '{' | '}' => tokens.push(None),
            _ => {}
        }
    }
    let mut out = Vec::new();
    let mut i = 0;
    while i + 1 < tokens.len() {
        if let (Some(k), Some(v)) = (&tokens[i], &tokens[i + 1]) {
            out.push((k.to_lowercase(), v.clone()));
            i += 2;
        } else {
            i += 1;
        }
    }
    out
}

/// Steam's own folder and every library folder (`…\steamapps` parents).
pub fn steam_libraries() -> Vec<PathBuf> {
    let Some(steam) = reg::open(HKEY_CURRENT_USER, r"Software\Valve\Steam", KEY_READ).and_then(|k| k.string("SteamPath")) else {
        return Vec::new();
    };
    let steam = PathBuf::from(steam.replace('/', "\\"));
    let mut out = vec![steam.clone()];
    if let Ok(text) = std::fs::read_to_string(steam.join(r"steamapps\libraryfolders.vdf")) {
        for (k, v) in vdf_pairs(&text) {
            if k == "path" {
                let p = PathBuf::from(v);
                if !out.iter().any(|o| o.as_os_str().eq_ignore_ascii_case(p.as_os_str())) {
                    out.push(p);
                }
            }
        }
    }
    out.retain(|p| p.join("steamapps").is_dir());
    out
}

pub struct SteamApp {
    pub id: String,
    pub name: String,
    pub dir: PathBuf,
    pub size: u64,
}

/// Installed Steam apps, from every library's `appmanifest_*.acf`.
pub fn steam_apps() -> Vec<SteamApp> {
    let mut out = Vec::new();
    for lib in steam_libraries() {
        let apps = lib.join("steamapps");
        let Ok(rd) = std::fs::read_dir(&apps) else { continue };
        for e in rd.flatten() {
            let f = e.file_name().to_string_lossy().to_lowercase();
            if !(f.starts_with("appmanifest_") && f.ends_with(".acf")) {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(e.path()) else { continue };
            let pairs = vdf_pairs(&text);
            let get = |k: &str| pairs.iter().find(|(kk, _)| kk == k).map(|(_, v)| v.clone());
            let (Some(id), Some(dir)) = (get("appid"), get("installdir")) else { continue };
            out.push(SteamApp {
                name: get("name").unwrap_or_else(|| dir.clone()),
                dir: apps.join("common").join(&dir),
                size: get("sizeondisk").and_then(|s| s.parse().ok()).unwrap_or(0),
                id,
            });
        }
    }
    out
}

/// A string field of a flat JSON object: `"Key": "value"`.
fn json_str(text: &str, key: &str) -> Option<String> {
    let at = text.find(&format!("\"{key}\""))? + key.len() + 2;
    let rest = text[at..].trim_start().strip_prefix(':')?.trim_start().strip_prefix('"')?;
    let mut s = String::new();
    let mut chars = rest.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => match chars.next()? {
                'n' => s.push('\n'),
                't' => s.push('\t'),
                c => s.push(c),
            },
            '"' => return Some(s),
            c => s.push(c),
        }
    }
    None
}

fn json_num(text: &str, key: &str) -> Option<u64> {
    let at = text.find(&format!("\"{key}\""))? + key.len() + 2;
    let rest = text[at..].trim_start().strip_prefix(':')?.trim_start();
    rest.chars().take_while(char::is_ascii_digit).collect::<String>().parse().ok()
}

/// Epic Games installs, from the launcher's `.item` manifests.
pub fn epic_games() -> Vec<Program> {
    let Some(pd) = crate::shell::env("ProgramData") else { return Vec::new() };
    let dir = Path::new(&pd).join(r"Epic\EpicGamesLauncher\Data\Manifests");
    let Ok(rd) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut out = Vec::new();
    for e in rd.flatten() {
        if !e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case("item")) {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(e.path()) else { continue };
        let (Some(name), Some(loc)) = (json_str(&text, "DisplayName"), json_str(&text, "InstallLocation")) else { continue };
        let loc = loc.replace('/', "\\");
        let exe = json_str(&text, "LaunchExecutable").map(|x| format!("{loc}\\{}", x.replace('/', "\\")));
        let app = json_str(&text, "AppName").unwrap_or_else(|| name.clone());
        out.push(Program {
            id: format!("Epic\\{app}"),
            key: app,
            hive: Hive::Launcher,
            publisher: "Epic Games".into(),
            version: json_str(&text, "AppVersionString").unwrap_or_default(),
            installed: std::fs::metadata(e.path()).ok().and_then(|m| m.modified().ok()).map(|t| {
                let secs = t.duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
                crate::programs::civil(secs as i64 / 86_400)
            }),
            size: json_num(&text, "InstallSize").unwrap_or(0),
            icon: exe.filter(|x| Path::new(x).is_file()).map(|x| (x, 0)),
            location: Some(loc),
            uninstall: None,
            quiet_uninstall: None,
            installer: Installer::Epic,
            kind: Kind::Game,
            extra_files: vec![e.path().to_string_lossy().into_owned()],
            builtin: false,
            name,
        });
    }
    out
}

/// Steam packages that are not games: Steam installs and updates them for
/// games that need them (228980 is Steamworks Common Redistributables).
pub fn is_steam_tool(id: &str) -> bool {
    matches!(id, "228980")
}

/// Steam games with no Uninstall entry of their own (Steam normally writes
/// one; a library on another PC's drive may not have it).
pub fn steam_extra(known_keys: &std::collections::HashSet<String>) -> Vec<Program> {
    steam_apps()
        .into_iter()
        .filter(|a| !known_keys.contains(&format!("steam app {}", a.id)) && a.dir.is_dir() && !is_steam_tool(&a.id))
        .map(|a| Program {
            id: format!("Steam\\{}", a.id),
            key: format!("Steam App {}", a.id),
            hive: Hive::Launcher,
            publisher: "Steam".into(),
            version: String::new(),
            installed: None,
            size: a.size,
            location: Some(a.dir.to_string_lossy().into_owned()),
            uninstall: Some(format!("steam://uninstall/{}", a.id)),
            quiet_uninstall: None,
            icon: None,
            installer: Installer::Steam,
            kind: Kind::Game,
            extra_files: Vec::new(),
            builtin: false,
            name: a.name,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vdf() {
        let t = "\"libraryfolders\"\n{\n\t\"0\"\n\t{\n\t\t\"path\"\t\t\"D:\\\\SteamLibrary\"\n\t\t\"apps\" { \"730\" \"123\" }\n\t}\n}";
        let p = vdf_pairs(t);
        assert!(p.contains(&("path".into(), r"D:\SteamLibrary".into())));
        assert!(p.contains(&("730".into(), "123".into())));
    }

    #[test]
    fn json() {
        let t = r#"{ "DisplayName": "Fortnite", "InstallLocation": "C:\\Program Files\\Epic Games\\Fortnite", "InstallSize": 12345 }"#;
        assert_eq!(json_str(t, "DisplayName").as_deref(), Some("Fortnite"));
        assert_eq!(json_str(t, "InstallLocation").as_deref(), Some(r"C:\Program Files\Epic Games\Fortnite"));
        assert_eq!(json_num(t, "InstallSize"), Some(12345));
    }
}

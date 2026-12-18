//! Shortcuts, command lines, special folders, version resources and small
//! helper programs (`reg`, `sc`), shared by the scans.

use std::os::windows::process::CommandExt;
use std::path::Path;

use windows::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW, WIN32_FIND_DATAW};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, IPersistFile, STGM_READ};
use windows::Win32::UI::Shell::{FOLDERID_Desktop, FOLDERID_PublicDesktop, IShellLinkW, KF_FLAG_DEFAULT, SHGetKnownFolderPath, ShellLink};
use windows::core::{GUID, Interface, PCWSTR};

use crate::{from_wide, wide};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Runs a console tool without a window; its output, or `None` if it failed.
pub fn hidden(exe: &str, args: &[&str]) -> Option<String> {
    let out = std::process::Command::new(exe).args(args).creation_flags(CREATE_NO_WINDOW).output().ok()?;
    let text = String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr);
    out.status.success().then_some(text)
}

/// An environment folder such as `LOCALAPPDATA`, when set.
pub fn env(var: &str) -> Option<String> {
    std::env::var(var).ok().filter(|s| !s.is_empty())
}

fn known(id: &GUID) -> Option<String> {
    unsafe {
        let p = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as *const _));
        s
    }
}

/// The user's desktop (wherever OneDrive moved it) and the shared one.
pub fn desktops() -> Vec<String> {
    [known(&FOLDERID_Desktop), known(&FOLDERID_PublicDesktop)].into_iter().flatten().collect()
}

/// The two Start menu Programs folders: this user's and everyone's.
pub fn start_menus() -> Vec<String> {
    let mut out = Vec::new();
    if let Some(a) = env("APPDATA") {
        out.push(format!(r"{a}\Microsoft\Windows\Start Menu\Programs"));
    }
    if let Some(p) = env("ProgramData") {
        out.push(format!(r"{p}\Microsoft\Windows\Start Menu\Programs"));
    }
    out
}

/// The executable a command line runs. A quoted path is taken as is; an
/// unquoted one is tried at each space, the way CreateProcess resolves
/// `C:\Program Files\App\app.exe -x`; a bare name is searched for in
/// System32 and PATH. (From Veyron.)
pub fn exe_from_command(command: &str) -> Option<String> {
    let cmd = command.trim();
    let first = if cmd.starts_with('"') {
        let rest = cmd.trim_start_matches('"');
        rest.split('"').next().map(str::trim).filter(|s| !s.is_empty())?.to_string()
    } else {
        let candidates = cmd.match_indices([' ', '\t']).map(|(i, _)| &cmd[..i]).chain(std::iter::once(cmd));
        let mut first = None;
        for c in candidates {
            first.get_or_insert(c);
            if Path::new(c).is_file() {
                return Some(c.to_owned());
            }
            if !c.to_ascii_lowercase().ends_with(".exe") && Path::new(&format!("{c}.exe")).is_file() {
                return Some(format!("{c}.exe"));
            }
        }
        // Nothing exists: the part up to ".exe" is the best guess.
        let lower = cmd.to_ascii_lowercase();
        if let Some(i) = lower.find(".exe") {
            return Some(cmd[..i + 4].to_owned());
        }
        first?.to_string()
    };
    if !first.contains(['\\', '/', ':']) {
        let root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
        let path = std::env::var_os("PATH");
        let dirs = std::iter::once(Path::new(&root).join("System32")).chain(path.iter().flat_map(std::env::split_paths));
        let with_exe = Path::new(&first).extension().is_none().then(|| format!("{first}.exe"));
        for dir in dirs {
            for name in std::iter::once(first.as_str()).chain(with_exe.as_deref()) {
                let file = dir.join(name);
                if file.is_file() {
                    return Some(file.to_string_lossy().into_owned());
                }
            }
        }
    }
    Some(first)
}

/// True for a full local path (`C:\…`) whose drive is present: only such a
/// path can be judged missing. Network, removable-but-absent and relative
/// paths are never called broken.
pub fn judgeable(path: &str) -> bool {
    let b = path.as_bytes();
    b.len() > 3 && b[1] == b':' && b[2] == b'\\' && Path::new(&path[..3]).exists()
}

/// Target and arguments of a `.lnk` shortcut. Advertised (MSI) and Store
/// shortcuts have no file target and give `None`.
pub fn resolve_shortcut(path: &str) -> Option<(String, String)> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        let file: IPersistFile = link.cast().ok()?;
        let w = wide(path);
        file.Load(PCWSTR(w.as_ptr()), STGM_READ).ok()?;
        let mut target = vec![0u16; 1024];
        let mut find = WIN32_FIND_DATAW::default();
        // SLGP_RAWPATH (4) would keep %VARS%; 0 expands them.
        link.GetPath(&mut target, &mut find, 0).ok()?;
        let mut args = vec![0u16; 4096];
        let _ = link.GetArguments(&mut args);
        let target = crate::expand(&from_wide(&target));
        (!target.is_empty()).then(|| (target, from_wide(&args)))
    }
}

/// Strings from a file's version resource, e.g. `FileDescription`.
pub fn version_strings(path: &str, keys: &[&str]) -> Vec<Option<String>> {
    let mut out = vec![None; keys.len()];
    let w = wide(path);
    unsafe {
        let size = GetFileVersionInfoSizeW(PCWSTR(w.as_ptr()), None);
        if size == 0 {
            return out;
        }
        let mut data = vec![0u8; size as usize];
        if GetFileVersionInfoW(PCWSTR(w.as_ptr()), None, size, data.as_mut_ptr().cast()).is_err() {
            return out;
        }
        let query = |sub: &str| -> Option<(*const u8, u32)> {
            let ws = wide(sub);
            let mut ptr = std::ptr::null_mut();
            let mut len = 0u32;
            VerQueryValueW(data.as_ptr().cast(), PCWSTR(ws.as_ptr()), &mut ptr, &mut len).as_bool().then_some((ptr as *const u8, len))
        };
        let mut langs = Vec::new();
        if let Some((ptr, len)) = query(r"\VarFileInfo\Translation") {
            let pairs = std::slice::from_raw_parts(ptr as *const u16, len as usize / 2);
            for p in pairs.chunks_exact(2) {
                langs.push(format!("{:04x}{:04x}", p[0], p[1]));
            }
        }
        langs.extend(["040904b0".into(), "040904e4".into()]);
        for (slot, key) in out.iter_mut().zip(keys) {
            for lang in &langs {
                let Some((ptr, len)) = query(&format!(r"\StringFileInfo\{lang}\{key}")) else { continue };
                if len == 0 {
                    continue;
                }
                let s = std::slice::from_raw_parts(ptr as *const u16, len as usize);
                let text = from_wide(s).trim().to_string();
                if !text.is_empty() {
                    *slot = Some(text);
                    break;
                }
            }
        }
    }
    out
}

/// Every `.lnk` under `dir`, recursively.
pub fn shortcuts_in(dir: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut stack = vec![std::path::PathBuf::from(dir)];
    while let Some(d) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let Ok(t) = e.file_type() else { continue };
            if t.is_dir() && !t.is_symlink() {
                stack.push(e.path());
            } else if e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case("lnk")) {
                out.push(e.path().to_string_lossy().into_owned());
            }
        }
    }
    out
}

//! Running a program's own uninstaller.

use windows::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0};
use windows::Win32::System::Threading::{GetExitCodeProcess, INFINITE, WaitForSingleObject};
use windows::Win32::UI::Shell::{SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{PCWSTR, w};

use crate::leftovers::{Leftover, What};
use crate::programs::{Installer, Kind, Program, command_exe};
use crate::quarantine::Report;
use crate::wide;

/// (executable, arguments) that remove `p`, or `None` when it registers no uninstaller.
pub fn command(p: &Program) -> Option<(String, String)> {
    let cmd = p.uninstall.as_deref()?;
    if p.installer == Installer::Msi
        && let Some(guid) = product_code(cmd).or_else(|| product_code(&p.key))
    {
        // `MsiExec /I{…}` opens the repair/modify dialog; /X removes.
        return Some(("msiexec.exe".into(), format!("/X{guid}")));
    }
    let exe = command_exe(cmd)?;
    let quoted = cmd.trim_start().starts_with('"');
    let rest = if quoted { cmd.trim_start()[exe.len() + 2..].trim() } else { cmd.trim_start()[exe.len()..].trim() };
    Some((exe, rest.to_owned()))
}

/// `{8-4-4-4-12}` found anywhere in `s`.
fn product_code(s: &str) -> Option<String> {
    let start = s.find('{')?;
    let end = start + s[start..].find('}')?;
    let g = &s[start..=end];
    (g.len() == 38).then(|| g.to_uppercase())
}

#[derive(Debug)]
pub enum Outcome {
    Finished(u32),
    /// The user said no to the administrator prompt.
    Cancelled,
    Failed(String),
}

/// Starts the uninstaller (Windows asks for administrator rights when it
/// needs them) and blocks until it exits. Call it off the UI thread.
pub fn run(exe: &str, args: &str) -> Outcome {
    let file = wide(exe);
    let params = wide(args);
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
        lpVerb: w!("open"),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(params.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    if let Err(e) = unsafe { ShellExecuteExW(&mut info) } {
        // ERROR_CANCELLED (1223) as an HRESULT.
        return if e.code().0 as u32 == 0x8007_04C7 { Outcome::Cancelled } else { Outcome::Failed(e.message()) };
    }
    if info.hProcess.is_invalid() {
        return Outcome::Finished(0);
    }
    let mut code = 0u32;
    unsafe {
        if WaitForSingleObject(info.hProcess, INFINITE) == WAIT_OBJECT_0 {
            let _ = GetExitCodeProcess(info.hProcess, &mut code);
        }
        let _ = CloseHandle(info.hProcess);
    }
    Outcome::Finished(code)
}


/// Many uninstallers (Inno Setup, NSIS) copy themselves to %TEMP%, start the
/// copy and exit at once. After the one Purge started exits, wait while any
/// process started since then runs from %TEMP% or from the program's folder
/// (at most 30 minutes), so the leftover scan does not run too early.
pub fn wait_for_helpers(started: u64, folder: Option<&str>) {
    let temp = std::env::temp_dir().to_string_lossy().to_lowercase();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30 * 60);
    // Give a just-started copy a moment to appear.
    std::thread::sleep(std::time::Duration::from_millis(800));
    while std::time::Instant::now() < deadline {
        let busy = crate::system::processes().iter().any(|p| {
            p.created >= started
                && (crate::system::inside(&p.path, &temp) || folder.is_some_and(|f| crate::system::inside(&p.path, f)) || {
                    let n = p.path.rsplit('\\').next().unwrap_or("").to_lowercase();
                    n.starts_with("au_") || n.starts_with("un_a") || n.starts_with("unins") || n == "msiexec.exe"
                })
        });
        if !busy {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(700));
    }
}

/// What the user should know before removing `p` by force.
pub fn warnings(p: &Program, programs: &[Program]) -> Vec<String> {
    let n = p.name.to_lowercase();
    let mut out = Vec::new();
    if n.contains("edge") && n.contains("microsoft") && !n.contains("webview") && !n.contains("update") {
        out.push("Microsoft Edge WebView2 Runtime stays installed: Widgets, Teams, Outlook and many other apps draw their windows with it.".into());
        if programs.iter().any(|q| q.name.to_lowercase().contains("edge update")) {
            out.push("Microsoft Edge Update stays too, because WebView2 updates through it. Windows Update may offer Edge again later.".into());
        }
    }
    if n.contains("webview2") {
        out.push("Widgets, Teams, Outlook, Clipchamp and many other apps need WebView2 and will stop working without it.".into());
    }
    if p.kind == Kind::System {
        out.push("Windows hides this entry: it is usually part of another program or a runtime other programs need.".into());
    }
    if ["runtime", "redistributable", "visual c++", ".net", "directx", "vc_redist", "framework"].iter().any(|w| n.contains(w)) {
        out.push("This looks like a runtime. Programs built on it will not start until it is installed again.".into());
    }
    if let Some(loc) = &p.location {
        let running = crate::system::processes().iter().filter(|q| crate::system::inside(&q.path, loc)).count();
        if running > 0 {
            out.push(format!("{running} running process{} from its folder will be closed.", if running == 1 { "" } else { "es" }));
        }
    }
    out
}

/// Force remove: optional restore point, close what runs from its folder,
/// then move every chosen item into quarantine. Blocks; call off the UI thread.
pub fn force_remove(p: &Program, items: &[Leftover], restore_point: bool) -> (Report, Option<String>) {
    let note = if restore_point {
        match crate::system::restore_point(&format!("Purge: before removing {}", p.name)) {
            Ok(()) => Some("Restore point created.".to_owned()),
            Err(e) => Some(format!("No restore point: {e}.")),
        }
    } else {
        None
    };
    for item in items.iter().filter(|i| i.what == What::Folder) {
        crate::system::kill_inside(&item.path);
    }
    if let Some(loc) = &p.location {
        crate::system::kill_inside(loc);
    }
    std::thread::sleep(std::time::Duration::from_millis(400));
    let report = crate::quarantine::store(crate::quarantine::Action::ForceRemove, &p.name, items);
    (report, note)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::programs::{Hive, Kind};

    fn prog(cmd: &str, installer: Installer) -> Program {
        Program {
            id: String::new(),
            key: "{11111111-2222-3333-4444-555555555555}".into(),
            hive: Hive::Machine64,
            name: "x".into(),
            version: String::new(),
            publisher: String::new(),
            installed: None,
            size: 0,
            location: None,
            uninstall: Some(cmd.into()),
            quiet_uninstall: None,
            icon: None,
            installer,
            kind: Kind::Program,
            extra_files: Vec::new(),
            builtin: false,
        }
    }

    #[test]
    fn msi_becomes_remove() {
        let (exe, args) = command(&prog("MsiExec.exe /I{aaaaaaaa-2222-3333-4444-555555555555}", Installer::Msi)).unwrap();
        assert_eq!(exe, "msiexec.exe");
        assert_eq!(args, "/X{AAAAAAAA-2222-3333-4444-555555555555}");
    }

    #[test]
    fn exe_split() {
        assert_eq!(command(&prog(r#""C:\a b\unins000.exe" /SILENT"#, Installer::Exe)).unwrap(), (r"C:\a b\unins000.exe".into(), "/SILENT".into()));
        assert_eq!(command(&prog(r"C:\Git\unins000.exe", Installer::Exe)).unwrap(), (r"C:\Git\unins000.exe".into(), String::new()));
    }
}

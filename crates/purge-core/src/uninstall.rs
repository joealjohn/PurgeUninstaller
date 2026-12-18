//! Running a program's own uninstaller.

use windows::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0};
use windows::Win32::System::Threading::{GetExitCodeProcess, INFINITE, WaitForSingleObject};
use windows::Win32::UI::Shell::{SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{PCWSTR, w};

use crate::programs::{Installer, Program, command_exe};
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

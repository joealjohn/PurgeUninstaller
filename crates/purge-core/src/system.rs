//! What is running, administrator rights, restore points and services.

use windows::Win32::Foundation::{CloseHandle, FILETIME, HANDLE};
use windows::Win32::Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation};
use windows::Win32::System::ProcessStatus::EnumProcesses;
use windows::Win32::System::Registry::{HKEY_LOCAL_MACHINE, KEY_READ};
use windows::Win32::System::Threading::{
    GetCurrentProcess, GetProcessTimes, OpenProcess, OpenProcessToken, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE,
    QueryFullProcessImageNameW, TerminateProcess,
};
use windows::core::PWSTR;

use crate::reg;

pub struct Proc {
    pub pid: u32,
    pub path: String,
    /// Creation time, 100 ns units since 1601.
    pub created: u64,
}

/// Every process whose image path Purge may read (all of the user's own;
/// services too when Purge runs as administrator).
pub fn processes() -> Vec<Proc> {
    let mut pids = vec![0u32; 4096];
    let mut got = 0u32;
    if unsafe { EnumProcesses(pids.as_mut_ptr(), (pids.len() * 4) as u32, &mut got) }.is_err() {
        return Vec::new();
    }
    pids.truncate(got as usize / 4);
    let mut out = Vec::new();
    for pid in pids.into_iter().filter(|&p| p > 4) {
        let Ok(h) = (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }) else { continue };
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = unsafe { QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len) }.is_ok();
        let (mut c, mut e, mut k, mut u) = (FILETIME::default(), FILETIME::default(), FILETIME::default(), FILETIME::default());
        let created = if unsafe { GetProcessTimes(h, &mut c, &mut e, &mut k, &mut u) }.is_ok() {
            ((c.dwHighDateTime as u64) << 32) | c.dwLowDateTime as u64
        } else {
            0
        };
        unsafe {
            let _ = CloseHandle(h);
        }
        if ok {
            out.push(Proc { pid, path: String::from_utf16_lossy(&buf[..len as usize]), created });
        }
    }
    out
}

/// Now, in the units of `Proc::created`.
pub fn now_filetime() -> u64 {
    let ft = unsafe { windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime() };
    ((ft.dwHighDateTime as u64) << 32) | ft.dwLowDateTime as u64
}

/// True when `path` is `dir` or inside it (case-insensitive).
pub fn inside(path: &str, dir: &str) -> bool {
    let (p, d) = (path.to_lowercase(), dir.to_lowercase());
    let d = d.trim_end_matches('\\');
    !d.is_empty() && (p == d || p.starts_with(&format!("{d}\\")))
}

/// Ends every process running from inside `dir`. Returns how many were ended.
pub fn kill_inside(dir: &str) -> usize {
    let me = std::process::id();
    let mut n = 0;
    for p in processes() {
        if p.pid != me && inside(&p.path, dir) {
            if let Ok(h) = unsafe { OpenProcess(PROCESS_TERMINATE, false, p.pid) } {
                if unsafe { TerminateProcess(h, 1) }.is_ok() {
                    n += 1;
                }
                unsafe {
                    let _ = CloseHandle(h);
                }
            }
        }
    }
    n
}

pub fn is_elevated() -> bool {
    unsafe {
        let mut token = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_err() {
            return false;
        }
        let mut e = TOKEN_ELEVATION::default();
        let mut len = 0u32;
        let ok = GetTokenInformation(token, TokenElevation, Some((&mut e as *mut TOKEN_ELEVATION).cast()), size_of::<TOKEN_ELEVATION>() as u32, &mut len).is_ok();
        let _ = CloseHandle(token);
        ok && e.TokenIsElevated != 0
    }
}

/// Starts Purge again as administrator. True when the new copy started
/// (the caller then closes this one).
pub fn relaunch_elevated() -> bool {
    use windows::Win32::UI::Shell::{SHELLEXECUTEINFOW, ShellExecuteExW};
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    use windows::core::{PCWSTR, w};
    let Ok(exe) = std::env::current_exe() else { return false };
    let file = crate::wide(&exe.to_string_lossy());
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        lpVerb: w!("runas"),
        lpFile: PCWSTR(file.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    unsafe { ShellExecuteExW(&mut info) }.is_ok()
}

/// Asks System Restore for a restore point. Needs administrator rights and
/// System Restore turned on for the system drive; Windows also skips the
/// point when one was made in the last 24 hours, and says so as success.
pub fn restore_point(description: &str) -> Result<(), String> {
    use windows::Win32::System::Restore::{APPLICATION_UNINSTALL, BEGIN_SYSTEM_CHANGE, END_SYSTEM_CHANGE, RESTOREPOINTINFOW, SRSetRestorePointW, STATEMGRSTATUS};
    if !is_elevated() {
        return Err("needs administrator rights".into());
    }
    let mut info = RESTOREPOINTINFOW { dwEventType: BEGIN_SYSTEM_CHANGE, dwRestorePtType: APPLICATION_UNINSTALL, llSequenceNumber: 0, ..Default::default() };
    let mut desc = [0u16; 256];
    for (dst, src) in desc.iter_mut().zip(description.encode_utf16().take(63)) {
        *dst = src;
    }
    info.szDescription = desc;
    let mut status = STATEMGRSTATUS::default();
    if !unsafe { SRSetRestorePointW(&info, &mut status) }.as_bool() {
        return Err(match status.nStatus.0 {
            1058 => "System Restore is turned off".into(),
            s => reg::win_text(s),
        });
    }
    let end = RESTOREPOINTINFOW { dwEventType: END_SYSTEM_CHANGE, dwRestorePtType: APPLICATION_UNINSTALL, llSequenceNumber: status.llSequenceNumber, ..Default::default() };
    let mut s2 = STATEMGRSTATUS::default();
    let _ = unsafe { SRSetRestorePointW(&end, &mut s2) };
    Ok(())
}

pub struct Service {
    /// The key name under `Services`, which `sc` takes.
    pub name: String,
    pub display: String,
    /// The executable or driver file, resolved to a full path when it can be.
    pub image: Option<String>,
}

/// Services and drivers, from `HKLM\SYSTEM\CurrentControlSet\Services`.
pub fn services() -> Vec<Service> {
    let Some(base) = reg::open(HKEY_LOCAL_MACHINE, r"SYSTEM\CurrentControlSet\Services", KEY_READ) else { return Vec::new() };
    let windir = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    let mut out = Vec::new();
    for (name, _) in base.subkeys() {
        let Some(k) = base.open(&name, KEY_READ) else { continue };
        let image = k.string("ImagePath").map(|raw| {
            let raw = raw.trim().trim_start_matches(r"\??\");
            let raw = if raw.to_lowercase().starts_with(r"\systemroot\") { format!("{windir}{}", &raw[11..]) } else { raw.to_owned() };
            let raw = if raw.to_lowercase().starts_with(r"system32\") { format!(r"{windir}\{raw}") } else { raw };
            crate::shell::exe_from_command(&raw).unwrap_or(raw)
        });
        out.push(Service { display: k.string("DisplayName").unwrap_or_default(), name, image });
    }
    out
}

/// Stops a service and waits up to ten seconds for it.
pub fn stop_service(name: &str) {
    let _ = crate::shell::hidden("sc.exe", &["stop", name]);
    for _ in 0..20 {
        let out = crate::shell::hidden("sc.exe", &["query", name]).unwrap_or_default();
        if !out.contains("RUNNING") && !out.contains("PENDING") {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
}

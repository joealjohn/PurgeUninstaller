//! Purge's system side: what is installed, how to remove it, and what
//! removed programs left behind. No UI code lives here.

pub mod disk;
pub mod games;
pub mod icon;
pub mod leftovers;
pub mod programs;
pub mod quarantine;
pub mod reg;
pub mod shell;
pub mod startup;
pub mod store;
pub mod system;
pub mod uninstall;

pub(crate) fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

pub(crate) fn from_wide(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

/// `%VAR%` references expanded, as Explorer would.
pub(crate) fn expand(s: &str) -> String {
    if !s.contains('%') {
        return s.to_owned();
    }
    use windows::Win32::System::Environment::ExpandEnvironmentStringsW;
    let w = wide(s);
    let mut out = vec![0u16; 2048];
    let n = unsafe { ExpandEnvironmentStringsW(windows::core::PCWSTR(w.as_ptr()), Some(&mut out)) } as usize;
    if n == 0 || n > out.len() { s.to_owned() } else { from_wide(&out[..n]) }
}

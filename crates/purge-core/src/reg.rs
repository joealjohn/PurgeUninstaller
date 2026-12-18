//! Thin, read-only registry helpers.

use windows::Win32::Foundation::{ERROR_MORE_DATA, ERROR_SUCCESS, FILETIME};
use windows::Win32::System::Registry::{
    HKEY, REG_DWORD, REG_EXPAND_SZ, REG_SAM_FLAGS, REG_SZ, REG_VALUE_TYPE, RegCloseKey, RegEnumKeyExW, RegOpenKeyExW,
    RegQueryValueExW,
};
use windows::core::{PCWSTR, PWSTR};

use crate::{expand, from_wide, wide};

/// An open key, closed on drop.
pub struct Key(HKEY);

impl Drop for Key {
    fn drop(&mut self) {
        unsafe {
            let _ = RegCloseKey(self.0);
        }
    }
}

pub fn open(root: HKEY, path: &str, access: REG_SAM_FLAGS) -> Option<Key> {
    let w = wide(path);
    let mut key = HKEY::default();
    (unsafe { RegOpenKeyExW(root, PCWSTR(w.as_ptr()), None, access, &mut key) } == ERROR_SUCCESS).then_some(Key(key))
}

impl Key {
    /// Sub-key names with their last-write times.
    pub fn subkeys(&self) -> Vec<(String, FILETIME)> {
        let mut out = Vec::new();
        let mut name = [0u16; 256];
        for index in 0.. {
            let mut len = name.len() as u32;
            let mut time = FILETIME::default();
            let r = unsafe { RegEnumKeyExW(self.0, index, Some(PWSTR(name.as_mut_ptr())), &mut len, None, None, None, Some(&mut time)) };
            if r == ERROR_MORE_DATA {
                continue; // a name over 255 characters is not a valid key name; skip it
            }
            if r != ERROR_SUCCESS {
                break;
            }
            out.push((String::from_utf16_lossy(&name[..len as usize]), time));
        }
        out
    }

    pub fn open(&self, sub: &str, access: REG_SAM_FLAGS) -> Option<Key> {
        open(self.0, sub, access)
    }

    /// A string value, `%VAR%`s expanded, trimmed; `None` when missing or empty.
    pub fn string(&self, name: &str) -> Option<String> {
        let w = wide(name);
        let mut kind = REG_VALUE_TYPE::default();
        let mut len = 0u32;
        if unsafe { RegQueryValueExW(self.0, PCWSTR(w.as_ptr()), None, Some(&mut kind), None, Some(&mut len)) } != ERROR_SUCCESS
            || (kind != REG_SZ && kind != REG_EXPAND_SZ)
            || len == 0
        {
            return None;
        }
        let mut buf = vec![0u16; len as usize / 2 + 1];
        let mut len = (buf.len() * 2) as u32;
        if unsafe { RegQueryValueExW(self.0, PCWSTR(w.as_ptr()), None, None, Some(buf.as_mut_ptr().cast()), Some(&mut len)) } != ERROR_SUCCESS {
            return None;
        }
        let s = from_wide(&buf);
        let s = if kind == REG_EXPAND_SZ { expand(&s) } else { s };
        let s = s.trim();
        (!s.is_empty()).then(|| s.to_owned())
    }

    pub fn dword(&self, name: &str) -> Option<u32> {
        let w = wide(name);
        let mut kind = REG_VALUE_TYPE::default();
        let mut v = 0u32;
        let mut len = 4u32;
        let r = unsafe { RegQueryValueExW(self.0, PCWSTR(w.as_ptr()), None, Some(&mut kind), Some((&mut v as *mut u32).cast()), Some(&mut len)) };
        (r == ERROR_SUCCESS && kind == REG_DWORD).then_some(v)
    }
}

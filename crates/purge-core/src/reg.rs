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

// ---- writing, and keys named by full path ----

use windows::Win32::System::Registry::{
    HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_ALL_ACCESS, KEY_READ, KEY_SET_VALUE, KEY_WOW64_64KEY, REG_OPTION_NON_VOLATILE,
    RegCreateKeyExW, RegDeleteTreeW, RegDeleteKeyExW, RegDeleteValueW, RegEnumValueW, RegSetValueExW,
};

/// `HKCU\…` / `HKLM\…` split into its root and the rest. Purge always uses
/// the 64-bit view and names 32-bit keys by their `WOW6432Node` path.
pub fn split(path: &str) -> Option<(HKEY, &str)> {
    let (root, rest) = path.split_once('\\')?;
    let root = match root.to_ascii_uppercase().as_str() {
        "HKCU" | "HKEY_CURRENT_USER" => HKEY_CURRENT_USER,
        "HKLM" | "HKEY_LOCAL_MACHINE" => HKEY_LOCAL_MACHINE,
        _ => return None,
    };
    Some((root, rest))
}

pub fn open_path(path: &str, access: REG_SAM_FLAGS) -> Option<Key> {
    let (root, rest) = split(path)?;
    open(root, rest, REG_SAM_FLAGS(access.0 | KEY_WOW64_64KEY.0))
}

pub fn exists(path: &str) -> bool {
    open_path(path, KEY_READ).is_some()
}

/// Every value of a key: (name, type, raw data).
impl Key {
    pub fn values(&self) -> Vec<(String, u32, Vec<u8>)> {
        let mut out = Vec::new();
        let mut name = vec![0u16; 16384];
        let mut data = vec![0u8; 64 * 1024];
        for index in 0.. {
            let mut name_len = name.len() as u32;
            let mut data_len = data.len() as u32;
            let mut kind = 0u32;
            let r = unsafe {
                RegEnumValueW(self.0, index, Some(PWSTR(name.as_mut_ptr())), &mut name_len, None, Some(&mut kind), Some(data.as_mut_ptr()), Some(&mut data_len))
            };
            if r == ERROR_MORE_DATA {
                continue;
            }
            if r != ERROR_SUCCESS {
                break;
            }
            out.push((String::from_utf16_lossy(&name[..name_len as usize]), kind, data[..data_len as usize].to_vec()));
        }
        out
    }

    /// The default (unnamed) or a named string value, not expanded.
    pub fn raw_string(&self, name: &str) -> Option<String> {
        self.values().into_iter().find(|(n, k, _)| n.eq_ignore_ascii_case(name) && (*k == REG_SZ.0 || *k == REG_EXPAND_SZ.0)).map(|(_, _, d)| {
            let w: Vec<u16> = d.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
            from_wide(&w)
        })
    }
}

/// Decodes a REG_SZ / REG_EXPAND_SZ payload.
pub fn decode_string(kind: u32, data: &[u8]) -> Option<String> {
    if kind != REG_SZ.0 && kind != REG_EXPAND_SZ.0 {
        return None;
    }
    let w: Vec<u16> = data.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
    let s = from_wide(&w);
    Some(if kind == REG_EXPAND_SZ.0 { expand(&s) } else { s })
}

/// Deletes a key and everything under it.
pub fn delete_tree(path: &str) -> Result<(), String> {
    let (root, rest) = split(path).ok_or("not a registry path")?;
    let (parent, leaf) = rest.rsplit_once('\\').ok_or("cannot delete a top-level key")?;
    let p = open(root, parent, REG_SAM_FLAGS(KEY_ALL_ACCESS.0 | KEY_WOW64_64KEY.0)).ok_or_else(|| access_text(path))?;
    let w = wide(leaf);
    let r = unsafe { RegDeleteTreeW(p.0, PCWSTR(w.as_ptr())) };
    if r != ERROR_SUCCESS {
        return Err(win_text(r.0));
    }
    let r = unsafe { RegDeleteKeyExW(p.0, PCWSTR(w.as_ptr()), KEY_WOW64_64KEY.0, None) };
    if r != ERROR_SUCCESS && r.0 != 2 {
        return Err(win_text(r.0));
    }
    Ok(())
}

pub fn delete_value(path: &str, name: &str) -> Result<(), String> {
    let k = open_path(path, KEY_SET_VALUE).ok_or_else(|| access_text(path))?;
    let w = wide(name);
    let r = unsafe { RegDeleteValueW(k.0, PCWSTR(w.as_ptr())) };
    if r == ERROR_SUCCESS { Ok(()) } else { Err(win_text(r.0)) }
}

/// Writes a value back (creating the key), as it was read by `values`.
pub fn set_value(path: &str, name: &str, kind: u32, data: &[u8]) -> Result<(), String> {
    let (root, rest) = split(path).ok_or("not a registry path")?;
    let w = wide(rest);
    let mut key = HKEY::default();
    let r = unsafe {
        RegCreateKeyExW(root, PCWSTR(w.as_ptr()), None, PCWSTR::null(), REG_OPTION_NON_VOLATILE, REG_SAM_FLAGS(KEY_SET_VALUE.0 | KEY_WOW64_64KEY.0), None, &mut key, None)
    };
    if r != ERROR_SUCCESS {
        return Err(win_text(r.0));
    }
    let key = Key(key);
    let n = wide(name);
    let r = unsafe { RegSetValueExW(key.0, PCWSTR(n.as_ptr()), None, REG_VALUE_TYPE(kind), Some(data)) };
    if r == ERROR_SUCCESS { Ok(()) } else { Err(win_text(r.0)) }
}

fn access_text(path: &str) -> String {
    if path.to_ascii_uppercase().starts_with("HKLM") { "Needs administrator rights".into() } else { "Key not found".into() }
}

/// A Win32 error code as Windows words it.
pub fn win_text(code: u32) -> String {
    match code {
        5 => "Needs administrator rights".into(),
        2 | 3 => "Already gone".into(),
        32 => "In use by a running program".into(),
        _ => windows::core::Error::from_hresult(windows::Win32::Foundation::WIN32_ERROR(code).to_hresult()).message().trim().to_owned(),
    }
}

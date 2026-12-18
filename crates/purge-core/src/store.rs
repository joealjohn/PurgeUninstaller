//! Microsoft Store and built-in Windows apps (MSIX/AppX packages), through
//! Windows' own PackageManager. Removing one never goes to quarantine (a
//! package cannot be held); it can be installed again from the Store.

use std::path::Path;

use windows::ApplicationModel::PackageSignatureKind;
use windows::Management::Deployment::{PackageManager, RemovalOptions};
use windows::core::HSTRING;

use crate::programs::{Hive, Installer, Kind, Program};

/// The current user's apps: no frameworks, resource packs or stubs.
pub fn list() -> Vec<Program> {
    let Ok(pm) = PackageManager::new() else { return Vec::new() };
    let Ok(all) = pm.FindPackagesByUserSecurityId(&HSTRING::new()) else { return Vec::new() };
    let mut out = Vec::new();
    for p in all {
        if p.IsFramework().unwrap_or(true) || p.IsResourcePackage().unwrap_or(true) || p.IsStub().unwrap_or(false) {
            continue;
        }
        let Ok(id) = p.Id() else { continue };
        let full = id.FullName().map(|s| s.to_string_lossy()).unwrap_or_default();
        let name = p.DisplayName().map(|s| s.to_string_lossy()).unwrap_or_default();
        // Packages with no display name, or a resource reference that did
        // not resolve, are system plumbing.
        if name.is_empty() || name.starts_with("ms-resource:") || full.is_empty() {
            continue;
        }
        let v = id.Version().ok();
        let mut location = p.InstalledPath().ok().map(|s| s.to_string_lossy()).filter(|s| !s.is_empty());
        // Games from the Xbox app and PC Game Pass ship a MicrosoftGame.config;
        // their WindowsApps folder is a junction to the real one (C:\XboxGames\…).
        let game = location.as_deref().is_some_and(|l| Path::new(l).join("MicrosoftGame.config").is_file());
        if game && let Some(real) = location.as_deref().and_then(|l| std::fs::canonicalize(l).ok()) {
            let real = real.to_string_lossy();
            location = Some(real.strip_prefix(r"\\?\").unwrap_or(&real).to_owned());
        }
        let builtin = matches!(p.SignatureKind(), Ok(PackageSignatureKind::System));
        let installed = p.InstalledDate().ok().filter(|d| d.universal_time > 0).map(|d| crate::programs::civil(d.universal_time / 10_000_000 / 86_400 - 134_774));
        let logo = location.as_deref().and_then(app_list_logo).or_else(|| p.Logo().ok().and_then(|u| u.AbsoluteUri().ok()).and_then(|u| logo_file(&u.to_string_lossy())));
        out.push(Program {
            id: format!("Store\\{full}"),
            key: full,
            hive: Hive::Store,
            name,
            version: v.map(|v| format!("{}.{}.{}.{}", v.Major, v.Minor, v.Build, v.Revision)).unwrap_or_default(),
            publisher: p.PublisherDisplayName().map(|s| s.to_string_lossy()).unwrap_or_default(),
            installed,
            size: 0,
            location,
            uninstall: id.FamilyName().ok().map(|s| s.to_string_lossy()),
            quiet_uninstall: None,
            icon: logo.map(|l| (l, 0)),
            installer: Installer::Store,
            kind: if game { Kind::Game } else { Kind::Store },
            extra_files: Vec::new(),
            builtin,
        });
    }
    out.sort_by_cached_key(|p| p.name.to_lowercase());
    out
}

/// The logo file a `file:///…` URI names. Packages ship scaled variants
/// (`Logo.scale-200.png`) instead of the plain name; the closest is taken.
fn logo_file(uri: &str) -> Option<String> {
    let raw = uri.strip_prefix("file:///")?;
    let mut path = String::new();
    let b = raw.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(v) = u8::from_str_radix(&raw[i + 1..i + 3], 16) {
                path.push(v as char);
                i += 3;
                continue;
            }
        }
        path.push(b[i] as char);
        i += 1;
    }
    best_variant(&path.replace('/', "\\"))
}

/// The file for an asset a manifest names: the name itself, or the closest of
/// the variants packages ship in its place (`Logo.targetsize-48.png`,
/// `Logo.scale-200.png`). Dark-theme list icons (`altform-unplated`) win.
fn best_variant(path: &str) -> Option<String> {
    let p = Path::new(path);
    let (dir, stem, ext) = (p.parent()?, p.file_stem()?.to_string_lossy().to_lowercase(), p.extension()?.to_string_lossy().to_lowercase());
    let mut best: Option<(i32, String)> = None;
    for e in std::fs::read_dir(dir).ok()?.flatten() {
        let f = e.file_name().to_string_lossy().to_lowercase();
        if !(f == format!("{stem}.{ext}") || f.starts_with(&format!("{stem}.")) && f.ends_with(&format!(".{ext}"))) {
            continue;
        }
        if f.contains("contrast") || f.contains("lightunplated") {
            continue;
        }
        let mut score = match () {
            _ if f.contains("targetsize-48") => 40,
            _ if f.contains("targetsize-64") => 38,
            _ if f.contains("targetsize-32") => 36,
            _ if f.contains("targetsize-96") => 34,
            _ if f.contains("targetsize-256") => 30,
            _ if f.contains("targetsize") => 20,
            _ if f.contains("scale-200") => 15,
            _ if f.contains("scale-150") => 14,
            _ if f.contains("scale-400") => 13,
            _ if f.contains("scale-100") => 12,
            _ => 10,
        };
        if f.contains("altform-unplated") {
            score += 1;
        }
        if best.as_ref().is_none_or(|(s, _)| score > *s) {
            best = Some((score, e.path().to_string_lossy().into_owned()));
        }
    }
    best.map(|(_, p)| p)
}

/// The icon Windows shows for the app in Start and Settings: the first
/// `Square44x44Logo` its manifest names (the Store logo is often a placeholder).
fn app_list_logo(install: &str) -> Option<String> {
    let text = std::fs::read_to_string(Path::new(install).join("AppxManifest.xml")).ok()?;
    let at = text.find("Square44x44Logo=\"")? + "Square44x44Logo=\"".len();
    let rel = &text[at..at + text[at..].find('"')?];
    best_variant(&Path::new(install).join(rel.replace('/', "\\")).to_string_lossy())
}

/// Removes an app for this user, or for every user and from the image new
/// accounts get when Purge runs as administrator. Blocks; call off the UI thread.
pub fn remove(full_name: &str, family: Option<&str>, all_users: bool) -> Result<(), String> {
    let pm = PackageManager::new().map_err(|e| e.message())?;
    let options = if all_users { RemovalOptions::RemoveForAllUsers } else { RemovalOptions::None };
    let op = pm.RemovePackageWithOptionsAsync(&HSTRING::from(full_name), options).map_err(|e| e.message())?;
    match op.join() {
        Ok(r) => {
            let code = r.ExtendedErrorCode().map(|c| c.0).unwrap_or(0);
            if code < 0 {
                return Err(r.ErrorText().map(|s| s.to_string_lossy()).unwrap_or_else(|_| format!("error 0x{code:08X}")));
            }
        }
        Err(e) => return Err(e.message().trim().to_owned()),
    }
    if all_users && let Some(f) = family {
        // So new accounts do not get it again; harmless when it was not provisioned.
        if let Ok(op) = pm.DeprovisionPackageForAllUsersAsync(&HSTRING::from(f)) {
            let _ = op.join();
        }
    }
    Ok(())
}

/// The WSL distributions whose Linux disk lives inside this package's data
/// folder: removing the package deletes them, files and all.
pub fn wsl_distros(family: &str) -> Vec<String> {
    let lxss = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Lxss";
    let Some(root) = crate::reg::open_path(lxss, windows::Win32::System::Registry::KEY_READ) else { return Vec::new() };
    let family = family.to_lowercase();
    root.subkeys()
        .into_iter()
        .filter_map(|(id, _)| {
            let k = crate::reg::open_path(&format!(r"{lxss}\{id}"), windows::Win32::System::Registry::KEY_READ)?;
            let base = k.string("BasePath")?.to_lowercase();
            let pkg = k.string("PackageFamilyName").unwrap_or_default().to_lowercase();
            (pkg == family || base.contains(&format!(r"\packages\{family}\"))).then(|| k.string("DistributionName").unwrap_or(id))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    /// Store logos decode with red and blue the right way round: the
    /// Narrator extensions ship Windows' blue placeholder box.
    #[test]
    #[ignore = "reads this PC's installed packages"]
    fn logos_decode_in_true_colour() {
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
        }
        let apps = super::list();
        let mut checked = 0;
        for p in apps.iter().filter(|p| p.name.starts_with("Narrator Extension")) {
            let (file, _) = p.icon.clone().expect("logo file");
            let img = crate::icon::extract(&file, 0, 32).expect("decodes");
            let (mut r, mut b) = (0u64, 0u64);
            for px in img.rgba.chunks_exact(4).filter(|px| px[3] > 200) {
                r += px[0] as u64;
                b += px[2] as u64;
            }
            println!("{}: {file} red {r} blue {b}", p.name);
            assert!(b > r, "{} decodes orange: red and blue swapped", p.name);
            checked += 1;
        }
        for p in apps.iter().take(95) {
            println!("{} -> {:?}", p.name, p.icon.as_ref().map(|i| i.0.rsplit('\\').next().unwrap_or_default().to_owned()));
        }
        assert!(checked > 0);
    }
}

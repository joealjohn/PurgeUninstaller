//! Purge's few settings, kept in `%LOCALAPPDATA%\Purge\settings.ini`.

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    /// Days quarantine keeps items before emptying them; 0 = until emptied by hand.
    pub keep_days: u64,
    pub scan_after_uninstall: bool,
    pub restore_point: bool,
    pub scan_registry: bool,
    pub show_system: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self { keep_days: 30, scan_after_uninstall: true, restore_point: true, scan_registry: true, show_system: true }
    }
}

fn file() -> std::path::PathBuf {
    purge_core::quarantine::home().join("settings.ini")
}

impl Settings {
    pub fn load() -> Self {
        let mut s = Self::default();
        let text = std::fs::read_to_string(file()).unwrap_or_default();
        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else { continue };
            let (k, v) = (k.trim(), v.trim());
            let on = v == "1" || v.eq_ignore_ascii_case("true");
            match k {
                "keep_days" => s.keep_days = v.parse().unwrap_or(s.keep_days),
                "scan_after_uninstall" => s.scan_after_uninstall = on,
                "restore_point" => s.restore_point = on,
                "scan_registry" => s.scan_registry = on,
                "show_system" => s.show_system = on,
                _ => {}
            }
        }
        s
    }

    pub fn save(&self) {
        let b = |v: bool| if v { 1 } else { 0 };
        let text = format!(
            "keep_days={}\nscan_after_uninstall={}\nrestore_point={}\nscan_registry={}\nshow_system={}\n",
            self.keep_days,
            b(self.scan_after_uninstall),
            b(self.restore_point),
            b(self.scan_registry),
            b(self.show_system)
        );
        let _ = std::fs::create_dir_all(purge_core::quarantine::home());
        let _ = std::fs::write(file(), text);
    }
}

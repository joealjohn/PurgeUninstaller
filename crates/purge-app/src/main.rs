#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod settings;
mod theme;
mod widgets;

use eframe::egui;

fn main() {
    std::panic::set_hook(Box::new(|info| {
        let path = std::env::temp_dir().join("purge-crash.log");
        let _ = std::fs::write(path, format!("{info}\n\n{}", std::backtrace::Backtrace::force_capture()));
    }));

    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Purge")
        .with_icon(std::sync::Arc::new(egui::IconData { rgba: theme::ICON_64.to_vec(), width: 64, height: 64 }))
        .with_inner_size([1280.0, 800.0])
        .with_min_inner_size([900.0, 560.0])
        // Our own title bar, as Veyron draws its own.
        .with_decorations(false)
        .with_resizable(true);
    if let Some((pos, size)) = first_placement() {
        viewport = viewport.with_position(pos).with_inner_size(size);
    }
    // eframe draws only on input or when a worker asks (request_repaint):
    // no frames, and no CPU, while idle.
    let options = eframe::NativeOptions { viewport, ..Default::default() };
    let _ = eframe::run_native(
        "Purge",
        options,
        Box::new(|cc| {
            theme::apply(&cc.egui_ctx);
            Ok(Box::new(app::App::new(&cc.egui_ctx)))
        }),
    );
}

/// Where the window first opens (from Veyron): 1280 x 800 points, shrunk to
/// fit the primary monitor's work area (taskbar excluded) with a margin, and
/// centred there, so a scaled laptop screen never cuts it off.
fn first_placement() -> Option<([f32; 2], [f32; 2])> {
    use windows::Win32::Foundation::RECT;
    use windows::Win32::Graphics::Gdi::{GetDC, GetDeviceCaps, LOGPIXELSY, ReleaseDC};
    use windows::Win32::UI::WindowsAndMessaging::{SPI_GETWORKAREA, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW};
    let mut work = RECT::default();
    let dpi = unsafe {
        SystemParametersInfoW(SPI_GETWORKAREA, 0, Some(&mut work as *mut RECT as *mut _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)).ok()?;
        let dc = GetDC(None);
        let dpi = GetDeviceCaps(Some(dc), LOGPIXELSY);
        ReleaseDC(None, dc);
        dpi
    };
    let scale = if dpi > 0 { dpi as f32 / 96.0 } else { 1.0 };
    let (left, top) = (work.left as f32 / scale, work.top as f32 / scale);
    let (ww, wh) = ((work.right - work.left) as f32 / scale, (work.bottom - work.top) as f32 / scale);
    if ww < 200.0 || wh < 200.0 {
        return None;
    }
    let w = 1280.0f32.min(ww - 48.0).max(900.0f32.min(ww));
    let h = 800.0f32.min(wh - 48.0).max(560.0f32.min(wh));
    Some(([left + ((ww - w) / 2.0).max(0.0), top + ((wh - h) / 2.0).max(0.0)], [w, h]))
}

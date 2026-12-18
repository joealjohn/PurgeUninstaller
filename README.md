# Purge

A free uninstaller for Windows, written in Rust. It removes programs and
games, then (next builds) finds what they left behind — including leftovers
of programs that were uninstalled long ago — and cleans them into a
quarantine you can undo.

Free: no Pro tier, ads, bundled offers or tracking.

## Build

    cargo build --release

The exe is `target\release\purge.exe` (one file, no installer).

## Layout

- `crates/purge-core` — Windows side: installed programs (registry), icons,
  running uninstallers. No UI.
- `crates/purge-app` — the window (egui), styled with Veyron's theme.

## Resource use

Measured on the release build (Windows 11, 1600 x 960 window):

- CPU while idle: about 0 %. The window only redraws on input or when a
  background job finishes, capped at 60 frames a second.
- Memory: about 11 MB working set once the list is up (start-up memory is
  returned to Windows, as Veyron does). Most of the committed memory belongs
  to the OpenGL driver.

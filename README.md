<p align="center">
  <img src="assets/purge-256.png" width="96" alt="Purge logo">
</p>

<h1 align="center">Purge</h1>

<p align="center">
  A free, light uninstaller for Windows 10 and Windows 11, written in Rust.<br>
  It removes programs, games and Store apps, then finds what they left behind, including leftovers
  of programs uninstalled long ago, and cleans them into a quarantine you can undo.
</p>

<p align="center">
  <img src="docs/images/programs.png" alt="Purge's Programs page with a program selected">
</p>

## Why Purge

- **Free, for good.** No Pro tier, no ads, no bundled offers, no accounts and no tracking. Nothing leaves your PC.
- **Finds what others miss.** The leftover scan compares every folder, registry key, shortcut, startup entry, service and uninstall entry against what is installed and running, and lists only what nothing owns.
- **Nothing is lost by mistake.** Everything Purge removes goes into a quarantine first. Restore puts it back where it was, from History, for as long as you choose to keep it (30 days by default).
- **Never refuses an uninstall.** Programs whose uninstaller refuses or is missing, Microsoft Edge included, can be force removed. Purge warns you about what depends on them and can create a restore point first.
- **Light.** About 20 MB of memory and 0 % CPU while idle. One native window (egui and OpenGL), no browser engine, no .NET, one executable of about 6 MB.

## Features

| | |
|---|---|
| **Programs** | Every installed program, for this user and machine-wide, 64- and 32-bit, with icons, sizes, versions and dates. Hidden system components in their own group. Search by name, publisher or folder. |
| **Uninstall** | Runs the program's own uninstaller, waits for it and every copy it starts, then scans for what it left behind. Safe leftovers come ticked. |
| **Force remove** | Skips the uninstaller: closes the program, then moves its folders, registry keys, shortcuts, startup entries and services into quarantine. Warns about dependencies (WebView2 for Edge, runtimes, running processes) and can create a restore point. |
| **Leftovers** | A whole-PC scan for leftovers of programs that are gone: empty and orphaned folders, dead shortcuts, startup entries and App Paths that point to missing programs, uninstall entries with nothing behind them, old temporary files, and unused registry keys. Each item is rated **Safe** (provably dead) or **Review** (may hold settings or saves). |
| **Clean all junk** | One click moves every Safe item into quarantine. Review items are never touched. |
| **Games** | Steam, Epic Games and Xbox app / PC Game Pass games, with their real sizes. |
| **Store apps** | Microsoft Store and built-in Windows apps, removed through Windows' own package manager. WSL Linux distributions need an extra confirmation, because removing one deletes its files. |
| **Startup** | Every start-up entry with its publisher; switch it on or off, or remove it. Entries that point to missing programs are flagged. |
| **History** | Every uninstall, clean and removal, with Restore and Delete for what is held in quarantine. |

## Screenshots

| Leftovers | Store apps |
|---|---|
| ![Leftovers page with Safe items ticked](docs/images/leftovers.png) | ![Store apps page](docs/images/store.png) |

| Games | Startup |
|---|---|
| ![Games page](docs/images/games.png) | ![Startup page](docs/images/startup.png) |

| History | Settings |
|---|---|
| ![History page with quarantined operations](docs/images/history.png) | ![Settings page](docs/images/settings.png) |

## How the leftover scan decides

Purge builds an index of everything that is in use: installed programs and Store apps (names, publishers, folders), running processes, services, start-up entries, working shortcuts and Steam libraries. A folder or key is only listed when nothing in that index owns it.

- **Safe:** empty folders, shortcuts and start-up entries to files that no longer exist, uninstall entries whose program is gone, temporary files older than a day.
- **Review:** folders and keys that still hold data. They may be settings or saves you want to keep, so they are never selected for you.
- **Never shown:** Windows, its features and shared runtimes, OEM tools, and any folder something wrote to in the last day.

## Quarantine

Removed files move to `%LOCALAPPDATA%\Purge\Quarantine` (or `<drive>:\$Purge.Quarantine` for other drives), which is instant and takes no extra space. Registry keys are exported before they are deleted. History restores either. Quarantine is emptied after the number of days set in Settings, or when you empty it yourself.

Store apps are the one exception: Windows deletes their data when they are removed, so they cannot be held in quarantine. Purge says so before removing one.

## Install

From the [latest release](../../releases/latest), download either:

- `Purge_<version>_x64.exe`: portable. Run it directly; nothing to install.
- `Purge_<version>_x64.zip`: the same exe with the licence and this README.

`SHA256SUMS.txt` has the checksums of both.

Purge asks for administrator rights when it starts, because Program Files, ProgramData, machine-wide registry keys, services and restore points need them.

**Requirements:** Windows 10 or Windows 11, x64, and a graphics driver with OpenGL 2 or later.

## Build from source

Requires Rust (stable, 2024 edition) and the MSVC toolchain.

```powershell
cargo build --release
```

```powershell
cargo test --workspace
```

The workspace has two crates:

- `crates/purge-core`: everything on the Windows side, with no UI. Installed programs, Store apps and games, icons, uninstallers, the leftover scan, quarantine, start-up entries and services.
- `crates/purge-app`: the egui window and its pages, styled with [Veyron](https://github.com/joealjohn/Veyron)'s theme.

The app icon is drawn by `tools\make-icon.ps1`, which writes the files in `assets`.

```powershell
.\tools\package.ps1
```

`package.ps1` builds the release and writes the release assets to `dist`: `Purge_<version>_x64.exe`, `Purge_<version>_x64.zip` and `SHA256SUMS.txt`.

## Releasing

Releases are built and published by GitHub Actions ([`.github/workflows/release.yml`](.github/workflows/release.yml)):

1. Set the new version in `Cargo.toml` (`[workspace.package] version`). The exe's version information is taken from it.
2. Add a `## [x.y.z] - YYYY-MM-DD` section at the top of [`CHANGELOG.md`](CHANGELOG.md). It becomes the release notes.
3. Commit, then tag and push:

   ```powershell
   git tag -a vx.y.z -m "Purge x.y.z"
   ```

   ```powershell
   git push origin main vx.y.z
   ```

The workflow checks that the tag, `Cargo.toml` and `CHANGELOG.md` agree, then runs the tests, builds the package and publishes the release.

## Acknowledgements

- [egui / eframe](https://github.com/emilk/egui): the window, widgets and tables.
- [windows-rs](https://github.com/microsoft/windows-rs): Rust bindings for the Windows APIs behind every reading and action.
- [glow, glutin, winit](https://github.com/rust-windowing): OpenGL drawing and the native window.
- [Veyron](https://github.com/joealjohn/Veyron): the look, the theme and the low-memory habits.

## Licence

Purge is released under the [MIT Licence](LICENSE).

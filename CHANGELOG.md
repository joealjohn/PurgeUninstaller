# Changelog

Each version's section becomes its GitHub release notes. When releasing, add a
section headed `## [x.y.z] - YYYY-MM-DD` at the top, set the same version in
`Cargo.toml`, then push the tag `vx.y.z` (see "Releasing" in the README).

## [0.1.0] - 2026-12-18

The first release of Purge, a free, light uninstaller for Windows 10 and Windows 11.

### Highlights

- **Free for good:** no Pro tier, ads, bundled offers, accounts or tracking.
- **Leftover scan:** compares every folder, registry key, shortcut, startup entry, service and uninstall entry against what is installed and running, including leftovers of programs uninstalled long ago.
- **Quarantine you can undo:** everything removed is held first and can be restored from History.
- **Light:** about 20 MB of memory and 0 % CPU while idle; one executable of about 6 MB.

### Features

- **Programs:** every installed program with icons, sizes, versions and dates; hidden system components in their own group.
- **Uninstall:** runs the program's own uninstaller, waits for it, then lists what it left behind.
- **Force remove:** for programs whose uninstaller refuses or is missing, Microsoft Edge included, with dependency warnings and an optional restore point.
- **Clean all junk:** one click moves every item rated Safe into quarantine.
- **Games:** Steam, Epic Games and Xbox app / PC Game Pass games.
- **Store apps:** Microsoft Store and built-in apps, with an extra confirmation for WSL distributions.
- **Startup:** switch start-up entries on or off, or remove them; entries to missing programs are flagged.
- **History:** every operation, with Restore and Delete.

### Notes

- Purge asks for administrator rights when it starts.
- Store apps cannot be held in quarantine: Windows deletes their data when they are removed.

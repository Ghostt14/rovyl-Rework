# Rovyl

A radial launcher for Windows. Hold the middle mouse button anywhere, aim at a slice, release.
Rovyl is a single native Rust executable that draws its wheel with Direct2D and
DirectComposition.

This is [Ghostt14/rovyl-Rework](https://github.com/Ghostt14/rovyl-Rework), a fork of
[arshit09/rovyl](https://github.com/arshit09/rovyl), based on the original
[HenryCauan/rovyl](https://github.com/HenryCauan/rovyl). The repository holds the app source,
its build files, `LICENSE` and this README. The old Electron archive, the website, the design
files, the docs, the helper scripts, `build.bat` and the Japanese README were removed.

## What this fork changes

**Settings**

- The sidebar is gone. The **Workspaces** and **Settings** tabs and the search box sit in the
  title bar, to the left of the minimise, maximise and close buttons. The search box is always
  visible and shows **Search in settings...**.
- **Settings** is one scrolling page with no left-bar sections. It holds Trigger, Monitor,
  **Hands-free**, **Workspace peek**, **Persistent names** (with **File names** / **Keep filename
  always shown** and **Workspace name** / **Keep workspace name always on**), **Shortcut dock**,
  **System dock** and **Sound**.
- Hovering a sound in the sound list plays that sound once, so each one can be tried before it
  is chosen.
- **Trigger**: one recorder for the wheel trigger. Click it, then press any key, any mouse
  button or the scroll wheel click. Escape cancels. Backspace or Delete clears it. Left and
  right mouse buttons need a modifier key (for example `Ctrl+left`).
- **Monitor**: **Main screen** or **Follow pointer**.
- "Open the wheel on" is removed. The wheel opens on the workspace picker. A workspace's own
  global shortcut still opens the wheel inside that workspace.

**Workspace editor**

- The shown/not-shown eye toggle is removed. Opening a disabled workspace in the editor
  enables it.
- The wheel key row is removed.
- The **Application** option is removed from the shortcut add bar, which now offers **URL**,
  **Folder**, **File** and **Command**.
- **Fix icon** reads a shortcut's icon again from its program or file. The icon picker has
  **Minimal** beside the **Shell**, **Images**, **Devices** and **Media** buttons to return to
  the plain line glyphs and drop a stored picture. Its search covers the glyph library and also
  offers a matching Windows library, so searches such as "shell", "devices" or "media" reach
  those icons too.
- Folders and files can be picked several at a time. The dashed plate at the top says
  **Select more files to add**. Every loaded file gets its own row with `filename.type`, the
  text field for the name that will be shown, the icon that will be used, and **Remove**;
  **Add all** adds the batch. Commands have **Add to list** and **Add all** so several commands
  can be prepared and edited before they are added.
- The workspace editor shows shortcuts as a circular wheel like the launcher, not a list. Drag
  a tile around the ring to change its place, hover a tile to see **Edit** and **Delete**, and
  click a tile to open its editor card below the ring. Moving the pointer from a tile down onto
  those buttons keeps them visible.
- Drag a workspace card onto another workspace card to place it inside that workspace. The card
  lifts under the pointer with a shadow, and after the drop it flies into the target and shrinks
  away before the move is saved. A nested workspace is drawn next to its parent, below it in the
  grid flow, with a line joining it to the parent and a rail on the card's edge. It also appears
  as a folder tile on the parent wheel and is hidden from the root picker. Drop it on the
  **Your workspaces** heading to move it back to the top level.
- **Delete workspace** is a dark-red floating button at the bottom-left of the editor, mirroring
  **Done** at the bottom-right. It asks for a second press before deleting.

**Size and memory**

- When the settings window closes, Rovyl frees search, queue and drag state, closes open menus,
  releases its GPU buffers and trims its working set.
- Startup reconciles the "start with Windows" entry with the saved setting on every launch and
  rewrites it when the executable has moved. A fresh install enables it, and an update keeps an
  existing entry. The registry key is created when missing instead of silently failing.
- The icon, glyph and shadow caches have fixed limits and clear when full.
- The recent-shortcut cache is capped at 64 entries.
- Release builds are size-optimised (`opt-level = "s"`, fat LTO, one codegen unit, stripped).

## Features

- **Opens over anything** — any window, including fullscreen apps
- **Your trigger** — any keyboard key, mouse button or the scroll wheel click
- **Monitor choice** — open on the main screen, or on the screen your pointer is on
- **Launch anything** — applications, folders, files, websites, custom commands
- **Automatic discovery** — reads your Start Menu and extracts real app icons
- **Custom icons** — any workspace or shortcut can use a glyph, a picture (PNG, JPG, SVG,
  WebP, ICO…) or any icon inside an EXE or DLL; **Fix icon** refreshes it
- **Workspaces** — separate wheels for work, games, streaming; switch from the picker or
  with the workspace's number key, or give a workspace its own global shortcut
- **Hands-free** — pick by direction and launch when the aim rests, without clicking
- **Workspace peek** — rest on a workspace to show its shortcuts, then launch one directly
- **Docks** — system readouts (clock, battery, network, volume) and your own shortcuts
  beside the wheel
- **Sound effects** — short notes as the wheel opens and as you move between items
- **Fully offline** — no account, no telemetry, no ads

## How it works

1. **Hold** the trigger (middle mouse button by default). The screen dims and the wheel
   appears, centred on the main screen or on the screen with the pointer, depending on
   **Monitor**.
2. **Aim** at the workspace or shortcut you want.
3. **Release**. The target opens and the wheel disappears. Release in the centre, or press
   Escape, to cancel without launching anything.
4. **Switch** workspaces from the picker the wheel opens on. A workspace's global shortcut
   opens the wheel inside it from anywhere.

## Build

Requires **Windows 10 or 11**, [Rust](https://rustup.rs) 1.80 or later on the MSVC toolchain
(`stable-x86_64-pc-windows-msvc`), and Visual Studio Build Tools with "Desktop development
with C++" — the build links with `link.exe` and uses the Windows SDK resource compiler. The
trigger, icon pipeline, compositor and window handling are Win32, so the app does not build
on Linux or macOS.

```powershell
cargo build --release
```

This produces `target\release\rovyl.exe`. There is no installer to build — the executable
installs itself under `%LOCALAPPDATA%` and `HKEY_CURRENT_USER`, with no admin prompt:

```powershell
.\target\release\rovyl.exe --install
```

Run it without installing:

```powershell
.\target\release\rovyl.exe          # opens the settings window
.\target\release\rovyl.exe --tray   # starts quietly in the tray
```

Dev tip: set `ROVYL_USER_DATA` to a throwaway folder so a test run does not touch your real
configuration:

```powershell
$env:ROVYL_USER_DATA = "$env:TEMP\rovyl-dev"
.\target\release\rovyl.exe --seed
```

## Build on GitHub (fork)

`.github/workflows/build.yml` compiles the app on GitHub's Windows runner. It runs on every
push, every pull request and on manual dispatch.

- **Build output**: open the run under the repository's **Actions** tab and download the
  `rovyl-windows-x64` artifact. It contains `rovyl.exe`.
- **Release**: push a version tag such as `v2.6.6`. The same workflow builds the exe and
  attaches it to a GitHub Release for that tag.

To push this source to the fork `Ghostt14/rovyl-Rework`, extract the zip into an empty folder and
run:

```bash
git init -b main
git add -A
git commit -m "Clean fork"
git remote add origin https://github.com/Ghostt14/rovyl-Rework.git
git push --force -u origin main
```

`--force` replaces the old fork history with this clean tree. To keep history, clone the fork
first, copy these files over it without deleting its `.git` folder, then commit and push.

The workflow needs no secrets or extra settings. It uses `windows-latest`, the stable Rust
MSVC toolchain and `Cargo.lock`.

Note: the built-in updater in `src/sys/updates.rs` checks the releases of
`Ghostt14/rovyl-Rework`. It needs a `latest.yml` file and a matching `.exe` in the release. The
workflow above attaches only `rovyl.exe`, so the automatic update check stays idle until you
publish that feed.

## License

Copyright © 2026 Henry Cauan.

Rovyl is free software, licensed under the **GNU General Public License v3.0** — see
[LICENSE](LICENSE). You may use, study, modify and share it. If you distribute a modified
version, you have to release its source under the same licence.

The bundled typefaces in `assets/fonts` are under the SIL Open Font License 1.1; their
licence files sit beside them.

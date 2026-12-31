# WinIsland

An iPhone/macOS-style Dynamic Island for the top of your Windows 10/11 desktop. It shows what's playing, what your AI coding agents and IDEs are doing, your notifications, downloads, clipboard history, and system stats—while staying completely out of the way the rest of the time.

[**Download the latest release**](https://github.com/<your-github-username>/WinIsland/releases/latest)

---

## What is WinIsland?

**WinIsland** is a lightweight, always-on-top floating pill (or top-edge notch) built with **Tauri v2**, **React**, and **Rust**. Instead of switching between apps, trays, and terminals to check background activity, WinIsland brings high-signal status updates and quick tools into one compact, hover-expandable surface at the top of your screen.

## Why use WinIsland?

- **Zero window switching:** Check music controls, Windows notifications, clipboard items, browser downloads, and AI coding sessions without leaving your active app.
- **Built for low CPU & laptop battery:** Uses click-through transparency (`WS_EX_TRANSPARENT`), bounded auto-scaling background workers, disk-cached thumbnails, and pauses polling when hidden or locked.
- **Stays out of your way:** Automatically tucks or hides during fullscreen games and videos, supports both top-edge and bottom/taskbar placement (including auto-hide taskbars), lets you choose **open on hover vs. click**, and lets you toggle off any module you don't need.
- **Privacy-first:** All local data (clipboard history, download history, screen OCR search, and agent summaries) stays on your PC in `%APPDATA%` with automatic retention cleanup (`1 day` to `1 month`). Password manager copies are never read.

## How it helps you

- **Developers & AI-assisted coding:** Monitor **Claude Code**, **OpenAI Codex**, **Antigravity IDE**, **VS Code (GitHub Copilot)**, and **Zed** in one tab—see open project windows, jump straight back to any project on click, track 7-day activity, and approve Claude Code permissions right from the pill.
- **Faster multitasking:** Drag files onto the **Shelf** while switching folders, re-copy or filter recent text/images/files from **Clipboard**, and open or locate recent **Chrome / Edge / Brave** downloads in File Explorer.
- **Instant screen search:** Press **Ctrl+Alt+F** anywhere to OCR-search text across all monitors (even inside images and videos) and jump your cursor straight to each match.
- **At-a-glance awareness:** See **Mic (yellow)** and **Camera (red)** privacy dots next to the resting clock, volume/battery/Bluetooth alerts, and CPU/GPU/RAM/Network stats.

---

## Make it yours

Not into the colorful look? You don't have to use it. **Settings → Appearance** has two styles:

- **Dynamic Island** (default): a black notch hanging from the top edge, with named tabs. No color unless you want it.
- **Windows Island**: a floating pill that shows the time at rest and has icon tabs at the bottom (or top), and can also sit in the **Taskbar / bottom edge** with both fixed and auto-hide taskbars. Its rim can be a subtle hairline, a single gray, a preset gradient (Apple Intelligence, Aurora, Sunset, Ocean, Claude, Neon, Mono) or two colors of your own. You can pick a thin, medium or thick rim, and turn the moving gradient and the glow on or off.

## Features

**Music**: works with Spotify and anything that shows up in Windows' media controls (browsers, Apple Music, VLC…).

- Current track and artist right in the compact island
- Album art, title, artist and a live progress bar you can click to seek
- Play/pause, previous and next controls with an audio visualizer

**AI Agents**: live status for **Claude Code**, **OpenAI Codex**, **Antigravity IDE**, **VS Code (GitHub Copilot)**, and **Zed**, with individual enable/disable toggles in **Settings → Modules → AI Agents**.

- Shows currently open **Antigravity** and **VS Code** project folders in `NOW`—click any row to focus that window, or click its info icon to inspect live status and task titles
- Plan usage limits (5-hour session and weekly) with reset countdowns where supported
- Today's tokens/responses and a 7-day usage chart cached locally in `%APPDATA%`
- **Answer Claude Code permission requests right in the island**: see the command, file or URL, then Allow, Always allow, or Deny

**Ask Claude**: a conversation with Claude right in the island, using your Claude Code login (no API key).

- **Ctrl+Alt+Space** opens it from anywhere (Ctrl+Shift+Space if another app took it); **Esc** gives the keyboard back
- Streams responses, supports attaching a screenshot of your active window or files from the shelf

**Find on screen**: like a browser's Ctrl+F, for the whole screen. Press **Ctrl+Alt+F** anywhere (or open it from the launcher) and type.

- Reads everything on every monitor with Windows' offline OCR text recognition, so text inside pictures and videos counts too
- Highlights every match and moves the mouse to the next match on **Enter** (**Shift+Enter** goes back)

**Launcher and tabs**: the grid button in the tab bar opens every module as a tile. In **Settings → Modules** you can drag modules to reorder the tabs, choose which ones sit in the tab bar and which stay in the launcher, and turn them on or off.

**Clipboard**: what you copy (text, pictures, files) shows up in the island and stays in a filterable list (**All / Text / Images / Files**).

- Screenshots (`Win+Shift+S`, `Print Screen`, ShareX, Greenshot…) open the island with the picture
- Click an item to copy it again, drag pictures and files out to any app, or keep them on the shelf
- Saved locally in `%APPDATA%` with configurable auto-delete retention (`1 day`, `2 days`, `4 days`, `1 month`)

**Downloads**: watches Chrome, Edge, and Brave downloads with browser icons, category filters (**All / Apps / Documents / Media**), one-click **Show in File Explorer**, and configurable auto-clean history (`1 day` to `1 month`).

**Mic & Camera dots**: polls Windows privacy capability status and displays a glowing **yellow dot** on the left of the resting clock when the microphone is active and a **red dot** on the right when the camera is active.

**Shelf**: drag up to 100 files or folders onto the island and it keeps them (by reference, with disk-cached image thumbnails) until you drag them out to another app.

**Notifications**: mirrors Windows notifications (WhatsApp, Teams, Outlook, Discord, Antigravity, VS Code…) with app icons, vertical snap-scrolling, and click-to-focus routing. Enabling notification reading registers a local sparse package (requires Windows Developer Mode).

**GitHub**: open issue counts, pull requests, commits, and releases for the repositories you follow, using your GitHub CLI login or a token stored in the Windows Credential Manager.

**System monitor**: CPU, memory, GPU, and network with a chart of the last minute, measured like Task Manager does, plus optional high-load alerts. Click any of the 4 cards to open **Task Manager** on that matching tab.

**20-20-20 Eye Care**: every 20 minutes, reminds you to look 20 feet away for 20 seconds—showing a shrinking circular ring in Pill/Taskbar mode, a bottom-border timeline in Notch mode, a red **"Look 20 ft away"** break alert pop-up, optional chime, and Play/Pause/Skip controls.

**Clock & calendar**: the time, a month calendar, ISO week numbers, and upcoming Google Calendar / iCal event reminders.

**Live Activities**: short alerts and ongoing activities (volume bar, charger/battery alerts, Bluetooth battery, and custom events via the [local API](#local-api)).

## Install

1. Grab `WinIsland_<version>_x64-setup.exe` from the [latest release](https://github.com/<your-github-username>/WinIsland/releases/latest).
2. Run it — it installs for your user only, no admin prompt.

Requires Windows 10 or 11 (WebView2 is installed automatically if missing).

### Claude Code integration

Open **Settings → Modules → AI Agents → Claude → Enable**. This adds HTTP hooks (live status) and a statusline bridge to `~/.claude/settings.json`; a backup is written before every change, and your existing statusline keeps working. Restart Claude Code sessions that were already open.

## Local API

The island listens on `http://127.0.0.1:5199` (localhost only; set `DYNAMIC_ISLAND_PORT` to change it).

| Route | What it does |
| --- | --- |
| `POST /notify` | Alert: pops open and goes away after 5 s (default) |
| `POST /activity` | Live activity: stays until removed or until `duration` runs out |
| `DELETE /activity/{id}` | Removes an activity |
| `GET /status` | Current activities and media |
| `POST /claude/hook` | Raw Claude Code hook payload (answers `204`) |

```sh
curl -X POST http://127.0.0.1:5199/notify -H "Content-Type: application/json" \
  -d '{"title":"Deploy done","subtitle":"api v2.3 in production","icon":"check","color":"#30D158"}'
```

Clients for [PowerShell](examples/powershell/DynamicIsland.psm1) (with a [demo](examples/powershell/demo.ps1)), [Python](examples/python/island.py) and [Node](examples/node/island.mjs) are in `examples/`.

## Development

You need [Bun](https://bun.sh) and [Rust](https://rustup.rs) (the version is pinned in `src-tauri/rust-toolchain.toml`).

```sh
bun install
bun run app:dev      # the real app, with hot reload
bun run app:build    # installers in src-tauri/target/release/bundle/
```

`bun run dev` serves the UI alone at http://localhost:1420 with mock data for browser design work. Add `#settings` to the URL for the settings window.

### Project layout

```text
src/
  core/        island state, provider bridge, settings, appearance, i18n
  modules/     one folder per module (music, ai-agents, ask, find, notifications, activities, shelf,
               clipboard, downloads, github, monitor, clock, privacy), each with its own UI and settings
  locales/     translations (*.json5)
  settings/    settings window
src-tauri/src/
  providers/   OS-side data sources (media controls, Claude Code, Codex, Antigravity, VS Code Copilot,
               GitHub, notifications, clipboard, downloads, privacy dots, OCR, shelf, system monitor)
  window.rs    click-through overlay window + hover hit-testing
  tray.rs      tray menu and hide/show toggle
```

### Adding a language

Copy `src/locales/en.json5` to `src/locales/<code>.json5` (e.g. `es.json5`), translate the values and set `language.name`. That's it — both the UI and the tray pick it up automatically.

### Releasing

```sh
bun run v YOUR_VERSION      # replace with MAJOR.MINOR.PATCH; omit the leading v
bun run app:build           # optional local build before publishing
git push --follow-tags      # pushes the version tag and triggers the release
```

The release workflow builds the installers and publishes a GitHub release after the tag is pushed. A local build is optional; GitHub builds the release artifacts itself.

## Acknowledgements

WinIsland is a modified version of Windows Dynamic Island, original by [HeyyCzer](https://github.com/HeyyCzer), which is based on [Vorssaint](https://vorssaint.com).

## License

Original by [HeyyCzer](https://github.com/HeyyCzer) and contributors (Copyright © 2026 HeyyCzer). Licensed under the [GNU General Public License v3.0](LICENSE) or later, with an attribution term under section 7(b): see [NOTICE](NOTICE).

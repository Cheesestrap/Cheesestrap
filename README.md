### Cheesestrap <img align="right" width="128" src="assets/branding/macncheese-256.png" alt="Cheesestrap logo" />

[![build](https://github.com/nenquen/cheesestrap/actions/workflows/build.yml/badge.svg)](https://github.com/nenquen/cheesestrap/actions/workflows/build.yml) [![license](https://img.shields.io/badge/license-GPL--3.0-green)](LICENSE)

A small roblox client bootstrapper written in rust. No official installer, the client is
downloaded into our own `clients/` folder and updated before every launch.

The interface is a ratatui TUI painted inside our own window through egui, so
there is no console and no terminal window behind it.

## Features

- Installs and updates roblox by itself, no official installer involved
- The play button on the roblox website launches straight into the game
- Roblox Studio on its own page, with studio links, logins and place files
- A small launch screen with the game name and progress until roblox is up
- Shows the game you are playing on discord, on by default
- A tray icon while you play: game page, discord switch, close roblox, quit
- Finds and repairs a broken webview2 runtime
- Updates itself, every setup is checked against its sha256 before it runs
- Uninstalls roblox completely, official client and studio included

## Install

Grab the setup from the [latest release](https://github.com/nenquen/cheesestrap/releases/latest)
and run it. Start cheesestrap once after that, it registers itself for the
website play button.

## Build

The toolchain is pinned in `rust-toolchain.toml`, msvc only.

```
powershell -ExecutionPolicy Bypass -File installer\build-release.ps1
```

That stamps the version, builds the exe and wraps it in a setup in one go. A
plain `cargo build --release` works too but then reports the crate version
instead of a build stamp.

The exe lands in `target/release/cheesestrap.exe` as a gui binary. The icon is
built at compile time from `assets/branding/macncheese-512.png`.

## Installer

Needs Inno Setup 6.

```
cd installer
powershell -ExecutionPolicy Bypass -File make-wizard-art.ps1
& "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe" /Qp /DMyAppVersion=2026-10-08-1436 Cheesestrap.iss
powershell -ExecutionPolicy Bypass -File make-version-txt.ps1 -Version 2026-10-08-1436
```

`make-wizard-art.ps1` regenerates `wizard.bmp` and `wizard-small.bmp` from the
branding logo, run it after changing the logo. The setup lands in
`installer/output/`.

Uninstalling closes a running game after asking, then removes the clients, logs,
settings and the website handler along with the app.

## Where things go

Everything lives next to the exe, so under `C:\Program Files\Cheesestrap`:

- `clients/` downloaded roblox builds, one folder per version guid
- `logs/` log files, only written when the setting is on
- `settings.json`

Only the web data of the roblox login lives elsewhere, in
`%LOCALAPPDATA%\Cheesestrap\WebView2`, because webview2 cannot write under
program files.

## Studio

The studio page installs, updates and opens Roblox Studio the same way as the
player. From the first install on cheesestrap also opens the edit button on the
website and `.rbxl` and `.rbxlx` files, until then those stay with whatever
opened them before. The first download is around 600 MB.

Roblox and studio run as the normal user, only cheesestrap itself is elevated.

## Discord and the tray icon

While roblox runs, cheesestrap stays next to the clock, reads which game was
joined from the roblox log and shows it on discord. Both go away together with
roblox. The discord presence can be switched off in the settings or from the
tray icon. The discord application id is `APP_ID` in `src/discord.rs`.

## Updates

Every release carries a `version.txt` next to the setup:

```
version=2026-10-08-1436
file=Cheesestrap-Setup.exe
size=7949423
sha256=...
```

The app reads it on every start, every half hour while it stays open, and from
`check for updates` in the settings. If the file is missing it falls back to the
github api. Only an installed copy updates itself.

The setup with a date in its name is the same file. Builds up to 2026-12-28-1109
look for that name, so it stays around until those are gone.

## CI

`.github/workflows/build.yml` builds the app and then the setup exe on every
push, and uploads both as artifacts.

`.github/workflows/release.yml` does the same and then publishes a github
release with the setup exe and `version.txt` attached. Push the `release` tag to cut one, the
release notes come from `installer/notes.txt`.

## Credits

Built with help from [Claude](https://claude.com/claude-code).

## Contributors

<img src="https://contrib.rocks/image?repo=nenquen/cheesestrap" alt="Contributors" />


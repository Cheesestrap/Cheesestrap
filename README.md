### Cheesestrap <img align="right" width="128" src="assets/branding/macncheese-256.png" alt="Cheesestrap logo" />

[![build](https://github.com/Cheesestrap/Cheesestrap/actions/workflows/build.yml/badge.svg)](https://github.com/Cheesestrap/Cheesestrap/actions/workflows/build.yml) [![license](https://img.shields.io/badge/license-GPL--3.0-green)](LICENSE)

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
- A few graphics settings: msaa, grass, scaling, alt+enter
- Finds and repairs a broken webview2 runtime
- Updates itself, every setup is checked against its sha256 before it runs
- Uninstalls roblox completely, official client and studio included

## Install

Grab the setup from [cheesestrap.github.io](https://cheesestrap.github.io) or the
[latest release](https://github.com/Cheesestrap/Cheesestrap/releases/latest) and run it. Start Cheesestrap once after that, it registers itself for the
website play button.

## Build

The toolchain is pinned in `rust-toolchain.toml`, msvc only.

```
powershell -ExecutionPolicy Bypass -File installer\build-release.ps1
```

That builds the exe and wraps it in a setup in one go. The version is the one in
`Cargo.toml`.

The exe lands in `target/release/cheesestrap.exe` as a gui binary. The icon is
built at compile time from `assets/branding/macncheese-512.png`.

## Installer

Needs Inno Setup 6.

```
cd installer
powershell -ExecutionPolicy Bypass -File make-wizard-art.ps1
& "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe" /Qp /DMyAppVersion=2.1.0 Cheesestrap.iss
powershell -ExecutionPolicy Bypass -File make-version-txt.ps1
```

`make-wizard-art.ps1` regenerates `wizard.bmp` and `wizard-small.bmp` from the
branding logo, run it after changing the logo. The setup lands in
`installer/output/`.

Uninstalling closes a running game after asking, then removes the clients, logs,
settings and the website handler along with the app.

## Where things go

Everything lives next to the exe, so under `C:\Program Files\Cheesestrap`:

- `clients/` downloaded roblox builds, one folder per version guid. An update
  deletes the build it replaces
- `logs/` log files, only written when the setting is on
- `settings.json`

Only the web data of the roblox login lives elsewhere, in
`%LOCALAPPDATA%\Cheesestrap\WebView2`, because webview2 cannot write under
program files.

## Studio

The studio page installs, updates and opens Roblox Studio the same way as the
player. From the first install on Cheesestrap also opens the edit button on the
website and `.rbxl` and `.rbxlx` files, until then those stay with whatever
opened them before. The first download is around 600 MB.

Roblox and studio run as the normal user, only Cheesestrap itself is elevated.

## Graphics

The graphics page writes `ClientSettings/ClientAppSettings.json` into the client
right before it starts. Roblox only accepts the flags on its
[allowlist](https://devforum.roblox.com/t/allowlist-for-local-client-configuration-via-fast-flags/3966569)
and can drop any of them, so the page has the useful ones and no editor. Other
flags in that file are left alone.

## Discord and the tray icon

While roblox runs, Cheesestrap stays next to the clock, reads which game was
joined from the roblox log and shows it on discord. Both go away together with
roblox. The discord presence can be switched off in the settings or from the
tray icon. The discord application id is `APP_ID` in `src/discord.rs`.

## Updates

Every release carries a `version.txt` next to the setup:

```
app=2.1.0
version=9999-2-1-0
file=Cheesestrap-Setup.exe
size=7949423
sha256=...
```

The app reads it on every start, every half hour while it stays open, and from
`check for updates` in the settings. The `version` line is only for
builds from before 2.0.0, which were numbered by date. Only an installed copy
updates itself.

## CI

`.github/workflows/build.yml` builds the app and then the setup exe on every
push, and uploads both as artifacts.

`.github/workflows/release.yml` does the same and then publishes a github
release with the setup exe and `version.txt` attached. Raise `version` in
`Cargo.toml` and push the `release` tag to cut one, the release notes come from `installer/notes.txt`.

## Credits

Built with help from [Claude](https://claude.com/claude-code).

## Contributors

<img src="https://contrib.rocks/image?repo=Cheesestrap/Cheesestrap" alt="Contributors" />


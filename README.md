### Cheesestrap <img align="right" width="128" src="windows/assets/branding/macncheese-256.png" alt="Cheesestrap logo" />

[![windows](https://github.com/Cheesestrap/Cheesestrap/actions/workflows/windows.yml/badge.svg)](https://github.com/Cheesestrap/Cheesestrap/actions/workflows/windows.yml) [![linux](https://github.com/Cheesestrap/Cheesestrap/actions/workflows/linux.yml/badge.svg)](https://github.com/Cheesestrap/Cheesestrap/actions/workflows/linux.yml) [![android](https://github.com/Cheesestrap/Cheesestrap/actions/workflows/android.yml/badge.svg)](https://github.com/Cheesestrap/Cheesestrap/actions/workflows/android.yml) [![license](https://img.shields.io/badge/license-GPL--3.0-green)](LICENSE)

A small roblox client bootstrapper written in rust. Every system gets its own
program in its own folder, they share nothing but the name and the look.

| | get it | needs |
|---|---|---|
| [Windows](#windows) | [Cheesestrap-Setup.exe](https://github.com/Cheesestrap/Cheesestrap/releases/latest/download/Cheesestrap-Setup.exe) | Windows 10 or 11, 64-bit |
| [Android](#android) | [Cheesestrap.apk](https://github.com/Cheesestrap/Cheesestrap/releases/download/android/Cheesestrap.apk) | Android 8 or newer |
| [Linux](#linux) | no release yet | |

Both downloads are also on [cheesestrap.github.io](https://cheesestrap.github.io).
Not affiliated with Roblox Corporation.

## Windows

No official installer, the client is downloaded into our own `clients/` folder
and updated before every launch. The interface is a ratatui TUI painted inside
our own window through egui, so there is no console and no terminal window
behind it.

- Installs and updates roblox by itself, no official installer involved
- The play button on the roblox website launches straight into the game
- Roblox Studio on its own page, with studio links, logins and place files
- A small launch screen with the game name and progress until roblox is up
- Shows the game you are playing on discord, on by default
- A tray icon while you play: game page, discord switch, close roblox, quit
- A few graphics settings: msaa, grass, scaling, alt+enter
- Experimental page: better matchmaking joins a server in the region nearest
  to you (servers from [RoValra](https://rovalra.com), optionally a random one
  of them), and optional roblox account access through the login cookie —
  read in memory only, sent to roblox.com only, off unless asked for
- Finds and repairs a broken webview2 runtime
- Updates itself, every setup is checked against its sha256 before it runs
- Uninstalls roblox completely, official client and studio included

Start Cheesestrap once after installing it, it registers itself for the website
play button.

### Where things go on Windows

Everything lives next to the exe, so under `C:\Program Files\Cheesestrap`:

- `clients/` downloaded roblox builds, one folder per version guid. An update
  deletes the build it replaces
- `logs/` log files, only written when the setting is on
- `settings.json`

Only the web data of the roblox login lives elsewhere, in
`%LOCALAPPDATA%\Cheesestrap\WebView2`, because webview2 cannot write under
program files.

Uninstalling closes a running game after asking, then removes the clients, logs,
settings and the website handler along with the app.

### Studio

The studio page installs, updates and opens Roblox Studio the same way as the
player. From the first install on Cheesestrap also opens the edit button on the
website and `.rbxl` and `.rbxlx` files, until then those stay with whatever
opened them before. The first download is around 600 MB.

Roblox and studio run as the normal user, only Cheesestrap itself is elevated.

### Graphics

The graphics page writes `ClientSettings/ClientAppSettings.json` into the client
right before it starts. Roblox only accepts the flags on its
[allowlist](https://devforum.roblox.com/t/allowlist-for-local-client-configuration-via-fast-flags/3966569)
and can drop any of them, so the page has the useful ones and no editor. Other
flags in that file are left alone.

### Discord and the tray icon

While roblox runs, Cheesestrap stays next to the clock, reads which game was
joined from the roblox log and shows it on discord. Both go away together with
roblox. The discord presence can be switched off in the settings or from the
tray icon. The discord application id is `APP_ID` in
[discord.rs](windows/src/discord.rs).

### Building for Windows

Everything here runs from `windows/`. The toolchain is pinned in
`rust-toolchain.toml`, msvc only. The setup needs Inno Setup 6.

```
powershell -ExecutionPolicy Bypass -File installer\build-release.ps1
```

That builds the exe and wraps it in a setup in one go. The version is the one in
`Cargo.toml`. The exe lands in `target/release/cheesestrap.exe`, the setup in
`installer/output/`. The icon is built at compile time from
`assets/branding/macncheese-512.png`. After changing the logo run
`installer\make-wizard-art.ps1`, it draws the pictures of the setup again.

## Android

It is still young and has been tried on one real phone and on emulators with
Android 9 and 15.

- One button installs roblox, updates it and starts it. Android asks once
  whether Cheesestrap may install apps
- A few graphics settings with shizuku: msaa, grass, gray sky
- Tells when there is a new Cheesestrap and installs it with one button, from
  2.1.1 on

### Where Roblox comes from

Roblox itself tells whether the installed version is still good enough. For a new
one Cheesestrap asks APKPure, the way
[Mocktail](https://github.com/komaruworld/mocktail) does, and downloads it from
there. When APKPure is down it takes the one Aptoide has, usually some weeks
older.

Nothing is installed unless Roblox signed it, and Roblox itself is not changed.
[Installer.java](android/app/src/main/java/io/github/cheesestrap/app/Installer.java)
has the fingerprints, Roblox publishes the same ones in its
[assetlinks.json](https://www.roblox.com/.well-known/assetlinks.json).

### Shizuku

Roblox reads local settings from `/data/local/tmp/ClientAppSettings.json`. A
normal app may not write there, so this needs
[Shizuku](https://shizuku.rikka.app/), a free app that lends other apps the
rights of the `adb` shell without root. Without root it has to be started again
after every restart of the phone. Settings that were saved once stay, and playing
works without it: then Cheesestrap just installs Roblox and keeps it up to date.

The part that runs with those rights is
[FlagWriter.java](android/app/src/main/java/io/github/cheesestrap/app/FlagWriter.java).
It writes that one file and closes Roblox, nothing else.

### Is it the real one

Every release is signed with the same key, Android refuses an update that is not.
The SHA-256 fingerprint of its certificate:

```
d015d457360d34a609a09b0ecd315a3671559e26a542577c7d86775fe579e353
```

### Building for Android

Needs Rust, a JDK, Gradle and the Android SDK with its NDK. Set `ANDROID_HOME`
and `ANDROID_NDK_HOME`, then from `android/`:

```sh
./build.sh
```

`cargo run --example preview` opens the window on a computer, with a pretend
phone behind it. `flag-test.ps1` checks from a Windows computer whether Roblox
still listens to the settings file.

## Linux

**Early.** It builds and its window works, but nobody has played a game through
it yet. There is no release.

Roblox has no linux version. [Mocktail](https://github.com/komaruworld/mocktail)
runs the android one, Cheesestrap looks after mocktail:

- Downloads it, checks its sha256, and updates it before a launch
- Starts roblox, also from the play button on the website once that is
  switched on in the settings
- A few graphics settings: msaa, grass, opengl instead of vulkan
- Switches mocktail's discord presence on or off

Mocktail gets roblox by itself, neither of the two brings it along.

### Good to know on Linux

- Some games ask for a real android device and turn you away with error 318
- By default mocktail tells roblox it is a windows pc. Roblox does not act
  against [compatibility layers as such](https://devforum.roblox.com/t/a-reminder-about-third-party-apps-launchers-and-extensions/5027773/35),
  but pretending to be another device is on its list of things not to do

### Where things go on Linux

- `~/.local/share/cheesestrap/` mocktail and the log of its last start
- `~/.config/cheesestrap/settings.json`
- `~/.local/share/mocktail/` belongs to mocktail: roblox and your login

The choices are handed to mocktail when it starts, its own config is not touched.

### Building for Linux

Needs rust, runs from `linux/`.

```
cargo build --release
```

`cargo test -- --ignored --test-threads=1` also downloads the real mocktail and
changes what opens roblox links, better not on your own desktop.

## Releases

Windows and Android always have the same version. Raise `version` in both
`Cargo.toml`, write what is new into `windows/installer/notes.txt` and
`android/notes.txt`, then push the tag `release` for Windows and `android` for
Android again.

Both releases carry a `version.txt` with the version and the sha256, the programs
read it to notice an update. Windows looks on every start, every half hour while
it stays open, and from `check for updates` in the settings. The `version` line in
its file is only for builds from before 2.0.0, which were numbered by date. Only
an installed copy updates itself. Android looks when it is opened and every hour
while it stays open.

An Android release only gets out after it installed Roblox and updated itself on
two emulators.

## Credits

Built with help from [Claude](https://claude.com/claude-code).

## Contributors

<img src="https://contrib.rocks/image?repo=Cheesestrap/Cheesestrap" alt="Contributors" />

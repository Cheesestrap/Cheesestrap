### Cheesestrap for Linux <img align="right" width="128" src="assets/icon.png" alt="Cheesestrap logo" />

[![linux](https://github.com/Cheesestrap/Cheesestrap/actions/workflows/linux.yml/badge.svg)](https://github.com/Cheesestrap/Cheesestrap/actions/workflows/linux.yml)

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

## Good to know

- Some games ask for a real android device and turn you away with error 318
- By default mocktail tells roblox it is a windows pc. Roblox does not act
  against [compatibility layers as such](https://devforum.roblox.com/t/a-reminder-about-third-party-apps-launchers-and-extensions/5027773/35),
  but pretending to be another device is on its list of things not to do

## Build

Needs rust, everything runs from this folder.

```
cargo build --release
```

`cargo test -- --ignored --test-threads=1` also downloads the real mocktail and
changes what opens roblox links, better not on your own desktop.

## Where things go

- `~/.local/share/cheesestrap/` mocktail and the log of its last start
- `~/.config/cheesestrap/settings.json`
- `~/.local/share/mocktail/` belongs to mocktail: roblox and your login

The choices are handed to mocktail when it starts, its own config is not touched.

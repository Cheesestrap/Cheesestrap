# Cheesestrap for Android

Early. There is no release yet, and it has only been tried on one phone.

It installs Roblox, tells when there is a newer one, sets the graphics settings
Roblox allows for local use and starts Roblox with them. Roblox itself is not
changed.

## Where Roblox comes from

Roblox itself tells whether the installed version is still good enough. For a new
one Cheesestrap asks APKPure, the way
[Mocktail](https://github.com/komaruworld/mocktail) does, and downloads it from
there. When APKPure is down it takes the one Aptoide has, usually some weeks
older. Android asks once whether Cheesestrap may install apps.

Nothing is installed unless Roblox signed it.
[Installer.java](app/src/main/java/io/github/cheesestrap/app/Installer.java) has
the fingerprints, Roblox publishes the same ones in its
[assetlinks.json](https://www.roblox.com/.well-known/assetlinks.json).

## Shizuku

Roblox reads local settings from `/data/local/tmp/ClientAppSettings.json`. A
normal app may not write there, so this needs
[Shizuku](https://shizuku.rikka.app/), a free app that lends other apps the
rights of the `adb` shell without root. Without root it has to be started again
after every restart of the phone. Settings that were saved once stay, and playing
works without it: then Cheesestrap just installs Roblox and keeps it up to date.

The part that runs with those rights is
[FlagWriter.java](app/src/main/java/io/github/cheesestrap/app/FlagWriter.java).
It writes that one file and closes Roblox, nothing else.

## Building

Needs Rust, a JDK, Gradle and the Android SDK with its NDK. Set `ANDROID_HOME`
and `ANDROID_NDK_HOME`, then:

```sh
./build.sh
```

`cargo run --example preview` opens the window on a computer, with a pretend
phone behind it.

`flag-test.ps1` checks from a Windows computer whether Roblox still listens to
that file.

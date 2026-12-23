Nyckel is a music player for Navidrome, Jellyfin and other Subsonic servers. This is a small update to [0.5.0](https://github.com/luxenux/nyckel/releases/tag/v0.5.0), which came out the same day.

## What's new

- Discord shows the right cover for many more albums, including ones that go by a Japanese or other name elsewhere. Before, Nyckel's own icon often took its place.
- Covers show up sooner. Nyckel now asks ListenBrainz first, a sister site of MusicBrainz that answers faster. It sees the artist and title of what you play, and only while the Discord switch is on and Discord is open.
- If you skipped 0.5.0, you also get better search, what you're playing on Discord, and a top song for every part of your year in music.

## Installation

If you have 0.2.0 or 0.2.1, download this version from the list below. Starting with 0.3.0, you can check for updates in Settings.

**Which file do I need?**

| System | File |
| --- | --- |
| Windows 10 or 11 | `Nyckel-Setup.exe`, or `Nyckel-windows-portable.zip` to run it without installing |
| macOS 11 or later, Apple and Intel chips | `Nyckel.dmg`. It is added after the others, once it has passed its tests. |
| Any Linux from 2022 or later | `Nyckel-x86_64.AppImage` |
| Debian, Ubuntu, Mint | `nyckel_amd64.deb` |
| Fedora, openSUSE | `nyckel.x86_64.rpm` |
| Arch, Manjaro, CachyOS | `nyckel-x86_64.pkg.tar.zst` |
| Linux without a package | `nyckel-linux-x86_64.tar.gz`, then run `./install.sh` |

On ARM computers with Linux, take the file with `aarch64` or `arm64` in its name.

The installers aren't signed, so Windows and macOS warn you the first time. [The README](https://github.com/luxenux/nyckel#the-first-time-you-open-it) shows how to get past that, and how to [check your download](https://github.com/luxenux/nyckel#check-your-download) first.

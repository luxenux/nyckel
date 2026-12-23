Nyckel is a music player for Navidrome, Jellyfin and other Subsonic servers.

**New in 0.3.1**

- Octo-Fiesta downloads finish before playback starts. Nyckel reports an interrupted download so you can retry the track.
- Recently Played updates as soon as a song starts.
- Previously loaded library tabs reopen with their content. Cover art stays on disk within a 128 MiB cache that removes the least recently used covers first.
- Artist and genre pages show playable songs below their albums.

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

The installers aren't signed, so Windows and macOS warn you the first time. [The README](https://github.com/luxenux/nyckel#the-first-time-you-open-it) shows how to get past that.

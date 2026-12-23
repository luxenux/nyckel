Nyckel is a music player for Navidrome, Jellyfin and other Subsonic servers.

## What's new

- On Linux, the music now keeps playing when you close the window on Wayland too, and Nyckel waits in the tray. If your desktop has no tray, as with GNOME, there is a switch in Settings: Keep playing when closed.
- On a Mac, Nyckel now also has an icon in the menu bar.
- With Octo-Fiesta, Download to Library on an album's page puts the whole album on your server. A click on a song's cloud does the same for one song.
- When your server can't open a song yet, Nyckel waits and tries again instead of saying it was refused. The player tells you when a song is still downloading.
- Your music now reaches every Discord that's open, not only the first one that answers. On Linux, that could be a helper program that never passed it on. Settings shows who Nyckel is connected to.
- Japanese, Chinese, Korean, Greek, Thai and other scripts now use one matching font per line, as bold as the rest.
- Nyckel went through a thorough security check. Downloads always stay in their folder, whatever a server calls them. Updates and sign-ins are better protected, and many damaged songs, covers and lyrics that made Nyckel close no longer do.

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

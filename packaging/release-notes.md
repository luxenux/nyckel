Nyckel is a music player for Navidrome, Jellyfin and other Subsonic servers.

## What's new

- On Windows, songs no longer jump to the middle just after they start.
- Closing the window keeps the music playing. Nyckel stays by the clock on Windows and on Linux desktops with a tray, and in the Dock on a Mac. A switch in Settings makes it quit instead. On Wayland, closing still quits.
- While a song downloads, a bar shows how much of it has arrived.
- Playing from an album moves it to the front of Recently played instead of adding it a second time. Albums that are already in there twice are tidied up.
- The Windows installer has Nyckel's own look, in light and dark, and asks one thing at a time.
- On a Mac, the disk image opens on a window that shows what to do.
- You can check that a download is the real one. GitHub signs a record of the code and the build each file was made from.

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

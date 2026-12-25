Nyckel is a music player for Navidrome, Jellyfin and other Subsonic servers.

## What's new

- Lock your Mac while music plays, and I'm there now! A little player with the cover, the song and all the buttons sits right on the lock screen, so you can pause or skip without your password. It needs macOS 14 or later, and Settings has a switch for it.
- I told you last time that your song would show up on a Mac's lock screen. It didn't, because macOS doesn't show music there by itself. Sorry about that! Now I bring my own player. Apple has no official way to do this, so a future macOS could take it away again. The rest of me would keep working.
- My icon in the menu bar on a Mac opens a proper player too, in the colours of the song that's playing. The plain old menu is gone.
- When a new song starts while my window is closed, its cover comes along now, wherever your system shows what's playing. That one is for Windows and Linux as well :)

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

The installers aren't signed, so Windows and macOS warn you the first time. [The README](https://github.com/luxenux/nyckel#little-note-for-the-first-time-you-open-it) shows how to get past that, and how to [check your download](https://github.com/luxenux/nyckel#check-your-download) first.

Nyckel is a music player for Navidrome, Jellyfin and other Subsonic servers.

## What's new

- Search puts the song you typed first, forgives small typos, and no longer lists results without a name.
- Press Enter to see everything that was found, and scroll for more. Searching never downloads anything. With Octo-Fiesta, a small cloud marks the songs you don't have yet, and playing one downloads only that song.
- When a song ends, Nyckel only goes on to songs that are already in your library. The others wait until you pick them.
- Discord can show what you're playing: the song, artist, album, cover and progress. It's off until you turn it on in Settings. Nyckel collects nothing. Who sees it is between you and Discord, and covers are looked up on MusicBrainz and the Cover Art Archive.
- Every part of your year in music now plays one of your top songs. A sound button turns that off.
- Artists and albums you don't have yet open with their name, albums and songs.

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

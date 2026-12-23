<p align="center"><img src="assets/icons/256.png" width="112" alt=""></p>
<h1 align="center">Nyckel</h1>
<p align="center">A music player for the songs on your own server.<br>Written in Rust for Linux, Windows and macOS.</p>

<p align="center">
  <a href="https://github.com/luxenux/nyckel/raw/main/media/nyckel-ad.mp4"><img src="media/nyckel-ad-preview.webp" width="880" alt="The Nyckel ad: the app's home page, lyrics, equalizer and features in motion"></a><br>
  <a href="https://github.com/luxenux/nyckel/raw/main/media/nyckel-ad.mp4"><b>Get the ad with sound</b></a> (58 seconds, 9 MB)
</p>

Nyckel plays music from [Navidrome](https://www.navidrome.org), [Jellyfin](https://jellyfin.org) and other servers that speak Subsonic. It is one small native program with no browser inside. The name comes from the *nyckelharpa*, a Swedish fiddle played with keys.

## Download

| System | Download | Then |
| --- | --- | --- |
| **Windows** 10 or 11 | [Nyckel-Setup.exe](https://github.com/luxenux/nyckel/releases/latest/download/Nyckel-Setup.exe) | Run it. Nyckel is in the Start menu. |
| **macOS** 11 or later | [Nyckel.dmg](https://github.com/luxenux/nyckel/releases/latest/download/Nyckel.dmg) | Drag Nyckel onto Applications. It runs on Apple and Intel chips. |
| **Any Linux** | [Nyckel-x86_64.AppImage](https://github.com/luxenux/nyckel/releases/latest/download/Nyckel-x86_64.AppImage) | Allow it to run (see below) and open it. It adds itself to your app launcher. |
| **Debian 12, Ubuntu 22.04, Mint 21** or later | [nyckel_amd64.deb](https://github.com/luxenux/nyckel/releases/latest/download/nyckel_amd64.deb) | `sudo apt install ./nyckel_amd64.deb` |
| **Fedora** | [nyckel.x86_64.rpm](https://github.com/luxenux/nyckel/releases/latest/download/nyckel.x86_64.rpm) | `sudo dnf install ./nyckel.x86_64.rpm` |
| **openSUSE** | [nyckel.x86_64.rpm](https://github.com/luxenux/nyckel/releases/latest/download/nyckel.x86_64.rpm) | `sudo zypper install --allow-unsigned-rpm ./nyckel.x86_64.rpm` |
| **Arch, Manjaro, CachyOS** | [nyckel-x86_64.pkg.tar.zst](https://github.com/luxenux/nyckel/releases/latest/download/nyckel-x86_64.pkg.tar.zst) | `sudo pacman -U nyckel-x86_64.pkg.tar.zst` |

The [release page](https://github.com/luxenux/nyckel/releases/latest) also has Linux builds for ARM computers, a Windows version that needs no installing, a plain Linux archive with an install script, and checksums.

### The first time you open it

The installers aren't signed, because signing needs paid Apple and Microsoft developer accounts. Your system will warn you once:

- **Windows:** in the blue window, choose **More info**, then **Run anyway**.
- **macOS:** open Nyckel once and close the warning. Then go to **System Settings, Privacy & Security**, scroll down and choose **Open Anyway**.
- **AppImage:** right-click the file, open **Properties** and allow it to run as a program. In a terminal: `chmod +x Nyckel-x86_64.AppImage`.

Linux needs a system from 2022 or later (glibc 2.35).

## Set it up

1. **Have a music server.** If you don't have one yet, [Navidrome's guide](https://www.navidrome.org/docs/installation/) is a good place to start.
2. **Open Nyckel and type your server's address**, such as `music.example.com` or `192.168.1.20:4533`. Nyckel works out which kind of server it is.
3. **Sign in** with your username and password for that server.
4. **Pick light or dark**, and press play.

A server outside your home needs a secure `https` address. If yours really has none, type the address with `http://` in front.

You can add more servers later under **Settings, Accounts**. The equalizer, crossfade, even loudness and streaming quality are under **Settings, Sound**.

## Screenshots

<p align="center">
  <img src="media/home-light.webp" width="49%" alt="The home page in light colours">
  <img src="media/album-dark.webp" width="49%" alt="An album in dark colours">
  <img src="media/player-light.webp" width="49%" alt="The player with its waveform and lyrics">
  <img src="media/lyrics-dark.webp" width="49%" alt="Japanese lyrics with their pronunciation and translation">
  <img src="media/genres-dark.webp" width="49%" alt="A wall of genres">
  <img src="media/queue-light.webp" width="49%" alt="The queue beside the home page">
  <img src="media/equalizer-dark.webp" width="98.5%" alt="The ten-band equalizer in Settings">
</p>

## What it does

**Sound**
- Plays your files in their original quality, up to 192 kHz
- Gapless albums, and crossfade everywhere else
- A ten-band equalizer with five presets and your own curve
- Even loudness by song or by album, using ReplayGain

**Lyrics**
- Light up word by word when your files or server have the timing
- Second singers, backing vocals, translations and pronunciation
- Can look up missing lyrics online if you turn that on

**Your library**
- Albums, artists, songs, genres, playlists, favourites and star ratings
- Internet radio, downloads, a sleep timer and several accounts
- Search that answers as you type

**Comfort**
- Light and dark, in colours taken from the cover that's playing
- Works by keyboard and with screen readers
- A "Less motion" setting that turns the movement off

## Privacy

Nyckel talks to your server and nobody else. It has no tracking, no ads and no account of its own. Looking up lyrics online is off until you turn it on, and Settings says exactly what is sent to [lrclib.net](https://lrclib.net).

Your password is never saved. Nyckel keeps a sign-in token in a file on your computer instead:

| System | Settings | Pictures it can fetch again |
| --- | --- | --- |
| Linux | `~/.config/nyckel` | `~/.cache/nyckel` |
| Windows | `%APPDATA%\Nyckel` | `%LOCALAPPDATA%\Nyckel\Cache` |
| macOS | `~/Library/Application Support/Nyckel` | `~/Library/Caches/Nyckel` |

## Not there yet

- Media keys and lock screen controls on Windows and macOS (they work on Linux)
- Editing smart playlists, browsing by folder, share links and a tray icon
- Updating itself: watch this repository's releases to hear about new versions

## Build it yourself

You need [Rust](https://rustup.rs). On Linux you also need the headers for ALSA and OpenSSL (`libasound2-dev libssl-dev pkg-config` on Debian and Ubuntu, `alsa-lib-devel openssl-devel` on Fedora, `alsa-lib openssl` on Arch).

```sh
git clone https://github.com/luxenux/nyckel
cd nyckel
cargo run --release
```

`cargo test` runs the tests. The scripts that make each installer are in [`packaging`](packaging), and [the build](.github/workflows/build.yml) installs and starts every one of them on a clean system before a release goes out.

[`demo`](demo) makes a small made-up music library and serves it with Navidrome on your own computer, which is handy for trying things out. The covers, songs and lyrics in the pictures above come from there.

## License

Nyckel is free software under the [GNU General Public License, version 3 or later](LICENSE). The font is [Rubik](https://github.com/googlefonts/rubik) and the icons are [Phosphor](https://phosphoricons.com). Each download lists the licenses of everything built into it.

Inspired by [Feishin](https://github.com/jeffvli/feishin).

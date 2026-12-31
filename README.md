Hi there! Welcome to Nyckel. This is an audio player that utilizes [Navidrome](https://www.navidrome.org), [Jellyfin](https://jellyfin.org) and other servers that speak Subsonic! It's a native program, built in rust! It's incredibly small, stable, smooth, and optimized! Oh, also, the name comes from the *nyckelharpa*. It's a Swedish fiddle played with keys.

## Supported Systems!

| System | Download | Then |
| --- | --- | --- |
| **Windows** 10 or 11 | [Nyckel-Setup.exe](https://github.com/luxenux/nyckel/releases/latest/download/Nyckel-Setup.exe) | It's got a nice and simple installer! Actually, it's bigger than the app itself at the time of writing this. It puts Nyckel in the Start menu. |
| **macOS** 11 or later | [Nyckel.dmg](https://github.com/luxenux/nyckel/releases/latest/download/Nyckel.dmg) | Easy and simple! Click and drag Nyckel to Applications folder. |
| **Any Linux** | [Nyckel-x86_64.AppImage](https://github.com/luxenux/nyckel/releases/latest/download/Nyckel-x86_64.AppImage) | For my fellow Linux users, you gotta give it permissions to run (see below if needed) and then open it! I also gave it the liberty of adding itself to your app launcher, unless you don't want that..? |
| **Debian 12, Ubuntu 22.04, Mint 21** or later | [nyckel_amd64.deb](https://github.com/luxenux/nyckel/releases/latest/download/nyckel_amd64.deb) | `sudo apt install ./nyckel_amd64.deb` |
| **Fedora** | [nyckel.x86_64.rpm](https://github.com/luxenux/nyckel/releases/latest/download/nyckel.x86_64.rpm) | `sudo dnf install ./nyckel.x86_64.rpm` |
| **openSUSE** | [nyckel.x86_64.rpm](https://github.com/luxenux/nyckel/releases/latest/download/nyckel.x86_64.rpm) | `sudo zypper install --allow-unsigned-rpm ./nyckel.x86_64.rpm` |
| **Arch, Manjaro, CachyOS** | [nyckel-x86_64.pkg.tar.zst](https://github.com/luxenux/nyckel/releases/latest/download/nyckel-x86_64.pkg.tar.zst) | `sudo pacman -U nyckel-x86_64.pkg.tar.zst` |

The [release page](https://github.com/luxenux/nyckel/releases/latest) also has Linux builds for ARM computers, a Windows version that needs no installing, a plain Linux archive with an install script, and checksums.

### Little note for the first time you open it!!!

I'm broke with no money. Money is needed to sign certificates on Apple and Microsoft developer accounts. Your system will warn you once, but it's not a virus I swear.

- **For Windows:** in the blue window, choose **More info**, then **Run anyway**.
- **On macOS:** open Nyckel once and close the warning. Then go to **System Settings, Privacy & Security**, scroll down and choose **Open Anyway**.
- **In AppImage:** right-click the file, open **Properties** and allow it to run as a program. In a terminal: `chmod +x Nyckel-x86_64.AppImage`.

Linux needs a system from 2022 or later (glibc 2.35), sorry!

### Check your download!

You don't even need to take my word, GitHub builds every download from the code you see here. It never builds from my own or someone else's computer! If you're an ultra-skeptic, there are two ways to check yours:

- **Is it the same file?** Compare its checksum with the line for it in [SHA256SUMS](https://github.com/luxenux/nyckel/releases/latest/download/SHA256SUMS). `Get-FileHash Nyckel-Setup.exe` shows it on Windows, `shasum -a 256 Nyckel.dmg` on a Mac and `sha256sum` on Linux!
- **Where does it come from?** Releases after 0.3.2 also carry a signed record of the code and the build that made them, and [GitHub's command line tool](https://cli.github.com) checks it once you are signed in:

  ```sh
  gh attestation verify Nyckel-Setup.exe --repo luxenux/nyckel
  ```

The Windows installer shows the start of the commit it was built from on its first screen. If you, for whatever reason, have a file or files that came from anywhere BUT [the release page](https://github.com/luxenux/nyckel/releases), DO NOT choose **Run anyway**. Your computer will probably implode and your local power grid will be turned to dust.

### Updates

Fret not! Nyckel updates itself. When it starts, it asks GitHub whether a new version exists! If it does, then it'll install it in the background and tells you when it's ready. It'll never interrupt your music, and will auto-install on the next fresh start up, or right away if you choose **Restart**!

- **Installed from a `.deb`, `.rpm` or Arch package?** Nyckel tells you about the new version and installs it when you choose **Update**, 'cause your system asks for your password.
- **Don't like it?** You can turn it off under **Settings, Updates**.

## Set it up

1. **Have a music server.** If you don't have one yet, [Navidrome's guide](https://www.navidrome.org/docs/installation/) is a good place to start. Pretty quick and easy to set up. I had it running on my main pc before I had a NAS, since it uses such little resources.
2. **Open Nyckel and type your server's address**, such as `music.example.com` or `192.168.1.20:4533`. Nyckel's able to figure out which kind of server it is.
3. **Sign in** with your username and password for that server.
4. **Pick light or dark, or match system**, and press play.

Just letting you know, in case you aren't already following this safe practice: A server outside your home needs a secure `https` address. If yours really has none (which is bad), type the address with `http://` in front.

You can add more servers later under **Settings, Accounts**. The equalizer, crossfade, even loudness and streaming quality are under **Settings, Sound**.

## Screenshots

<p align="center">
  <img src="media/home-light.webp" width="49%" alt="The home page in light colours, with a greeting beside the newest album">
  <img src="media/album-dark.webp" width="49%" alt="An album in dark colours">
  <img src="media/player-light.webp" width="49%" alt="The player with its waveform and lyrics">
  <img src="media/lyrics-dark.webp" width="49%" alt="Japanese lyrics with their pronunciation and translation">
  <img src="media/genres-dark.webp" width="49%" alt="A wall of genres">
  <img src="media/queue-light.webp" width="49%" alt="The queue beside the home page, with songs Smart DJ picked">
  <img src="media/year-dark.webp" width="49%" alt="The minutes you listened this year">
  <img src="media/year-light.webp" width="49%" alt="A year in music on one card, ready to save as a picture">
  <img src="media/equalizer-dark.webp" width="98.5%" alt="The ten-band equalizer in Settings">
</p>

## Nyckel's Features!

**Sound**
- Plays your files in their original quality!
- Gapless albums, and crossfade
- A ten-band equalizer with five presets and the option for custom presets!
- Even loudness by song or by album, using ReplayGain
- Smart DJ keeps the music going when your queue runs out, with songs from your library that go well with what you just heard. You can always Turn it off at the top of the queue or under **Settings, Sound** if you hate it :(

**Lyrics**
- Functions like spicetify, light up lyrics when your files or server have the timing
- Second singers, backing vocals, translations and pronunciation
- Can look up missing lyrics online if you turn that on, and prioritizes the version with the best timings!

**Your library**
- Albums, artists, songs, genres, playlists, favourites and star ratings
- Internet radio, downloads, a sleep timer and several accounts
- Search that answers as you type, puts songs first and forgives typos. Press Enter to go through everything it found
- Oh, just a suggestion! Having [Octo-Fiesta](https://github.com/V1ck3s/octo-fiesta) in front of your Navidrome or Subsonic server, search is also capable of finding songs you don't have yet. A small cloud marks them. Searching never downloads anything either. Playing one downloads that song, a click on its cloud does so without playing it, and **Download to Library** on an album's page gets the whole album. Press Play on an album and its missing songs arrive one by one while you listen. Otherwise Nyckel only moves on by itself to songs that are already in your library!

**Discord**
- Yeup, we've got Rich Presence: the song, artist, album, cover and progress. It's off until you turn it on under **Settings, Discord**

**Listening together**
- Hear the same song at the same moment as your friends! Open a room with the button on the side (or press T), and pauses, jumps and song changes happen for everyone
- On the same Navidrome? Your friends see your room in there and hop in with one click. It takes a recent Navidrome, one that knows `playbackReport`
- On different servers? Send them your invitation. The two Nyckels talk to each other directly, and everyone plays the song from their own library. If they don't have it, they sit that one out
- With Discord turned on, your profile carries the invitation too. Whoever accepts it needs Nyckel open with Discord turned on as well
- I line it up with what comes out of your speakers. Some wireless ones are later than they admit, so there's a **Speaker delay** slider too

**Your year in music (wrapped)**
- In December and January, Home invites you to look back: how long you listened, and your artists, songs, albums and genres of the year!
- Every part plays one of your top songs of the year. The sound button turns that off if ya don't wanna listen to it, and your own music comes back when you close it
- Save it as a picture, or turn your top songs into a playlist
- Made on your own computer from your server's play counts! I don't care about your data, keep that stuff to yourself. A recent Navidrome also keeps a history of every play, so you can give Nyckel your password once more to read it, and the numbers are exact.

**QoL**
- It minimizes to tray by default, which is the tab by the clock on Windows and/or Linux (or wherever your tray is located on Linux), in the menu bar and the Dock on a Mac, or not at all if you'd rather it quit. On GNOME you can use **Keep playing when closed** in Settings there, and open Nyckel again to bring its window back!
- Light and dark, in colours taken from the cover that's playing
- Works by keyboard and with screen readers
- A "Less motion" setting that turns the movement off!

## Privacy

If you haven't noticed, Nyckel has no tracking, no ads and no account of its own! I collect literally nothing. Your music, your searches and what you play stay between you and your server, unless you turn on lyrics or Discord or listen together with someone. Internet radio comes straight from the stations you add. Nyckel contacts these other places, and you can turn all of them off in Settings:

- **On GitHub** It asks when it starts and once a day while it stays open. GitHub sees your internet address and the version you have, as it would if you visited the download page. This is on by default!
- **[lrclib.net](https://lrclib.net), for missing lyrics.** It gets the artist, title, album and length of the songs you play. This is off by default!
- **Discord Rich Presence** Nyckel gives the Discord app on your computer the song, artist, album, a link to the cover and how far along you are! Discord puts that on your profile. What it does with it, and who can see it, is between you and Discord. Nothing is shown while the music is paused. This is off until you turn it on.
- **[MusicBrainz](https://musicbrainz.org) and its sister sites [ListenBrainz](https://listenbrainz.org) and [Cover Art Archive](https://coverartarchive.org), for the covers on Discord.** Discord needs a public picture, and a link to a cover on your own server would give away your sign-in. So Nyckel looks for the same cover there, and those three see the artist, album and title of what you play. This only happens while the Discord switch is on and Discord is open.
- **Listening together, only while you're in a room.** On a shared Navidrome, everyone on that server can see your room, what plays in it and who's there. Without a shared server, Nyckel uses [iroh](https://www.iroh.computer) so that the two of you can find each other. Its public servers see your internet address and pass on encrypted messages when nothing else gets through, but they can't read them. You and your friends see each other's internet address, your user name and the song's title, artist, album and length. No music is ever sent! Opening a room uses this right away, so turn off **Direct connections** under **Settings, Listening together** if you only want people on your own server.
- **An invitation is a key.** Anyone who has it can come in until you close the room, and with Discord turned on, Discord gets it too.

For your year in music, Nyckel writes down which songs you play and when. That stays in the settings folder on your computer. You can turn it off or delete it under **Settings, Your year in music**.

Your password is never saved!!! Nyckel keeps a sign-in token in a file on your computer instead, it's located here:

| System | Settings | Pictures it can fetch again |
| --- | --- | --- |
| Linux | `~/.config/nyckel` | `~/.cache/nyckel` |
| Windows | `%APPDATA%\Nyckel` | `%LOCALAPPDATA%\Nyckel\Cache` |
| macOS | `~/Library/Application Support/Nyckel` | `~/Library/Caches/Nyckel` |

Nyckel keeps up to 128 MiB of cover art on disk across your servers. When it needs space, it removes the covers used least recently.

## Not there yet

- Editing smart playlists, browsing by folder and share links

## Build it yourself

You need [Rust](https://rustup.rs). On Linux you also need the headers for ALSA and OpenSSL (`libasound2-dev libssl-dev pkg-config` on Debian and Ubuntu, `alsa-lib-devel openssl-devel` on Fedora, `alsa-lib openssl` on Arch).

```sh
git clone https://github.com/luxenux/nyckel
cd nyckel
cargo run --release
```

A copy you build yourself never looks for updates, so nothing replaces your changes!

`cargo test` runs the tests. The scripts that make each installer are in [`packaging`](packaging). [`packaging/installer.py`](packaging/installer.py) draws what the Windows and Mac ones show, from the app's own colours and lettering; run it again when those change. [The build](.github/workflows/build.yml) installs and starts every one of them on a clean system before a release goes out.

[`demo`](demo) makes a small made-up music library and serves it with Navidrome on your own computer, which is handy for trying things out. The covers, songs and lyrics in the pictures above come from there.

## License

Nyckel is free software under the [GNU General Public License, version 3 or later](LICENSE). The font is [Rubik](https://github.com/googlefonts/rubik) and the icons are [Phosphor](https://phosphoricons.com). Each download lists the licenses of everything built into it.

Inspired by [Feishin](https://github.com/jeffvli/feishin).

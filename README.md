# Riddim

A small, fast desktop player for Spotify Premium, for Windows and Mac. Written in
Rust.

The goal is a snappy app that never makes you sit and wait. Features that get in the
way of that are left out.

![A playlist sorted by its star ratings, with a red marble record in the sidebar](docs/screenshots/playlist.png)

| | |
| --- | --- |
| ![Home as a board, in the Catppuccin theme](docs/screenshots/home.png) | ![Lyrics that follow the song](docs/screenshots/lyrics.png) |
| ![The queue in its side panel](docs/screenshots/queue.png) | ![An album in the light theme](docs/screenshots/light.png) |

<sub>The music in the screenshots is made up.</sub>

## Features

### Library

- **Home**: your own page of albums, artists, songs, playlists, podcasts, recents, new releases and your rated songs
- **Star ratings**: half stars, sortable
- **Playlists**: create, delete, drag songs in, several at once with Ctrl or Shift
- **Folders** for playlists
- **Favourites**: songs, albums, artists and podcasts
- **Podcasts**: at any speed from 0.5× to 3×
- **Search**: songs, artists, albums, playlists and podcasts
- **Find on a page**: within a playlist, an album, an artist or a podcast

**Synced with Spotify**: playlists, folders, liked songs, albums, artists and podcasts.

**Only on your computer**: Home and ratings.

### Playback

- **Sound**: your choice of quality up to lossless, crossfade, volume levelling, exclusive mode
- **Equalizer**: ten bands, eight presets (Windows 11, macOS 14.2)
- **Queue**: in a side panel, drag songs in
- **Devices**: move the music to your phone, a speaker or another computer, and back
- **Tray** (Windows): a small player on its icon, and the window can close to it
- **Shuffle**: truly random
- **Lyrics**
- **Discord status**: the song, its cover and the time

### Look

- **Themes**: ten, among them Catppuccin, Dracula and Nord, with any accent colour
- **Layout**: shelves or a board for Home, compact list, resizable side panels
- **Vinyl**: any colour, 16 finishes from marble to splatter, a tonearm that follows the song and seeks when you drag it, a flip or swap between songs, wear on records you play a lot

## Numbers

| | Riddim | Measured on |
| --- | --- | --- |
| Memory while playing, with Soloist | about 61 MB; Spotify's own app uses about 1 GB while idle (916 to 1,116 MB) | Windows, in Task Manager |
| Memory while playing, with Soloist | about 117 MB | Mac, M4 |
| Size of the program | 26 MB, and 23 MB for Soloist | Windows |

Measured in December 2026, each on one computer.

## Setup

You need Spotify Premium and an API key.

### Get your API key

Get it from Spotify, at **<https://developer.spotify.com/dashboard/soloist>**:

1. Log in with your Spotify Premium account.
2. Generate a key and copy it.

Everyone needs their own. Do not share it.

### Windows

For 64-bit Intel and AMD computers.

1. Download [Riddim-Windows.zip](https://github.com/Kahoiz/riddim-player/releases/latest/download/Riddim-Windows.zip),
   unzip it, and put `riddim.exe` anywhere.

2. Start Riddim. It is not signed, so Windows may warn you: choose More info, then
   Run anyway. Sign in to Spotify in the browser that opens.

3. Paste [your API key](#get-your-api-key) under Options, the gear in the top right
   corner, and press Save.

4. Choose "Riddim" once in the device list of the Spotify app, on the same network.
   The app on a phone is enough.

### Mac

For Apple Silicon and macOS 13 or newer.

1. Download [Riddim-Mac.zip](https://github.com/Kahoiz/riddim-player/releases/latest/download/Riddim-Mac.zip),
   unzip it, and move Riddim to Applications.

2. Start Riddim. macOS refuses it the first time: allow it under System Settings >
   Privacy & Security > [Open Anyway](https://support.apple.com/en-us/102445). Sign in to Spotify in the browser that opens.

3. Paste [your API key](#get-your-api-key) under Options, the gear in the top right
   corner, and press Save.

4. Choose "Riddim" once in the device list of the Spotify app, on the same network.
   The app on a phone is enough.
   If "Riddim" is not there, allow it and Spotify under System Settings > Privacy & Security >
   Local Network, and restart Spotify.

### Building it yourself

In the folder with this repository, for Windows with
[Docker](https://docs.docker.com/desktop/setup/install/windows-install/):

```powershell
docker compose run --rm -w /app/app rust cargo build --release --target x86_64-pc-windows-gnu
```

That makes `app\target\x86_64-pc-windows-gnu\release\riddim.exe`.

On a Mac with [Rust](https://rustup.rs) and Xcode's command line tools:

```sh
mac/package.sh
```

That makes `app/target/Riddim.app`, which that Mac opens without a warning. For
other Macs that takes a paid Apple Developer Program membership.

## Updates

Riddim checks GitHub for a newer release when it starts and every hour, installs it,
and offers to restart. It only installs a release that is signed with the key of
Riddim's releases, and shows what is new afterwards.

## Privacy

Riddim does not collect, track or sell your data. It has no server, no accounts and no
analytics.

- **On your computer**: Home, Recents, ratings, settings, API key and sign-in
- **Spotify**: gets what you play, search for and change, as with its own app. Its
  [privacy policy](https://www.spotify.com/legal/privacy-policy/) applies
- **Discord**: gets what you play, only if you turn that on under Options
- **GitHub**: asked for updates, told nothing about you beyond what any download does

You sign in on Spotify's own page. Riddim never sees your password.

## Soloist

[Soloist](https://developer.spotify.com/documentation/soloist) is Spotify's own player
without a window. Riddim runs it hidden to make the sound.

- **Download**: automatic, from Spotify, at the first start
- **API key**: [get your own from Spotify](#get-your-api-key); it stays on your computer
- **Sign-in**: choose "Riddim", with the name of your computer, once in the device list of the Spotify app
- **Song cache**: 2 GB, or what you choose under Options
- **Expiry**: 90 days after Spotify built it; Riddim replaces it by itself

## How it works

- [librespot](https://github.com/librespot-org/librespot) reads the library,
  searches, and creates and changes playlists. The Web API is not used. Artists,
  albums, podcasts and other people's playlists are found the way Spotify's desktop
  app does it; if that ever stops working, a search still finds songs, the artists
  and albums they are from, and your own playlists.
- [Soloist](#soloist) makes the sound. Riddim talks to it over a local socket.
  It has no equalizer, so while that is not flat, Riddim turns Soloist down,
  listens to it through Windows or macOS, and plays the changed sound itself. Nothing
  is saved. macOS asks whether Riddim may record system audio for that.
- [egui](https://github.com/emilk/egui) draws the window.

Settings, ratings and saved lists live in `%LOCALAPPDATA%\riddim` on
Windows, and in `~/Library/Application Support/riddim` on a Mac.

| Folder | What it is |
| --- | --- |
| `app` | Riddim itself |
| `prototype` | Measures librespot: library, search and playback |
| `soloist-test` | Measures Soloist on Windows: time to sound and gaps between songs |

The tests run in the container too:

```sh
docker compose run --rm -w /app/app rust cargo test
```

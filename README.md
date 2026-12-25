# Riddim

A small, fast desktop player for Spotify Premium, for Windows and Mac. Written in
Rust.

![A playlist sorted by its star ratings, with a red marble record in the sidebar](docs/screenshots/playlist.png)

| | |
| --- | --- |
| ![Lyrics that follow the song](docs/screenshots/lyrics.png) | ![The queue](docs/screenshots/queue.png) |
| ![An album in the light theme](docs/screenshots/light.png) | ![A playlist in the Catppuccin theme](docs/screenshots/catppuccin.png) |

<sub>The music in the screenshots is made up.</sub>

## Features

### Library

- **Star ratings**: rate songs in half stars, and sort playlists by rating.
- **Playlists**: create and delete them, and drag songs in. Every change shows in
  Spotify's own apps too.
- **Folders**: group playlists by dragging.
- **Favourites**: the heart saves songs, albums and podcasts.
- **Podcasts**: every episode of the shows you follow.
- **Search**: songs, artists, albums, playlists and podcasts at once.

Ratings and folders stay on your computer. Spotify does not see them.

### Playback

- **Sound**: up to lossless, with volume levelling, a choice of device and exclusive
  mode.
- **Equalizer**: ten bands and eight presets (Windows 11 only).
- **Queue**: add, reorder and remove songs. Shuffle does not touch it.
- **Shuffle**: truly random. Every order is equally likely, and each song plays once.
- **Lyrics**: they follow the song. Click a line to jump to it.
- **Resume**: Riddim opens with the last song, and with those before and after it.
- **Media keys**: these and the media controls of the system work as usual.

### Look

- **Themes**: dark, light, Catppuccin or that of the system, with five accent colours.
- **Layout**: a compact song list, a side panel that folds, and six sizes.
- **Vinyl**: a record spins while the song plays, in eight colours and four finishes.

## Numbers

| | Riddim | Measured on |
| --- | --- | --- |
| Memory while playing, with Soloist | about 61 MB; Spotify's own app uses about 1 GB while idle (916 to 1,116 MB) | Windows, in Task Manager |
| Memory while playing, with Soloist | about 117 MB | Mac, M4 |
| Click until the song is heard | 0.2 to 0.8 seconds | Windows |
| Size of the program | 25 MB, and 23 MB for Soloist | Windows |

Measured in December 2026, each on one computer.

## Setup

You need Spotify Premium and an [API key for Soloist](https://developer.spotify.com/dashboard/soloist),
which [makes the sound](#soloist). Riddim downloads Soloist itself.

### Windows

For 64-bit Intel and AMD computers.

1. Download [Riddim-Windows.zip](https://github.com/Kahoiz/riddim-player/releases/latest/download/Riddim-Windows.zip),
   unzip it, and put `riddim.exe` anywhere.

2. Start Riddim. It is not signed, so Windows may warn you: choose More info, then
   Run anyway. Sign in to Spotify in the browser that opens.

3. When Riddim asks for your API key, paste it under Options, which is the gear in
   the top right corner, and press Save. It says "Saved" once Soloist has it.

4. Choose "Riddim" once in the device list of the Spotify app, on the same network.
   The app on a phone is enough.

### Mac

For Apple Silicon and macOS 13 or newer.

1. The Mac app is not in the releases yet. [Build it yourself](#building-it-yourself),
   and move Riddim to Applications.

2. Start Riddim, and sign in to Spotify in the browser that opens.

3. When Riddim asks for your API key, paste it under Options, which is the gear in
   the top right corner, and press Save. It says "Saved" once Soloist has it.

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
and offers to restart.

## Soloist

[Soloist](https://developer.spotify.com/documentation/soloist) is Spotify's own
player without a window. Spotify does not let Riddim play songs by itself, so it
starts Soloist hidden, tells it what to play, and stops it when you close Riddim.

- **Download**: Spotify does not allow passing Soloist on, so it is not in this
  repository. Riddim gets it from Spotify the first time it starts. If that fails,
  it tries again every minute.
- **API key**: everyone needs one of their own; do not share it. Riddim hands it to
  Soloist, which keeps it on your computer. Paste a new one to replace it.
- **Device list**: you choose "Riddim" in the Spotify app once, on a phone or a
  computer, which signs Soloist in to your account. Riddim does not need the app
  after that.
- **Song cache**: Soloist keeps songs you play, so that they need not be downloaded
  again. That takes up to 2 GB, or what you choose under Options.
- **It expires**: a Soloist stops working 90 days after Spotify built it. After 60
  days Riddim downloads a newer one while you listen, and switches to it at the next
  start. If yours has expired already, it is replaced when Riddim starts. Your key
  and sign-in are kept.

The options page shows which version you have, and whether your key is saved.

## How it works

- [librespot](https://github.com/librespot-org/librespot) reads the library,
  searches, and creates and changes playlists. The Web API is not used. Artists,
  albums, podcasts and other people's playlists are found the way Spotify's desktop
  app does it; if that ever stops working, a search still finds songs, the artists
  and albums they are from, and your own playlists.
- [Soloist](#soloist) makes the sound. Riddim talks to it over a local socket.
  It has no equalizer, so while that is not flat, Riddim turns Soloist down,
  listens to it through Windows, and plays the changed sound itself. Nothing is saved.
- [egui](https://github.com/emilk/egui) draws the window.

Settings, folders, ratings and saved lists live in `%LOCALAPPDATA%\riddim` on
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

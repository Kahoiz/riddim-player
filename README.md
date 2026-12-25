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

- **Star ratings**, from half a star to five, and playlists sorted by them
- **Folders** for your playlists, arranged by dragging
- **A queue of your own**: add, move and remove songs; shuffle leaves it alone
- **Goes on where you left off**: it opens with the last song, and with what comes
  before and after it
- **Lyrics** that move along with the song; a click on a line goes there
- **Search** for songs, artists, albums, playlists and podcasts
- **Podcasts** you follow in a tab of their own, with all their episodes
- **A side panel** that folds to its pictures
- **Liked songs**: add and remove them with the heart on a song, or drag them there.
  The heart on an album or a podcast saves it
- **Playlists**: create and delete them, and add songs by dragging. They are real Spotify
  playlists, so they show up in Spotify's own apps too
- **Sound**: up to lossless, evened out volume, a choice of device, exclusive
  sound, and an equalizer (Windows 11 only)
- **Media keys**, and the song in the media controls of the system
- **Looks**: dark, light and Catppuccin, accent colours, sizes and a compact list
- **A record** that turns with the song, small or large, in the colour and finish you
  like, or another one for each album; or only the cover. Its label shows the cover
  of the album or the picture of the playlist

Ratings and folders are kept on your computer, not in Spotify.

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

1. Build Riddim with [Docker](https://docs.docker.com/desktop/setup/install/windows-install/),
   in the folder with this repository:

   ```powershell
   docker compose run --rm -w /app/app rust cargo build --release --target x86_64-pc-windows-gnu
   ```

   That makes `app\target\x86_64-pc-windows-gnu\release\riddim.exe`. Put it anywhere.

2. Start Riddim, and sign in to Spotify in the browser that opens.

3. When Riddim asks for your API key, paste it under Options, which is the gear in
   the top right corner, and press Save. It says "Saved" once Soloist has it.

4. Choose "Riddim" once in the device list of the Spotify app, on the same network.
   The app on a phone is enough.

### Mac

For Apple Silicon and macOS 13 or newer.

1. Build Riddim with [Rust](https://rustup.rs) and Xcode's command line tools, in
   the folder with this repository:

   ```sh
   mac/package.sh
   ```

   That makes `app/target/Riddim.app`. Move it to Applications.

2. Start Riddim, and sign in to Spotify in the browser that opens.

3. When Riddim asks for your API key, paste it under Options, which is the gear in
   the top right corner, and press Save. It says "Saved" once Soloist has it.

4. Choose "Riddim" once in the device list of the Spotify app, on the same network.
   The app on a phone is enough.
   If "Riddim" is not there, allow it and Spotify under System Settings > Privacy & Security >
   Local Network, and restart Spotify.

### Passing on the Mac app

`mac/package.sh` signs the app without an Apple account, so macOS refuses a copy
that was downloaded until it is allowed under System Settings > Privacy &
Security > [Open Anyway](https://support.apple.com/en-us/102445). Opening it
without a warning takes a Developer ID Application certificate, which needs a
paid Apple Developer Program membership, and Apple's notarization of every
version.

## Updates

Riddim looks for a newer release on GitHub when it starts and every hour, and puts it
in its own place. A banner then offers to restart.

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

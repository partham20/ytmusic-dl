# ytmusic-dl-gui (Rust)

A desktop window for [ytmusic-dl](../README.md): paste a Spotify, YouTube or YouTube Music link
(song, album or playlist) or type `artist - song`, pick format, bitrate and folder, and watch each
track download. Tags and cover art come from ytmusic-dl; this app adds **lyrics**.

Built with [egui](https://github.com/emilk/egui): one small native program on Windows and Linux,
no browser engine or runtime to install. Windows 11 style look with light and dark themes.

![Downloads page, dark theme](docs/screenshot-dark.png)

| Light theme | Settings |
|---|---|
| ![Light theme](docs/screenshot-light.png) | ![Settings](docs/settings-dark.png) |

![Convert page](docs/convert-dark.png)

## Get it

- **Windows:** download `ytmusic-dl-gui-Windows` from the latest **rust-gui** run in the repo's Actions tab,
  unzip it anywhere and run `ytmusic-dl-gui.exe`. Nothing else to install: the `engine` folder holds
  its own ytmusic-dl (no Python needed) and deno, always the version the app was built with.
  On first run the app downloads the latest ffmpeg (about 90 MB, checksum checked) into
  `%LOCALAPPDATA%\ytmusic-dl-gui\data\ffmpeg`; Settings › Advanced › Update ffmpeg gets a newer one.
- **Linux:** `ytmusic-dl-gui-Linux` from the same run, plus ytmusic-dl
  (`python3 -m pip install git+https://github.com/partham20/ytmusic-dl`) and `ffmpeg` on PATH.
- **Build:** `cd rust-gui && cargo build --release` → `target/release/ytmusic-dl-gui(.exe)`

The app uses, in order: the program set in Settings › Advanced, the bundled `engine` folder,
a `ytmusic-dl` next to it or on PATH, then `python -m ytmusic_dl`.

## What it does

| | |
|---|---|
| Sources | everything ytmusic-dl takes: Spotify, YouTube, YouTube Music, search text |
| Formats | mp3, m4a/aac, opus, ogg, flac, wav; bitrate `best` or 64–320 kbps |
| Tags | title, artist, album, track number, year, square cover art (from ytmusic-dl) |
| Lyrics | [LRCLIB](https://lrclib.net) first (free, open, synced): a `.lrc` file next to the song + the lyrics tag inside it |
| Musixmatch | optional fallback with **your own** API key (Settings › Lyrics). Free keys give only part of each song's lyrics; synced needs a paid plan |
| Re-runs | "Skip songs already in folder" keeps a playlist in sync (ytmusic-dl's archive) |
| Convert | turn songs you already have into mp3, m4a, opus, ogg, flac or wav at a chosen bitrate, into a separate folder, keeping tags, cover art and lyrics (`.lrc` too). **Fit to CD** picks the best mp3 bitrate that fits a 700 MB CD. Drop files or folders on the window to add them |
| Layout | Downloads page with progress cards, tracks grouped as Downloading / Waiting / Saved / Failed, and a details pane (file, album, lyrics, Show in folder) |
| Link argument | `ytmusic-dl-gui <link>` starts that download straight away |
| Settings | saved automatically (`%APPDATA%\ytmusic-dl-gui\settings.json`, `~/.config/ytmusic-dl-gui/`) |

Embedded lyrics are plain text by default (every player shows them); tick "embed synced" to put
the timestamped LRC text in the tag instead (Poweramp, MusicBee and foobar2000 scroll it).

## How it talks to ytmusic-dl

It runs `ytmusic-dl --events …` and reads lines starting with `@ytmd ` (JSON: `start`, `progress`,
`done`, `error`). Every other line goes to the Log tab. If the installed ytmusic-dl is too old for `--events`, the app says so and shows the reinstall command. See `src/engine.rs`.

## Tests

`cargo test`: argument building, event parsing, lyrics helpers, lyrics written into
mp3/opus/m4a/flac/ogg files (needs ffmpeg), and the engine against a stand-in ytmusic-dl.
The Python side's `--events` output is tested in `tests/` at the repo root.

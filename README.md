# ytmusic-dl

One tool for songs, albums and playlists from **Spotify**, **YouTube** and **YouTube Music**,
in the format and bitrate you pick, with tags and cover art.
YouTube links go straight through [yt-dlp](https://github.com/yt-dlp/yt-dlp); Spotify links (and plain
search text) go through [spotDL](https://github.com/spotDL/spotify-downloader), which finds each song on
YouTube Music and tags it with Spotify's details and album art.

## Install

Needs Python 3.10+ and `ffmpeg` on your PATH.

```
pip install git+https://github.com/partham20/ytmusic-dl
```

To use your own mirrors instead of PyPI's: `pip install git+https://github.com/partham20/yt-dlp git+https://github.com/partham20/spotify-downloader` afterwards.

## Use

```
ytmusic-dl "https://open.spotify.com/playlist/..." -f mp3 -b 320 -o ~/Music
ytmusic-dl "https://music.youtube.com/playlist?list=..." -f opus
ytmusic-dl "https://youtu.be/..." -f m4a
ytmusic-dl "Anirudh - Hukum" -f flac          # plain text is searched on Spotify
ytmusic-dl-gui                                # small window: link, format, bitrate, folder
```

**Desktop app (Rust):** [`rust-gui/`](rust-gui/README.md) is a fuller window on top of this tool, with per-track
progress and lyrics (LRCLIB, or Musixmatch with your own key). It runs `ytmusic-dl --events`, which prints
one JSON line per track event (`@ytmd {...}`) for front ends.

| Option | Meaning |
|---|---|
| `-f` | `mp3`, `m4a`/`aac`, `opus`, `ogg`, `flac`, `wav` (default `mp3`) |
| `-b` | `best` (default) or kbps: 64, 96, 128, 160, 192, 256, 320 … |
| `-o` | output folder; playlists and albums get their own folder inside |
| `--cookies-from-browser chrome` | private playlists, or Premium's 256k AAC |
| `--no-cover`, `--wide-cover` | skip cover art / keep YouTube's 16:9 thumbnail |
| `--no-archive` | re-download tracks already fetched |
| `--threads N` | Spotify: songs at once (default 4) |
| `--events` | JSON progress lines on stdout, for front ends like the Rust GUI |

Playlists land as `Name/001 - Artist - Title.mp3`, single songs as `Artist - Title.mp3`. An archive
file in the output folder remembers finished tracks, so running the same command again only fetches
songs added since (handy for keeping a playlist in sync).

## Settings file and Spotify keys

Spotify works without keys (spotDL's built-in client). For reliability you can use your own app
from the [Spotify developer dashboard](https://developer.spotify.com/dashboard); then the official API is used.
Put the keys in the settings file (`ytmusic-dl --config-path` shows where) or in the environment
variables `SPOTIFY_CLIENT_ID` / `SPOTIFY_CLIENT_SECRET`. Never pass them on the command line.

```toml
[defaults]
format = "opus"
bitrate = "best"
outdir = "~/Music"

[spotify]
client_id = "..."
client_secret = "..."
```

## About quality

All audio, Spotify included, really comes from YouTube: about **160 kbps Opus** or **128 kbps AAC**
(256 kbps AAC only for Premium accounts, via cookies). Anything higher, and any FLAC/WAV, is a
re-encode: bigger files, same sound. For the best result use `-f opus` or `-f m4a` with `-b best`,
which copy the stream untouched.

## Tests

```
pip install -e .[test] && pytest
```

The end-to-end tests run the real yt-dlp + ffmpeg pipeline on a fake playlist built from local files;
Spotify is tested with spotDL stubbed out. No network needed.

## Versions

Bump `version` in `pyproject.toml` and `__version__` in `ytmusic_dl/__init__.py` with every change,
so `python -m pip install -U git+https://github.com/partham20/ytmusic-dl` picks up new code.

# ytmusic-dl

Download a YouTube Music playlist (or album, or song) in the format and bitrate you pick, with tags,
track numbers and square cover art. Built on [yt-dlp](https://github.com/yt-dlp/yt-dlp).

## Install

Needs Python 3.9+ and `ffmpeg` on your PATH.

```
pip install git+https://github.com/partham20/ytmusic-dl
```

To run on your own yt-dlp mirror instead of PyPI's: `pip install git+https://github.com/partham20/yt-dlp` afterwards.

## Use

```
ytmusic-dl "https://music.youtube.com/playlist?list=..." -f mp3 -b 320 -o ~/Music
ytmusic-dl URL -f opus            # best: keeps YouTube's own Opus stream, no re-encode
ytmusic-dl URL -f m4a             # best: keeps the AAC stream as is
ytmusic-dl URL -f flac            # lossless container (bitrate ignored)
ytmusic-dl-gui                    # small window: URL, format, bitrate, folder
```

| Option | Meaning |
|---|---|
| `-f` | `mp3`, `m4a`/`aac`, `opus`, `ogg`, `flac`, `wav` (default `mp3`) |
| `-b` | `best` (default) or kbps: 64, 96, 128, 160, 192, 256, 320 … |
| `-o` | output folder; a folder per playlist is made inside |
| `--cookies-from-browser chrome` | for private playlists, or Premium's 256k AAC |
| `--no-cover`, `--wide-cover` | skip cover art / keep the 16:9 thumbnail |
| `--no-archive` | re-download tracks already fetched |

Files land as `Playlist Name/001 - Artist - Title.mp3`. A small archive file in the output folder
remembers finished tracks, so running the same command again only fetches songs added since.

## About quality

YouTube Music serves about **160 kbps Opus** or **128 kbps AAC** (256 kbps AAC only for Premium accounts,
via cookies). Anything higher, and any FLAC/WAV, is a re-encode of that: bigger files, same sound.
For the best result use `-f opus` or `-f m4a` with `-b best`, which copy the stream untouched.
`mp3 -b best` uses VBR V0.

## Tests

```
pip install -e .[test] && pytest
```

The end-to-end tests run the real yt-dlp + ffmpeg pipeline on a fake playlist built from local files,
so they don't need network access.

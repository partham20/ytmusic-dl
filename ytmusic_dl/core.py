"""Shared settings and checks, and routing a link to the right downloader."""

from __future__ import annotations

import os
import re
from dataclasses import dataclass, field

# name -> (codec for yt-dlp, spotDL format, lossless, can embed cover)
FORMATS = {
    "mp3": ("mp3", "mp3", False, True),
    "m4a": ("m4a", "m4a", False, True),
    "aac": ("m4a", "m4a", False, True),
    "opus": ("opus", "opus", False, True),
    "ogg": ("vorbis", "ogg", False, True),
    "flac": ("flac", "flac", True, True),
    "wav": ("wav", "wav", True, False),
}
BITRATE_PRESETS = ("best", "64", "96", "128", "160", "192", "256", "320")
MAX_KBPS = {"mp3": 320, "m4a": 512, "aac": 512, "opus": 510, "ogg": 500}
# What YouTube / YouTube Music actually serve (Spotify songs are fetched from there too):
# ~160 kbps Opus or 128 kbps AAC; 256 kbps AAC only for Premium accounts, via cookies.
SOURCE_KBPS = 160


class OptionError(ValueError):
    pass


@dataclass
class Settings:
    url: str
    fmt: str = "mp3"
    bitrate: str = "best"
    outdir: str = "."
    template: str | None = None  # None = a sensible default per source
    cover: bool = True
    square_cover: bool = True
    archive: bool = True
    cookies: str | None = None
    cookies_from_browser: str | None = None
    quiet: bool = False
    spotify_client_id: str | None = None
    spotify_client_secret: str | None = None
    threads: int = 4
    events: bool = False  # JSON progress lines on stdout, for the GUI
    extra: dict = field(default_factory=dict)  # raw yt-dlp options, win over ours


def kbps(s: Settings) -> str:
    return s.bitrate.lower().removesuffix("kbps").removesuffix("k")


def archive_path(s: Settings, source: str) -> str:
    """Remembers finished tracks, so re-running only fetches new songs."""
    return os.path.join(s.outdir, f".ytmusic-dl-{source}-{s.fmt.lower()}-{kbps(s)}.txt")


def check(s: Settings) -> list[str]:
    """Validate settings. Returns warnings; raises OptionError on bad input."""
    fmt = s.fmt.lower()
    if fmt not in FORMATS:
        raise OptionError(f"unknown format {s.fmt!r}; pick one of {', '.join(FORMATS)}")
    if not s.url.strip():
        raise OptionError("no link or search text given")
    warnings = []
    br = kbps(s)
    lossless = FORMATS[fmt][2]
    if br != "best":
        if not br.isdigit() or not 32 <= int(br) <= 512:
            raise OptionError(f"bitrate must be 'best' or 32-512 kbps, got {s.bitrate!r}")
        if lossless:
            warnings.append(f"{fmt} is lossless; bitrate {br} is ignored")
        elif int(br) > MAX_KBPS[fmt]:
            raise OptionError(f"{fmt} goes up to {MAX_KBPS[fmt]} kbps, got {br}")
        elif int(br) > SOURCE_KBPS:
            warnings.append(
                f"the audio comes from YouTube at about {SOURCE_KBPS} kbps (256 kbps AAC only with Premium cookies); "
                f"{br} kbps is a re-encode and won't sound better"
            )
    if lossless:
        warnings.append(f"{fmt} from a lossy YouTube source is bigger, not better quality")
    if fmt == "wav" and s.cover:
        warnings.append("wav can't hold cover art or most tags")
    return warnings


SPOTIFY = re.compile(r"^(spotify:|https?://(open|play)\.spotify\.com/)", re.I)
URL = re.compile(r"^https?://", re.I)


def source_of(url: str) -> str:
    """'spotify' for Spotify links and plain search text, 'youtube' for any other link."""
    url = url.strip()
    if SPOTIFY.match(url) or not URL.match(url):
        return "spotify"
    return "youtube"  # youtube.com, youtu.be, music.youtube.com (and anything else yt-dlp knows)


def download(s: Settings, log=print) -> int:
    """Download a link (or search text). Returns 0 when every track worked."""
    for w in check(s):
        log(f"note: {w}")
    os.makedirs(s.outdir, exist_ok=True)
    if source_of(s.url) == "spotify":
        from . import spotify

        return spotify.download(s, log)
    from . import youtube

    return youtube.download(s)

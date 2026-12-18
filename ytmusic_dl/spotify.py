"""Spotify links and search text, through spotDL (it finds each song on YouTube Music)."""

from __future__ import annotations

import os
import re

from . import events
from .core import FORMATS, OptionError, Settings, archive_path, kbps

LIST_TEMPLATE = "{list-name}/{list-position} - {artists} - {title}.{output-ext}"
SONG_TEMPLATE = "{artists} - {title}.{output-ext}"
IS_LIST = re.compile(r"(/|:)(playlist|album|artist)(/|:)", re.I)


def bitrate_arg(s: Settings) -> str:
    if FORMATS[s.fmt.lower()][2]:
        return "disable"  # lossless: no bitrate
    br = kbps(s)
    return "auto" if br == "best" else f"{br}k"  # auto = keep YouTube's own rate, copy when possible


def build_settings(s: Settings) -> dict:
    template = s.template or (LIST_TEMPLATE if IS_LIST.search(s.url) else SONG_TEMPLATE)
    yt_args = f"--cookies-from-browser {s.cookies_from_browser}" if s.cookies_from_browser else None
    return {
        "format": FORMATS[s.fmt.lower()][1],
        "bitrate": bitrate_arg(s),
        "output": os.path.join(s.outdir, template),
        "overwrite": "skip",
        "archive": archive_path(s, "spotify") if s.archive else None,
        "audio_providers": ["youtube-music", "youtube"],
        "lyrics_providers": [],
        "skip_album_art": not s.cover,
        "cookie_file": s.cookies,
        "yt_dlp_args": yt_args,
        "threads": s.threads,
        "log_level": "ERROR" if s.quiet or s.events else "INFO",
        "simple_tui": True,
    }


def client_args(s: Settings) -> dict:
    """Your own Spotify app keys switch spotDL to the official Web API; without them it
    uses its built-in keyless client."""
    from spotdl.utils.config import DEFAULT_CONFIG

    own = bool(s.spotify_client_id and s.spotify_client_secret)
    return {
        "client_id": s.spotify_client_id if own else DEFAULT_CONFIG["client_id"],
        "client_secret": s.spotify_client_secret if own else DEFAULT_CONFIG["client_secret"],
        "use_official_api": own,
        "headless": True,
        "no_cache": True,
    }


def download(s: Settings, log=print) -> int:
    try:
        from spotdl import Spotdl
    except ImportError as e:  # pragma: no cover
        raise OptionError("Spotify needs spotDL: pip install spotdl") from e
    try:
        sp = Spotdl(**client_args(s), downloader_settings=build_settings(s))
        songs = sp.search([s.url.strip()])
    except Exception as e:  # network, rate limit, bad keys: say so instead of a traceback
        log(f"Spotify lookup failed: {type(e).__name__}: {e}")
        return 1
    if not songs:
        log("nothing found on Spotify for that link or text")
        return 1
    if s.events:
        for i, song in enumerate(songs, 1):
            events.emit("start", **song_fields(song, i))
        hook_progress(sp)
    results = sp.download_songs(songs)
    failed = [song.display_name for song, path in results if path is None]
    for name in failed:
        log(f"failed: {name}")
    if s.events:
        for i, (song, path) in enumerate(results, 1):
            if path is None:
                events.emit("error", id=song_fields(song, i)["id"], msg="download failed")
            else:
                events.emit("done", file=str(path), **song_fields(song, i))
    return 1 if failed else 0


def song_fields(song, i: int) -> dict:
    return {
        "id": str(getattr(song, "song_id", None) or getattr(song, "url", None) or getattr(song, "display_name", i)),
        "index": getattr(song, "list_position", None) or i,
        "title": getattr(song, "name", None) or getattr(song, "display_name", ""),
        "artist": getattr(song, "artist", "") or "",
        "album": getattr(song, "album_name", "") or "",
        "duration": getattr(song, "duration", None),
    }


def hook_progress(sp) -> None:
    """Per-song percentages from spotDL's progress handler, where this spotDL version has one."""
    ph = getattr(getattr(sp, "downloader", None), "progress_handler", None)
    if ph is None or not hasattr(ph, "update_callback"):
        return

    def cb(tracker, message):
        try:
            song = tracker.song
            events.emit("progress", id=song_fields(song, 0)["id"], percent=float(tracker.progress), status=str(message))
        except Exception:  # never break a download over a progress line
            pass

    ph.update_callback = cb

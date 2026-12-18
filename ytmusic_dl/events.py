"""Machine-readable progress for front ends (the Rust GUI): one JSON object per line on
stdout, each line starting with "@ytmd ". Anything else on stdout/stderr is ordinary log."""

from __future__ import annotations

import json
import sys
import threading

PREFIX = "@ytmd "
_lock = threading.Lock()


def emit(event: str, **data) -> None:
    line = PREFIX + json.dumps({"event": event, **data}, ensure_ascii=True, default=str)
    with _lock:
        print(line, file=sys.stdout, flush=True)


def track(info: dict) -> dict:
    """The fields a front end shows and uses for lyrics lookups."""
    artist = info.get("artist") or info.get("creator") or info.get("uploader") or ""
    if artist.endswith(" - Topic"):
        artist = artist[: -len(" - Topic")]
    return {
        "id": str(info.get("id") or ""),
        "index": info.get("playlist_index"),
        "title": info.get("track") or info.get("title") or "",
        "artist": artist,
        "album": info.get("album") or "",
        "duration": info.get("duration"),
    }

"""YouTube and YouTube Music links, straight through yt-dlp."""

from __future__ import annotations

import os
import re

from yt_dlp import YoutubeDL
from yt_dlp.postprocessor.ffmpeg import FFmpegPostProcessor
from yt_dlp.postprocessor.metadataparser import MetadataParserPP

from .core import FORMATS, Settings, archive_path, kbps

# Playlists and albums get their own folder and a 001 number; single songs don't.
PLAYLIST_TEMPLATE = (
    "%(playlist_title,playlist|Playlist)s/%(playlist_index|0)03d - %(artist,creator,uploader|Unknown)s - %(title)s.%(ext)s"
)
SONG_TEMPLATE = "%(artist,creator,uploader|Unknown)s - %(title)s.%(ext)s"
IS_LIST = re.compile(r"[?&]list=|/playlist|/channel/|/@|/browse/|/c/|/user/", re.I)
# Crop YouTube's 16:9 thumbnails to a square album cover.
SQUARE_CROP = "crop='if(gt(ih,iw),iw,ih)':'if(gt(iw,ih),ih,iw)'"
BEST_PICK = {"m4a": "bestaudio[ext=m4a]/bestaudio/best", "opus": "bestaudio[acodec=opus]/bestaudio/best"}


def template_for(s: Settings) -> str:
    return s.template or (PLAYLIST_TEMPLATE if IS_LIST.search(s.url) else SONG_TEMPLATE)


def build_options(s: Settings) -> dict:
    fmt = s.fmt.lower()
    codec, _, lossless, can_cover = FORMATS[fmt]
    br = kbps(s)
    if lossless:
        quality = None
    elif br == "best":
        # mp3/ogg: best VBR. m4a/opus: None keeps the original stream when codecs match (no re-encode).
        quality = "0" if codec in ("mp3", "vorbis") else None
    else:
        quality = br

    pps = [
        {
            "key": "MetadataParser",
            "when": "pre_process",
            "actions": [
                # "Artist - Topic" channels -> "Artist"
                (MetadataParserPP.Actions.REPLACE, "uploader", r" - Topic$", ""),
                (MetadataParserPP.Actions.REPLACE, "channel", r" - Topic$", ""),
                # playlist position becomes the track number
                (MetadataParserPP.Actions.INTERPRET, "%(playlist_index|)s", "%(meta_track)s"),
            ],
        },
        {"key": "FFmpegExtractAudio", "preferredcodec": codec, "preferredquality": quality},
        {"key": "FFmpegMetadata", "add_metadata": True, "add_chapters": False},
    ]
    opts = {
        "format": BEST_PICK.get(codec, "bestaudio/best") if br == "best" else "bestaudio/best",
        "outtmpl": {"default": os.path.join(s.outdir, template_for(s))},
        "postprocessors": pps,
        "ignoreerrors": True,  # one blocked track shouldn't stop the playlist
        "noplaylist": False,
        "quiet": s.quiet,
        "no_warnings": s.quiet,
        "overwrites": False,
        "windowsfilenames": True,
    }
    if s.cover and can_cover:
        opts["writethumbnail"] = True
        pps.append({"key": "FFmpegThumbnailsConvertor", "format": "jpg", "when": "before_dl"})
        pps.append({"key": "EmbedThumbnail", "already_have_thumbnail": False})
    if s.archive:
        opts["download_archive"] = archive_path(s, "youtube")
    if s.cookies:
        opts["cookiefile"] = s.cookies
    if s.cookies_from_browser:
        opts["cookiesfrombrowser"] = (s.cookies_from_browser,)
    opts.update(s.extra)
    return opts


class SquareCoverPP(FFmpegPostProcessor):
    """Crops the downloaded thumbnail to a centred square, like an album cover."""

    def run(self, info):
        for t in info.get("thumbnails") or []:
            path = t.get("filepath")
            if path and os.path.exists(path):
                root, ext = os.path.splitext(path)
                tmp = f"{root}.square{ext}"
                self.real_run_ffmpeg([(path, [])], [(tmp, ["-vf", SQUARE_CROP, "-q:v", "2"])])
                os.replace(tmp, path)
        return [], info


def make_ydl(s: Settings, **extra) -> YoutubeDL:
    ydl = YoutubeDL({**build_options(s), **extra})
    if s.cover and FORMATS[s.fmt.lower()][3] and s.square_cover:
        ydl.add_post_processor(SquareCoverPP(ydl), when="before_dl")  # runs after the jpg conversion
    return ydl


def download(s: Settings) -> int:
    with make_ydl(s) as ydl:
        return ydl.download([s.url.strip()])

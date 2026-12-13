"""Builds yt-dlp options for a playlist download and runs it."""

from __future__ import annotations

import os
from dataclasses import dataclass, field

from yt_dlp import YoutubeDL
from yt_dlp.postprocessor.ffmpeg import FFmpegPostProcessor
from yt_dlp.postprocessor.metadataparser import MetadataParserPP

# name -> (ffmpeg codec for FFmpegExtractAudio, lossless, can embed cover, format pick for "best")
FORMATS = {
    "mp3": ("mp3", False, True, "bestaudio/best"),
    "m4a": ("m4a", False, True, "bestaudio[ext=m4a]/bestaudio/best"),
    "aac": ("m4a", False, True, "bestaudio[ext=m4a]/bestaudio/best"),
    "opus": ("opus", False, True, "bestaudio[acodec=opus]/bestaudio/best"),
    "ogg": ("vorbis", False, True, "bestaudio/best"),
    "flac": ("flac", True, True, "bestaudio/best"),
    "wav": ("wav", True, False, "bestaudio/best"),
}
BITRATE_PRESETS = ("best", "64", "96", "128", "160", "192", "256", "320")
MAX_KBPS = {"mp3": 320, "m4a": 512, "aac": 512, "opus": 510, "ogg": 500}
# What YouTube Music actually serves: ~160 kbps Opus or 128 kbps AAC
# (256 kbps AAC only for Premium accounts, via cookies).
SOURCE_KBPS = 160

DEFAULT_TEMPLATE = "%(playlist_title,playlist|Playlist)s/%(playlist_index|0)03d - %(artist,creator,uploader|Unknown)s - %(title)s.%(ext)s"
# Crop YouTube's 16:9 thumbnails to a square album cover.
SQUARE_CROP = "crop='if(gt(ih,iw),iw,ih)':'if(gt(iw,ih),ih,iw)'"


class OptionError(ValueError):
    pass


@dataclass
class Settings:
    url: str
    fmt: str = "mp3"
    bitrate: str = "best"
    outdir: str = "."
    template: str = DEFAULT_TEMPLATE
    cover: bool = True
    square_cover: bool = True
    archive: bool = True
    cookies: str | None = None
    cookies_from_browser: str | None = None
    quiet: bool = False
    extra: dict = field(default_factory=dict)  # raw yt-dlp options, wins over ours


def check(s: Settings) -> list[str]:
    """Validate settings. Returns warnings; raises OptionError on bad input."""
    fmt = s.fmt.lower()
    if fmt not in FORMATS:
        raise OptionError(f"unknown format {s.fmt!r}; pick one of {', '.join(FORMATS)}")
    if not s.url:
        raise OptionError("no playlist URL given")
    warnings = []
    br = s.bitrate.lower().removesuffix("k").removesuffix("kbps")
    lossless = FORMATS[fmt][1]
    if br != "best":
        if not br.isdigit() or not 32 <= int(br) <= 512:
            raise OptionError(f"bitrate must be 'best' or 32-512 kbps, got {s.bitrate!r}")
        if lossless:
            warnings.append(f"{fmt} is lossless; bitrate {br} is ignored")
        elif int(br) > MAX_KBPS[fmt]:
            raise OptionError(f"{fmt} goes up to {MAX_KBPS[fmt]} kbps, got {br}")
        elif int(br) > SOURCE_KBPS:
            warnings.append(
                f"YouTube Music streams are about {SOURCE_KBPS} kbps (256 kbps AAC only with Premium cookies); "
                f"{br} kbps is a re-encode and won't sound better"
            )
    if lossless:
        warnings.append(f"{fmt} from a lossy YouTube source is bigger, not better quality")
    if fmt == "wav" and s.cover:
        warnings.append("wav can't hold cover art or most tags")
    return warnings


def _bitrate(s: Settings) -> str:
    return s.bitrate.lower().removesuffix("kbps").removesuffix("k")


def build_options(s: Settings) -> dict:
    fmt = s.fmt.lower()
    codec, lossless, can_cover, best_pick = FORMATS[fmt]
    br = _bitrate(s)
    if lossless:
        quality = None
    elif br == "best":
        # mp3: VBR V0. m4a/opus: None keeps the original stream when codecs match (no re-encode).
        quality = "0" if fmt in ("mp3", "ogg") else None
    else:
        quality = br

    cover = s.cover and can_cover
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
        "format": best_pick if br == "best" else "bestaudio/best",
        "outtmpl": {"default": os.path.join(s.outdir, s.template)},
        "postprocessors": pps,
        "ignoreerrors": True,  # one blocked track shouldn't stop the playlist
        "noplaylist": False,
        "quiet": s.quiet,
        "no_warnings": s.quiet,
        "overwrites": False,
        "windowsfilenames": True,
    }
    if cover:
        opts["writethumbnail"] = True
        pps.append({"key": "FFmpegThumbnailsConvertor", "format": "jpg", "when": "before_dl"})
        pps.append({"key": "EmbedThumbnail", "already_have_thumbnail": False})
    if s.archive:
        # remembers finished tracks, so re-running only fetches new songs
        opts["download_archive"] = os.path.join(s.outdir, f".ytmusic-dl-{fmt}-{br}.txt")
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
    if s.cover and FORMATS[s.fmt.lower()][2] and s.square_cover:
        ydl.add_post_processor(SquareCoverPP(ydl), when="before_dl")  # runs after the jpg conversion
    return ydl


def download(s: Settings, log=print) -> int:
    """Run the download. Returns yt-dlp's exit code (0 = all fine)."""
    for w in check(s):
        log(f"note: {w}")
    os.makedirs(s.outdir, exist_ok=True)
    with make_ydl(s) as ydl:
        return ydl.download([s.url])

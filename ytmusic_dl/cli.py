import argparse
import sys

from . import __version__
from .core import BITRATE_PRESETS, DEFAULT_TEMPLATE, FORMATS, OptionError, Settings, download


def parse(argv=None) -> Settings:
    p = argparse.ArgumentParser(
        prog="ytmusic-dl",
        description="Download a YouTube Music playlist (or song/album) in the format and bitrate you pick.",
    )
    p.add_argument("url", help="music.youtube.com or youtube.com playlist/album/song URL")
    p.add_argument("-f", "--format", default="mp3", choices=list(FORMATS), help="audio format (default mp3)")
    p.add_argument("-b", "--bitrate", default="best",
                   help=f"kbps, e.g. {', '.join(BITRATE_PRESETS[1:])}, or 'best' (default)")
    p.add_argument("-o", "--outdir", default=".", help="where to save (a folder per playlist is made inside)")
    p.add_argument("--template", default=DEFAULT_TEMPLATE, help="yt-dlp output template inside outdir")
    p.add_argument("--no-cover", action="store_true", help="don't embed cover art")
    p.add_argument("--wide-cover", action="store_true", help="keep the 16:9 thumbnail instead of a square crop")
    p.add_argument("--no-archive", action="store_true", help="re-download tracks already fetched")
    p.add_argument("--cookies", help="cookies.txt (for private playlists or Premium 256k AAC)")
    p.add_argument("--cookies-from-browser", metavar="BROWSER", help="e.g. chrome, firefox, edge")
    p.add_argument("-q", "--quiet", action="store_true")
    p.add_argument("-V", "--version", action="version", version=__version__)
    a = p.parse_args(argv)
    return Settings(
        url=a.url, fmt=a.format, bitrate=a.bitrate, outdir=a.outdir, template=a.template,
        cover=not a.no_cover, square_cover=not a.wide_cover, archive=not a.no_archive,
        cookies=a.cookies, cookies_from_browser=a.cookies_from_browser, quiet=a.quiet,
    )


def main(argv=None) -> int:
    s = parse(argv)
    try:
        return download(s, log=lambda m: print(m, file=sys.stderr))
    except OptionError as e:
        print(f"error: {e}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    sys.exit(main())

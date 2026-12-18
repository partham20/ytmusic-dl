import argparse
import sys

from . import __version__, config
from .core import BITRATE_PRESETS, FORMATS, OptionError, Settings, download


def parse(argv=None, env=None) -> Settings:
    p = argparse.ArgumentParser(
        prog="ytmusic-dl",
        description="Download songs, albums and playlists from Spotify, YouTube or YouTube Music "
        "in the format and bitrate you pick. Plain text (e.g. 'artist - song') is searched on Spotify.",
    )
    p.add_argument("url", nargs="?", help="Spotify / YouTube / YouTube Music link, or search text")
    p.add_argument("-f", "--format", choices=list(FORMATS), help="audio format (default mp3)")
    p.add_argument("-b", "--bitrate", help=f"kbps, e.g. {', '.join(BITRATE_PRESETS[1:])}, or 'best' (default)")
    p.add_argument("-o", "--outdir", help="where to save (a folder per playlist/album is made inside)")
    p.add_argument("--template", help="output template (yt-dlp style for YouTube, spotDL style for Spotify)")
    p.add_argument("--no-cover", action="store_true", help="don't embed cover art")
    p.add_argument("--wide-cover", action="store_true", help="YouTube: keep the 16:9 thumbnail, no square crop")
    p.add_argument("--no-archive", action="store_true", help="re-download tracks already fetched")
    p.add_argument("--cookies", help="cookies.txt (private playlists, Premium 256k AAC)")
    p.add_argument("--cookies-from-browser", metavar="BROWSER", help="e.g. chrome, firefox, edge")
    p.add_argument("--threads", type=int, default=4, help="Spotify: songs downloaded at once (default 4)")
    p.add_argument("--config", help="settings file (default: see --config-path)")
    p.add_argument("--config-path", action="store_true", help="print where the settings file is read from")
    p.add_argument("-q", "--quiet", action="store_true")
    p.add_argument("--events", action="store_true",
                   help="print JSON progress lines ('@ytmd {...}') on stdout, for front ends like the GUI")
    p.add_argument("-V", "--version", action="version", version=__version__)
    a = p.parse_args(argv)
    if a.config_path:
        print(a.config or config.default_path())
        sys.exit(0)
    if not a.url:
        p.error("give a link or search text")
    cfg = config.load(a.config, env=env if env is not None else __import__("os").environ)
    d = cfg["defaults"]
    return Settings(
        url=a.url,
        fmt=a.format or d.get("format", "mp3"),
        bitrate=str(a.bitrate or d.get("bitrate", "best")),
        outdir=a.outdir or d.get("outdir", "."),
        template=a.template,
        cover=not a.no_cover,
        square_cover=not a.wide_cover,
        archive=not a.no_archive,
        cookies=a.cookies,
        cookies_from_browser=a.cookies_from_browser,
        quiet=a.quiet,
        threads=a.threads,
        events=a.events,
        spotify_client_id=cfg["spotify"].get("client_id"),
        spotify_client_secret=cfg["spotify"].get("client_secret"),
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

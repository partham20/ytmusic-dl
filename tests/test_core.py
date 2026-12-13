import pytest

from ytmusic_dl.cli import parse
from ytmusic_dl.core import FORMATS, OptionError, Settings, check
from ytmusic_dl.youtube import build_options

URL = "https://music.youtube.com/playlist?list=PLx"


def pp(opts, key):
    return next(p for p in opts["postprocessors"] if p["key"] == key)


@pytest.mark.parametrize("fmt", list(FORMATS))
def test_every_format_builds(fmt):
    opts = build_options(Settings(URL, fmt=fmt))
    assert pp(opts, "FFmpegExtractAudio")["preferredcodec"] == FORMATS[fmt][0]


def test_bitrate_passed_through():
    opts = build_options(Settings(URL, fmt="mp3", bitrate="192k"))
    assert pp(opts, "FFmpegExtractAudio")["preferredquality"] == "192"


def test_best_keeps_original_stream_for_m4a_and_opus():
    for fmt in ("m4a", "opus"):
        opts = build_options(Settings(URL, fmt=fmt))
        assert pp(opts, "FFmpegExtractAudio")["preferredquality"] is None
    assert "ext=m4a" in build_options(Settings(URL, fmt="m4a"))["format"]


def test_lossless_ignores_bitrate():
    opts = build_options(Settings(URL, fmt="flac", bitrate="320"))
    assert pp(opts, "FFmpegExtractAudio")["preferredquality"] is None
    assert any("ignored" in w for w in check(Settings(URL, fmt="flac", bitrate="320")))


def test_wav_has_no_cover():
    opts = build_options(Settings(URL, fmt="wav"))
    assert "writethumbnail" not in opts
    assert all(p["key"] != "EmbedThumbnail" for p in opts["postprocessors"])


def test_high_bitrate_warns_about_source():
    assert any("re-encode" in w for w in check(Settings(URL, fmt="mp3", bitrate="320")))
    assert not check(Settings(URL, fmt="mp3", bitrate="128"))


@pytest.mark.parametrize("fmt,br", [("mp3", "400"), ("mp3", "abc"), ("mp3", "10"), ("xyz", "best")])
def test_bad_input_rejected(fmt, br):
    with pytest.raises(OptionError):
        check(Settings(URL, fmt=fmt, bitrate=br))


def test_archive_is_per_format_and_bitrate(tmp_path):
    opts = build_options(Settings(URL, fmt="opus", bitrate="128", outdir=str(tmp_path)))
    assert opts["download_archive"].endswith(".ytmusic-dl-youtube-opus-128.txt")
    assert "download_archive" not in build_options(Settings(URL, archive=False))


def test_cli_parses():
    s = parse([URL, "-f", "flac", "-o", "out", "--no-cover", "--cookies-from-browser", "firefox", "--config", "/nonexistent"], env={})
    assert (s.fmt, s.outdir, s.cover) == ("flac", "out", False)
    assert build_options(s)["cookiesfrombrowser"] == ("firefox",)


def test_youtube_layout_from_link():
    from ytmusic_dl.youtube import PLAYLIST_TEMPLATE, SONG_TEMPLATE, template_for
    assert template_for(Settings(URL)) == PLAYLIST_TEMPLATE
    assert template_for(Settings("https://www.youtube.com/watch?v=a&list=PLx")) == PLAYLIST_TEMPLATE
    assert template_for(Settings("https://youtu.be/abc")) == SONG_TEMPLATE
    assert template_for(Settings("https://music.youtube.com/watch?v=abc")) == SONG_TEMPLATE

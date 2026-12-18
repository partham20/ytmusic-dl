"""Runs the real yt-dlp + ffmpeg pipeline on a fake YouTube Music playlist made of local files.

YouTube itself isn't needed: the playlist entries look like what yt-dlp gets from
YouTube Music (Opus/AAC streams, 16:9 thumbnail, "Artist - Topic" uploader).
"""

import json
import shutil
import subprocess

import pytest

from ytmusic_dl.core import Settings
from ytmusic_dl.youtube import make_ydl

PL_URL = "https://music.youtube.com/playlist?list=PLtest"

pytestmark = pytest.mark.skipif(not shutil.which("ffmpeg"), reason="needs ffmpeg")


def ff(*args):
    subprocess.run(["ffmpeg", "-loglevel", "error", "-y", *args], check=True)


def probe(path):
    out = subprocess.run(["ffprobe", "-v", "error", "-show_format", "-show_streams", "-of", "json", str(path)],
                         capture_output=True, text=True, check=True).stdout
    return json.loads(out)


@pytest.fixture(scope="module")
def playlist(tmp_path_factory):
    src = tmp_path_factory.mktemp("src")
    ff("-f", "lavfi", "-i", "sine=f=440:d=3", "-c:a", "libopus", "-b:a", "160k", str(src / "a.webm"))
    ff("-f", "lavfi", "-i", "sine=f=660:d=3", "-c:a", "aac", "-b:a", "128k", str(src / "b.m4a"))
    ff("-f", "lavfi", "-i", "color=c=red:s=1280x720", "-frames:v", "1", str(src / "thumb.jpg"))
    thumbs = [{"url": (src / "thumb.jpg").as_uri(), "id": "0"}]

    def entry(i, name, file, ext, acodec, abr):
        return {
            "id": f"id{i}", "title": name, "uploader": f"Artist {i} - Topic", "album": "Test Album",
            "thumbnails": thumbs, "webpage_url": f"https://music.youtube.com/watch?v=id{i}",
            "extractor": "youtube", "extractor_key": "Youtube",
            "formats": [{"format_id": ext, "url": file.as_uri(), "ext": ext, "acodec": acodec,
                         "vcodec": "none", "abr": abr, "protocol": "file"}],
        }

    return {
        "_type": "playlist", "id": "PLtest", "title": "My Mix", "extractor": "youtube:tab",
        "extractor_key": "YoutubeTab", "webpage_url": "https://music.youtube.com/playlist?list=PLtest",
        "entries": [entry(1, "Song One", src / "a.webm", "webm", "opus", 160),
                    entry(2, "Song Two", src / "b.m4a", "m4a", "mp4a.40.2", 128)],
    }


def run(playlist, tmp_path, **kw):
    with make_ydl(Settings(PL_URL, outdir=str(tmp_path), quiet=True, **kw), enable_file_urls=True) as ydl:
        ydl.process_ie_result(dict(playlist), download=True)
    return sorted((tmp_path / "My Mix").iterdir())


def test_mp3_320_with_tags_and_square_cover(playlist, tmp_path):
    files = run(playlist, tmp_path, fmt="mp3", bitrate="320")
    assert [f.name for f in files] == ["001 - Artist 1 - Song One.mp3", "002 - Artist 2 - Song Two.mp3"]
    info = probe(files[0])
    audio = next(s for s in info["streams"] if s["codec_type"] == "audio")
    cover = next(s for s in info["streams"] if s["codec_type"] == "video")
    tags = {k.lower(): v for k, v in info["format"]["tags"].items()}
    assert audio["codec_name"] == "mp3" and int(info["format"]["bit_rate"]) > 300_000
    assert cover["width"] == cover["height"] == 720
    assert tags["artist"] == "Artist 1" and tags["album"] == "Test Album" and tags["track"] == "1"


@pytest.mark.parametrize("fmt,codec", [("opus", "opus"), ("m4a", "aac"), ("flac", "flac"), ("wav", "pcm_s16le"),
                                       ("ogg", "vorbis")])
def test_each_format(playlist, tmp_path, fmt, codec):
    files = run(playlist, tmp_path, fmt=fmt, bitrate="128")
    assert len(files) == 2
    for f in files:
        audio = next(s for s in probe(f)["streams"] if s["codec_type"] == "audio")
        assert audio["codec_name"] == codec


def test_rerun_skips_done_tracks(playlist, tmp_path):
    run(playlist, tmp_path, fmt="opus")
    stamp = [f.stat().st_mtime_ns for f in (tmp_path / "My Mix").iterdir()]
    run(playlist, tmp_path, fmt="opus")
    assert stamp == [f.stat().st_mtime_ns for f in (tmp_path / "My Mix").iterdir()]


def test_best_keeps_source_stream_and_cover(playlist, tmp_path):
    files = run(playlist, tmp_path, fmt="opus")
    info = probe(files[0])  # source was 160k Opus: copied, not re-encoded
    assert next(s for s in info["streams"] if s["codec_type"] == "audio")["codec_name"] == "opus"
    assert 140_000 < int(info["format"]["bit_rate"]) < 200_000
    from mutagen import File
    assert File(files[0]).get("metadata_block_picture")  # cover embedded


def test_single_song_has_no_playlist_folder(playlist, tmp_path):
    song = {k: v for k, v in playlist["entries"][0].items() if not k.startswith("playlist") and k != "__last_playlist_index"}
    with make_ydl(Settings("https://music.youtube.com/watch?v=id1", outdir=str(tmp_path), quiet=True, fmt="mp3"), enable_file_urls=True) as ydl:
        ydl.process_ie_result(song, download=True)
    assert [f.name for f in tmp_path.iterdir() if not f.name.startswith(".")] == ["Artist 1 - Song One.mp3"]


def test_events_for_the_gui(playlist, tmp_path, capsys):
    import json as _json
    run(playlist, tmp_path, fmt="mp3", events=True)
    evs = [_json.loads(l[len("@ytmd "):]) for l in capsys.readouterr().out.splitlines() if l.startswith("@ytmd ")]
    kinds = [e["event"] for e in evs]
    assert kinds.count("start") == 2 and kinds.count("done") == 2 and "progress" in kinds
    done = [e for e in evs if e["event"] == "done"]
    assert done[0]["title"] == "Song One" and done[0]["artist"] == "Artist 1" and done[0]["index"] == 1
    assert done[0]["file"].endswith("001 - Artist 1 - Song One.mp3") and done[0]["album"] == "Test Album"

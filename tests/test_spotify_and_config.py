import pytest

from ytmusic_dl import config, core, spotify
from ytmusic_dl.cli import parse
from ytmusic_dl.core import Settings, source_of


@pytest.mark.parametrize("url,src", [
    ("https://open.spotify.com/playlist/37i9dQZF1DXcBWIGoYBM5M", "spotify"),
    ("https://open.spotify.com/intl-de/track/4cOdK2wGLETKBW3PvgPWqT?si=x", "spotify"),
    ("spotify:album:1DFixLWuPkv3KT3TnV35m3", "spotify"),
    ("Anirudh - Hukum", "spotify"),
    ("https://music.youtube.com/playlist?list=PLx", "youtube"),
    ("https://www.youtube.com/watch?v=abc&list=PLx", "youtube"),
    ("https://youtu.be/abc", "youtube"),
])
def test_routing(url, src):
    assert source_of(url) == src


def test_spotify_settings_playlist_vs_song(tmp_path):
    pl = spotify.build_settings(Settings("https://open.spotify.com/playlist/x", fmt="opus", bitrate="160",
                                         outdir=str(tmp_path)))
    assert pl["format"] == "opus" and pl["bitrate"] == "160k"
    assert pl["output"].endswith("{list-name}/{list-position} - {artists} - {title}.{output-ext}")
    assert pl["archive"].endswith(".ytmusic-dl-spotify-opus-160.txt")
    song = spotify.build_settings(Settings("https://open.spotify.com/track/x"))
    assert song["output"].endswith("{artists} - {title}.{output-ext}") and "{list-name}" not in song["output"]


@pytest.mark.parametrize("fmt,br,want", [("mp3", "best", "auto"), ("m4a", "256k", "256k"), ("flac", "320", "disable"),
                                         ("aac", "best", "auto")])
def test_spotify_bitrate(fmt, br, want):
    assert spotify.bitrate_arg(Settings("x", fmt=fmt, bitrate=br)) == want


def test_spotify_keys_switch_to_official_api():
    keyless = spotify.client_args(Settings("x"))
    assert keyless["use_official_api"] is False and keyless["client_id"]
    own = spotify.client_args(Settings("x", spotify_client_id="id1", spotify_client_secret="sec1"))
    assert (own["client_id"], own["client_secret"], own["use_official_api"]) == ("id1", "sec1", True)


def test_spotify_download_reports_failures(monkeypatch, tmp_path):
    made = {}

    class FakeSong:
        def __init__(self, n):
            self.display_name = n

    class FakeSpotdl:
        def __init__(self, **kw):
            made.update(kw)

        def search(self, q):
            return [FakeSong("A"), FakeSong("B")]

        def download_songs(self, songs):
            return [(songs[0], tmp_path / "a.mp3"), (songs[1], None)]

    import spotdl
    monkeypatch.setattr(spotdl, "Spotdl", FakeSpotdl)
    logs = []
    s = Settings("https://open.spotify.com/album/x", outdir=str(tmp_path), fmt="m4a")
    assert core.download(s, log=logs.append) == 1
    assert "failed: B" in logs and made["downloader_settings"]["format"] == "m4a"


def test_config_file_and_env(tmp_path):
    f = tmp_path / "c.toml"
    f.write_text('[defaults]\nformat = "opus"\noutdir = "~/Music"\n[spotify]\nclient_id = "fileid"\nclient_secret = "filesec"\n')
    cfg = config.load(str(f), env={"SPOTIFY_CLIENT_SECRET": "envsec"})
    assert cfg["spotify"] == {"client_id": "fileid", "client_secret": "envsec"}
    assert cfg["defaults"]["outdir"].endswith("Music") and "~" not in cfg["defaults"]["outdir"]
    s = parse(["Anirudh - Hukum", "--config", str(f)], env={})
    assert (s.fmt, s.spotify_client_id) == ("opus", "fileid")
    assert parse(["x", "-f", "mp3", "--config", str(f)], env={}).fmt == "mp3"  # flag beats file


def test_spotify_events_for_the_gui(monkeypatch, tmp_path, capsys):
    import json

    class Song:
        def __init__(self, n, i):
            self.display_name, self.name, self.artist, self.album_name = f"X - {n}", n, "X", "Alb"
            self.song_id, self.list_position, self.duration = f"sp{i}", i, 200

    class FakeSpotdl:
        def __init__(self, **kw):
            pass

        def search(self, q):
            return [Song("A", 1), Song("B", 2)]

        def download_songs(self, songs):
            return [(songs[0], tmp_path / "a.mp3"), (songs[1], None)]

    import spotdl
    monkeypatch.setattr(spotdl, "Spotdl", FakeSpotdl)
    s = Settings("https://open.spotify.com/album/x", outdir=str(tmp_path), events=True)
    core.download(s, log=lambda m: None)
    evs = [json.loads(l[6:]) for l in capsys.readouterr().out.splitlines() if l.startswith("@ytmd ")]
    assert [e["event"] for e in evs] == ["start", "start", "done", "error"]
    assert evs[2]["file"].endswith("a.mp3") and evs[2]["title"] == "A" and evs[2]["duration"] == 200
    assert parse(["x", "--events"], env={}).events is True

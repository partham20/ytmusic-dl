use lofty::prelude::*;
use lofty::tag::ItemKey;
use serde_json::json;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc;
use std::time::Duration;
use ytmd::engine::{self, build_args, parse_line, Event};
use ytmd::lyrics::{self, Found};
use ytmd::settings::Settings;

fn settings(fmt: &str, br: &str, out: &str) -> Settings {
    Settings {
        format: fmt.into(),
        bitrate: br.into(),
        outdir: out.into(),
        ..Default::default()
    }
}

fn has_pair(a: &[String], k: &str, v: &str) -> bool {
    a.windows(2).any(|w| w[0] == k && w[1] == v)
}

#[test]
fn args_for_ytmusic_dl() {
    let mut s = settings("opus", "best", "/m");
    let a = build_args(&s, "https://music.youtube.com/playlist?list=PLx");
    assert_eq!(a[0], "--events");
    assert!(has_pair(&a, "-f", "opus") && has_pair(&a, "-b", "best") && has_pair(&a, "-o", "/m"));
    assert!(!a.contains(&"--no-cover".into()) && !a.contains(&"--no-archive".into()));
    assert_eq!(
        &a[a.len() - 2..],
        ["--", "https://music.youtube.com/playlist?list=PLx"]
    );
    s.square_cover = false;
    s.archive = false;
    s.cookies_from_browser = "chrome".into();
    let a = build_args(&s, "x");
    assert!(a.contains(&"--wide-cover".into()) && a.contains(&"--no-archive".into()));
    assert!(has_pair(&a, "--cookies-from-browser", "chrome"));
    s.cover = false;
    let a = build_args(&s, "x");
    assert!(a.contains(&"--no-cover".into()) && !a.contains(&"--wide-cover".into()));
}

#[test]
fn parses_events() {
    match parse_line(
        r#"@ytmd {"event": "start", "id": "abc", "index": 3, "title": "Song | x", "artist": "A", "album": "", "duration": null}"#,
    ) {
        Event::Started(t) => assert_eq!(
            (t.id.as_str(), t.index, t.title.as_str()),
            ("abc", Some(3), "Song | x")
        ),
        e => panic!("{e:?}"),
    }
    assert_eq!(
        parse_line(
            r#"@ytmd {"event": "progress", "id": "abc", "percent": 45.2, "speed": 1572864.0, "eta": 65}"#
        ),
        Event::Progress {
            id: "abc".into(),
            percent: 45.2,
            detail: "1.5 MB/s  ETA 1:05".into()
        }
    );
    match parse_line(
        r#"@ytmd {"event": "done", "id": "abc", "file": "/m/a.mp3", "title": "T", "artist": "A", "album": "B", "duration": 200}"#,
    ) {
        Event::Done(t) => assert_eq!(
            (t.file.as_deref(), t.duration),
            (Some("/m/a.mp3"), Some(200.0))
        ),
        e => panic!("{e:?}"),
    }
    match parse_line("ERROR: [youtube] dQw4w9WgXcQ: Video unavailable") {
        Event::Failed { id, .. } => assert_eq!(id.as_deref(), Some("dQw4w9WgXcQ")),
        e => panic!("{e:?}"),
    }
    assert_eq!(
        parse_line("[download] something"),
        Event::Log("[download] something".into())
    );
}

#[test]
fn lyrics_helpers() {
    assert_eq!(
        lyrics::clean_title("Hukum (Official Lyric Video) [4K]"),
        "Hukum"
    );
    assert_eq!(lyrics::clean_title("Song (Remix)"), "Song (Remix)");
    assert_eq!(
        lyrics::first_artist("Anirudh Ravichander, Super Subu"),
        "Anirudh Ravichander"
    );
    assert_eq!(
        lyrics::lrc_to_plain("[00:01.00]one\n[00:02.50][00:09.00] two"),
        "one\ntwo"
    );
    assert_eq!(
        lyrics::clean_musixmatch(
            "a\nb\n...\n\n******* This Lyrics is NOT for Commercial use *******\n(1409)"
        ),
        "a\nb\n..."
    );
    let rec = json!({"syncedLyrics": "[00:01.00]hi", "plainLyrics": "hi", "instrumental": false, "duration": 200.0});
    assert_eq!(
        lyrics::from_lrclib(&rec).unwrap().synced.as_deref(),
        Some("[00:01.00]hi")
    );
    let far = json!({"syncedLyrics": "[00:01.00]far", "duration": 100.0});
    let plain_near = json!({"plainLyrics": "near", "duration": 201.0});
    let synced_near = json!({"syncedLyrics": "[00:01.00]near", "duration": 199.0});
    let pick = lyrics::pick_search(&[far, plain_near, synced_near], Some(200.0)).unwrap();
    assert_eq!(pick.synced.as_deref(), Some("[00:01.00]near"));
    assert!(lyrics::from_lrclib(&json!({"syncedLyrics": null, "plainLyrics": ""})).is_none());
}

fn have_ffmpeg() -> bool {
    Command::new("ffmpeg")
        .arg("-version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("ytmd-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn make_song(path: &Path) {
    let ok = Command::new("ffmpeg")
        .args([
            "-v",
            "error",
            "-y",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:duration=2",
            "-metadata",
            "title=Test Song",
        ])
        .arg(path)
        .status()
        .unwrap()
        .success();
    assert!(ok);
}

/// .lrc next to the song + lyrics tag that players read, for every taggable format.
#[test]
fn lyrics_written_into_each_format() {
    if !have_ffmpeg() {
        eprintln!("skipped: no ffmpeg");
        return;
    }
    let dir = tmp("lyr");
    for fmt in ["mp3", "opus", "m4a", "flac", "ogg"] {
        let file = dir.join(format!("song.{fmt}"));
        make_song(&file);
        let s = Settings {
            format: fmt.into(),
            ..Default::default()
        };
        let found = Found {
            synced: Some("[00:00.50]la la\n[00:01.50]la".into()),
            plain: None,
            instrumental: false,
            source: "test",
        };
        let status = lyrics::apply(&s, &file, &found);
        assert!(
            status.contains("embedded") && status.contains(".lrc"),
            "{fmt}: {status}"
        );
        assert!(file.with_extension("lrc").exists());
        let tagged = lofty::read_from_path(&file).unwrap();
        let tag = tagged.primary_tag().unwrap();
        let got = tag
            .get_string(ItemKey::Lyrics)
            .or_else(|| tag.get_string(ItemKey::UnsyncLyrics));
        assert_eq!(got, Some("la la\nla"), "{fmt}");
        assert_eq!(
            tag.title().as_deref(),
            Some("Test Song"),
            "{fmt}: other tags kept"
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// The GUI engine against a stand-in `ytmusic-dl` that prints what the real one prints with --events.
#[cfg(unix)]
#[test]
fn runs_ytmusic_dl_and_reports_tracks() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tmp("run");
    let fake = dir.join("ytmusic-dl");
    std::fs::write(
        &fake,
        r#"#!/bin/sh
echo "$@" > "$(dirname "$0")/args.txt"
echo '@ytmd {"event": "start", "id": "a1", "index": 1, "title": "One", "artist": "X", "album": "", "duration": 100}'
echo '@ytmd {"event": "progress", "id": "a1", "percent": 50.0, "speed": 2048, "eta": 3}'
echo '[download] plain log line'
echo '@ytmd {"event": "done", "id": "a1", "index": 1, "title": "One", "artist": "X", "album": "", "duration": 100, "file": "/nowhere/One.mp3"}'
echo 'ERROR: [youtube] b2: Video unavailable' >&2
exit 1
"#,
    )
    .unwrap();
    std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
    let mut s = settings("mp3", "320", dir.join("out").to_str().unwrap());
    s.program = fake.to_string_lossy().into_owned();
    s.lyrics = false;
    let (tx, rx) = mpsc::channel();
    let _job = engine::start(&s, "https://music.youtube.com/playlist?list=PLx", tx, || {}).unwrap();
    let mut evs = Vec::new();
    loop {
        let e = rx.recv_timeout(Duration::from_secs(20)).expect("timed out");
        let end = matches!(e, Event::Finished { .. });
        evs.push(e);
        if end {
            break;
        }
    }
    assert!(evs
        .iter()
        .any(|e| matches!(e, Event::Started(t) if t.title == "One")));
    assert!(evs
        .iter()
        .any(|e| matches!(e, Event::Progress { percent, .. } if *percent == 50.0)));
    assert!(evs
        .iter()
        .any(|e| matches!(e, Event::Done(t) if t.file.as_deref() == Some("/nowhere/One.mp3"))));
    assert!(evs
        .iter()
        .any(|e| matches!(e, Event::Failed { id: Some(id), .. } if id == "b2")));
    assert!(evs
        .iter()
        .any(|e| matches!(e, Event::Log(l) if l == "[download] plain log line")));
    assert_eq!(
        evs.last(),
        Some(&Event::Finished {
            ok: false,
            cancelled: false
        })
    );
    let args = std::fs::read_to_string(dir.join("args.txt")).unwrap();
    assert!(args.starts_with("--events -f mp3 -b 320"), "{args}");
    let _ = std::fs::remove_dir_all(&dir);
}

//! Lyrics: LRCLIB first (free, open, synced LRC), then Musixmatch only if the
//! user put their own API key in Settings. Results go into a `.lrc` file next to
//! the song and into the song's own lyrics tag.

use crate::engine::TrackInfo;
use crate::settings::{format_info, Settings};
use lofty::config::WriteOptions;
use lofty::prelude::*;
use lofty::tag::{ItemKey, Tag, TagType};
use serde_json::Value;
use std::path::Path;
use std::time::Duration;

const UA: &str = "ytmusic-dl-gui/0.1 (desktop app; lyrics lookup)";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Found {
    pub synced: Option<String>,
    pub plain: Option<String>,
    pub instrumental: bool,
    pub source: &'static str,
}

fn agent() -> ureq::Agent {
    http(Some(Duration::from_secs(15)))
}

/// An HTTPS client; `timeout` limits each whole call (None for big downloads).
pub(crate) fn http(timeout: Option<Duration>) -> ureq::Agent {
    static TLS: std::sync::Once = std::sync::Once::new();
    TLS.call_once(|| {
        // ring builds everywhere without cmake/NASM; post-quantum key exchange isn't needed here.
        #[allow(deprecated)]
        let _ = rustls::crypto::ring::default_provider().install_default();
    });
    ureq::Agent::config_builder()
        .timeout_global(timeout)
        .timeout_connect(Some(Duration::from_secs(20)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        .http_status_as_error(false)
        .user_agent(UA)
        .build()
        .into()
}

fn nonempty(v: &Value) -> Option<String> {
    v.as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
}

/// "A, B & C" -> "A"; drops "(Official Video)" style noise from titles.
pub fn first_artist(a: &str) -> String {
    a.split([',', '&']).next().unwrap_or(a).trim().to_string()
}

pub fn clean_title(t: &str) -> String {
    let mut out = String::new();
    let mut depth = 0;
    let mut chunk = String::new();
    for c in t.chars() {
        match c {
            '(' | '[' => {
                if depth == 0 {
                    out.push_str(&chunk);
                    chunk.clear();
                }
                depth += 1;
                chunk.push(c);
            }
            ')' | ']' if depth > 0 => {
                depth -= 1;
                chunk.push(c);
                if depth == 0 {
                    let l = chunk.to_lowercase();
                    let noise = [
                        "official",
                        "lyric",
                        "video",
                        "audio",
                        "visualizer",
                        "4k",
                        "hd",
                    ];
                    if !noise.iter().any(|n| l.contains(n)) {
                        out.push_str(&chunk);
                    }
                    chunk.clear();
                }
            }
            _ => chunk.push(c),
        }
    }
    out.push_str(&chunk);
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Parse one LRCLIB record (`/api/get` body or a `/api/search` item).
pub fn from_lrclib(v: &Value) -> Option<Found> {
    let f = Found {
        synced: nonempty(&v["syncedLyrics"]),
        plain: nonempty(&v["plainLyrics"]),
        instrumental: v["instrumental"].as_bool().unwrap_or(false),
        source: "LRCLIB",
    };
    (f.synced.is_some() || f.plain.is_some() || f.instrumental).then_some(f)
}

/// Pick the best `/api/search` hit: duration within 3 s, synced preferred.
pub fn pick_search(items: &[Value], duration: Option<f64>) -> Option<Found> {
    let close = |v: &&Value| match (duration, v["duration"].as_f64()) {
        (Some(d), Some(x)) => (d - x).abs() <= 3.0,
        _ => true,
    };
    let near: Vec<&Value> = items.iter().filter(close).collect();
    near.iter()
        .find(|v| nonempty(&v["syncedLyrics"]).is_some())
        .or_else(|| near.first())
        .and_then(|v| from_lrclib(v))
}

pub fn lrclib(
    artist: &str,
    title: &str,
    album: &str,
    duration: Option<f64>,
) -> Result<Option<Found>, String> {
    let ag = agent();
    let mut req = ag
        .get("https://lrclib.net/api/get")
        .query("artist_name", artist)
        .query("track_name", title);
    if !album.is_empty() {
        req = req.query("album_name", album);
    }
    if let Some(d) = duration {
        req = req.query("duration", (d.round() as i64).to_string());
    }
    let mut r = req.call().map_err(|e| e.to_string())?;
    if r.status() == 200 {
        let v: Value = r.body_mut().read_json().map_err(|e| e.to_string())?;
        if let Some(f) = from_lrclib(&v) {
            return Ok(Some(f));
        }
    }
    let mut r = ag
        .get("https://lrclib.net/api/search")
        .query("track_name", title)
        .query("artist_name", artist)
        .call()
        .map_err(|e| e.to_string())?;
    if r.status() != 200 {
        return Ok(None);
    }
    let v: Value = r.body_mut().read_json().map_err(|e| e.to_string())?;
    Ok(v.as_array().and_then(|a| pick_search(a, duration)))
}

/// Musixmatch's free tier returns only part of the text and a notice line; drop the notice.
pub fn clean_musixmatch(body: &str) -> String {
    body.lines()
        .take_while(|l| !l.trim_start().starts_with("*******"))
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_string()
}

pub fn musixmatch(key: &str, artist: &str, title: &str) -> Result<Option<Found>, String> {
    let ag = agent();
    let call = |method: &str, extra: &[(&str, &str)]| -> Result<Value, String> {
        let mut req = ag
            .get(&format!("https://api.musixmatch.com/ws/1.1/{method}"))
            .query("q_track", title)
            .query("q_artist", artist)
            .query("apikey", key);
        for (k, v) in extra {
            req = req.query(*k, *v);
        }
        let mut r = req.call().map_err(|e| e.to_string())?;
        r.body_mut().read_json::<Value>().map_err(|e| e.to_string())
    };
    let ok = |v: &Value| v["message"]["header"]["status_code"].as_i64() == Some(200);
    let mut f = Found {
        source: "Musixmatch",
        ..Default::default()
    };
    // Synced subtitles need a paid plan; try, and fall back to plain lyrics.
    if let Ok(v) = call("matcher.subtitle.get", &[("subtitle_format", "lrc")]) {
        if ok(&v) {
            f.synced = nonempty(&v["message"]["body"]["subtitle"]["subtitle_body"]);
        }
    }
    let v = call("matcher.lyrics.get", &[])?;
    if ok(&v) {
        f.plain =
            nonempty(&v["message"]["body"]["lyrics"]["lyrics_body"]).map(|b| clean_musixmatch(&b));
        f.instrumental = v["message"]["body"]["lyrics"]["instrumental"].as_i64() == Some(1);
    }
    Ok((f.synced.is_some() || f.plain.is_some() || f.instrumental).then_some(f))
}

/// "[01:23.45] line" -> "line" for every line.
pub fn lrc_to_plain(lrc: &str) -> String {
    lrc.lines()
        .map(|l| {
            let mut s = l.trim();
            while s.starts_with('[') {
                match s.find(']') {
                    Some(i) => s = s[i + 1..].trim_start(),
                    None => break,
                }
            }
            s
        })
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_string()
}

pub fn embed(path: &Path, text: &str) -> Result<(), String> {
    let mut tagged = lofty::read_from_path(path).map_err(|e| e.to_string())?;
    if tagged.primary_tag().is_none() {
        let tt = tagged.primary_tag_type();
        tagged.insert_tag(Tag::new(tt));
    }
    let tag = tagged.primary_tag_mut().ok_or("no tag")?;
    // ID3v2 (mp3) keeps lyrics in USLT, which lofty only writes from UnsyncLyrics.
    let key = if tag.tag_type() == TagType::Id3v2 {
        ItemKey::UnsyncLyrics
    } else {
        ItemKey::Lyrics
    };
    tag.insert_text(key, text.to_string());
    tag.save_to_path(path, WriteOptions::default())
        .map_err(|e| e.to_string())
}

/// Write what was found: `.lrc` next to the song and the lyrics tag. Returns a status line.
pub fn apply(s: &Settings, file: &Path, f: &Found) -> String {
    if f.instrumental && f.synced.is_none() && f.plain.is_none() {
        return "instrumental".into();
    }
    let mut notes = Vec::new();
    if let (true, Some(lrc)) = (s.lrc_file, &f.synced) {
        match std::fs::write(file.with_extension("lrc"), lrc) {
            Ok(()) => notes.push(".lrc"),
            Err(_) => notes.push(".lrc failed"),
        }
    }
    let (_, _, can_tag) = format_info(&s.format);
    let text = match (&f.synced, &f.plain) {
        (Some(lrc), _) if s.embed_synced => Some(lrc.clone()),
        (_, Some(p)) => Some(p.clone()),
        (Some(lrc), None) => Some(lrc_to_plain(lrc)),
        _ => None,
    };
    if let (true, Some(t)) = (can_tag, text) {
        match embed(file, &t) {
            Ok(()) => notes.push("embedded"),
            Err(_) => notes.push("embed failed"),
        }
    }
    let kind = if f.synced.is_some() {
        "synced"
    } else {
        "plain"
    };
    format!("{kind} lyrics from {} ({})", f.source, notes.join(", "))
}

/// Look the song up and write lyrics. Never fails the download; returns a status line.
pub fn fetch_and_apply(s: &Settings, t: &TrackInfo) -> String {
    let Some(file) = t.file.as_deref().map(Path::new) else {
        return "no file to tag".into();
    };
    let artist = first_artist(&t.artist);
    let title = clean_title(&t.title);
    let album = t.album.clone();
    let mut errs = Vec::new();
    match lrclib(&artist, &title, &album, t.duration) {
        Ok(Some(f)) => return apply(s, file, &f),
        Ok(None) => {}
        Err(e) => errs.push(format!("LRCLIB: {e}")),
    }
    if !s.musixmatch_key.trim().is_empty() {
        match musixmatch(s.musixmatch_key.trim(), &artist, &title) {
            Ok(Some(f)) => return apply(s, file, &f),
            Ok(None) => {}
            Err(e) => errs.push(format!("Musixmatch: {e}")),
        }
    }
    if errs.is_empty() {
        "no lyrics found".into()
    } else {
        format!("lyrics lookup failed ({})", errs.join("; "))
    }
}

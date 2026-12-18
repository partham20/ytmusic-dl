//! Runs your `ytmusic-dl` CLI with `--events` and turns its JSON lines into events.
//! Spotify, YouTube and YouTube Music links (and search text) all go through it.

use crate::lyrics;
use crate::settings::Settings;
use serde::Deserialize;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

pub const EVENT_PREFIX: &str = "@ytmd ";

/// One track as `ytmusic-dl --events` describes it.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct TrackInfo {
    pub id: String,
    pub index: Option<u32>,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration: Option<f64>,
    pub file: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Started(TrackInfo),
    Progress {
        id: String,
        percent: f32,
        detail: String,
    },
    Done(TrackInfo),
    Lyrics {
        id: String,
        status: String,
    },
    Failed {
        id: Option<String>,
        msg: String,
    },
    Log(String),
    Finished {
        ok: bool,
        cancelled: bool,
    },
}

fn exe_dir() -> Option<PathBuf> {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
}

fn exe(name: &str) -> String {
    if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_string()
    }
}

/// The `engine` folder shipped with the Windows build: a standalone ytmusic-dl
/// (no Python needed) plus deno, always the version this app was built with.
pub fn bundle_dir() -> Option<PathBuf> {
    exe_dir()
        .map(|d| d.join("engine"))
        .filter(|d| d.join(exe("ytmusic-dl")).is_file())
}

/// How to start ytmusic-dl: the path in Settings, else the bundled engine, else next to
/// this app, else on PATH. `fallback` is `python -m ytmusic_dl`, used when none is found.
pub fn program(s: &Settings, fallback: bool) -> (PathBuf, Vec<String>) {
    if fallback {
        let py = if cfg!(windows) { "python" } else { "python3" };
        return (PathBuf::from(py), vec!["-m".into(), "ytmusic_dl".into()]);
    }
    if !s.program.trim().is_empty() {
        return (PathBuf::from(s.program.trim()), vec![]);
    }
    if let Some(d) = bundle_dir() {
        return (d.join(exe("ytmusic-dl")), vec![]);
    }
    if let Some(p) = exe_dir()
        .map(|d| d.join(exe("ytmusic-dl")))
        .filter(|p| p.exists())
    {
        return (p, vec![]);
    }
    (PathBuf::from("ytmusic-dl"), vec![])
}

/// Arguments for `ytmusic-dl` (after the program name).
pub fn build_args(s: &Settings, url: &str) -> Vec<String> {
    let mut a: Vec<String> = vec![
        "--events".into(),
        "-f".into(),
        s.format.clone(),
        "-b".into(),
        s.bitrate.clone(),
    ];
    a.extend(["-o".into(), s.outdir.clone()]);
    if !s.cover {
        a.push("--no-cover".into());
    } else if !s.square_cover {
        a.push("--wide-cover".into());
    }
    if !s.archive {
        a.push("--no-archive".into());
    }
    if !s.cookies_from_browser.is_empty() {
        a.extend([
            "--cookies-from-browser".into(),
            s.cookies_from_browser.clone(),
        ]);
    }
    a.extend(["--threads".into(), s.threads.max(1).to_string()]);
    a.extend(s.extra_args.split_whitespace().map(String::from));
    a.push("--".into());
    a.push(url.trim().to_string());
    a
}

fn fmt_speed(bps: f64) -> String {
    match bps {
        b if b >= 1048576.0 => format!("{:.1} MB/s", b / 1048576.0),
        b if b >= 1024.0 => format!("{:.0} KB/s", b / 1024.0),
        b => format!("{b:.0} B/s"),
    }
}

/// One output line -> an event. Lines without the `@ytmd ` prefix are log text.
pub fn parse_line(line: &str) -> Event {
    let line = line.trim_end();
    if let Some(json) = line.strip_prefix(EVENT_PREFIX) {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(json) {
            let track = || serde_json::from_value::<TrackInfo>(v.clone()).unwrap_or_default();
            let id = v["id"].as_str().unwrap_or_default().to_string();
            match v["event"].as_str() {
                Some("start") => return Event::Started(track()),
                Some("done") => return Event::Done(track()),
                Some("progress") => {
                    let mut detail = Vec::new();
                    if let Some(sp) = v["speed"].as_f64() {
                        detail.push(fmt_speed(sp));
                    }
                    if let Some(eta) = v["eta"].as_f64() {
                        detail.push(format!("ETA {}:{:02}", eta as u64 / 60, eta as u64 % 60));
                    }
                    if let Some(st) = v["status"].as_str() {
                        detail.push(st.to_string());
                    }
                    let percent = v["percent"].as_f64().unwrap_or(0.0) as f32;
                    return Event::Progress {
                        id,
                        percent,
                        detail: detail.join("  "),
                    };
                }
                Some("error") => {
                    let msg = v["msg"].as_str().unwrap_or("failed").to_string();
                    return Event::Failed {
                        id: Some(id).filter(|i| !i.is_empty()),
                        msg,
                    };
                }
                _ => {}
            }
        }
    }
    if let Some(rest) = line.strip_prefix("ERROR: ") {
        // yt-dlp: "ERROR: [youtube] VIDEOID: Video unavailable"
        let id = rest
            .strip_prefix('[')
            .and_then(|r| r.split_once("] "))
            .and_then(|(_, r)| r.split_once(": "))
            .map(|(id, _)| id.to_string())
            .filter(|id| !id.contains(' '));
        return Event::Failed {
            id,
            msg: rest.to_string(),
        };
    }
    Event::Log(line.to_string())
}

/// A running download. `stop` cancels it.
pub struct Job {
    child: Arc<Mutex<Option<Child>>>,
    cancelled: Arc<AtomicBool>,
}

impl Job {
    pub fn stop(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
        if let Some(c) = self.child.lock().unwrap().as_mut() {
            let _ = c.kill();
        }
    }
}

fn pump(
    stream: impl Read + Send + 'static,
    tx: Sender<Event>,
    lyr: Sender<TrackInfo>,
) -> thread::JoinHandle<()> {
    thread::spawn(move || {
        let mut r = BufReader::new(stream);
        let mut buf = Vec::new();
        while r
            .read_until(b'\n', &mut buf)
            .map(|n| n > 0)
            .unwrap_or(false)
        {
            for part in String::from_utf8_lossy(&buf).split('\r') {
                if part.trim().is_empty() {
                    continue;
                }
                let ev = parse_line(part);
                if let Event::Done(t) = &ev {
                    let _ = lyr.send(t.clone());
                }
                let _ = tx.send(ev);
            }
            buf.clear();
        }
    })
}

fn spawn(s: &Settings, url: &str, fallback: bool) -> std::io::Result<Child> {
    let (prog, pre) = program(s, fallback);
    let mut cmd = Command::new(prog);
    cmd.args(pre)
        .args(build_args(s, url))
        .env("PYTHONIOENCODING", "utf-8")
        .env("PYTHONUTF8", "1")
        .env("PYTHONUNBUFFERED", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    // Put the ffmpeg to use (Settings, the app's own, bundled, PATH) and the bundled deno ahead of PATH.
    let mut paths = Vec::new();
    if let Some(d) = crate::tools::ffmpeg_dir(s) {
        paths.push(d);
    }
    if let Some(d) = bundle_dir() {
        paths.push(d);
    }
    if !paths.is_empty() {
        paths.extend(std::env::split_paths(
            &std::env::var_os("PATH").unwrap_or_default(),
        ));
        if let Ok(p) = std::env::join_paths(paths) {
            cmd.env("PATH", p);
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW: no console popping up
    }
    cmd.spawn()
}

/// Start downloading `url` (or search text). Events arrive on `tx`; the last one is `Finished`.
pub fn start(
    s: &Settings,
    url: &str,
    tx: Sender<Event>,
    wake: impl Fn() + Send + Sync + 'static,
) -> Result<Job, String> {
    if url.trim().is_empty() {
        return Err(
            "Paste a Spotify, YouTube or YouTube Music link (or type artist - song) first.".into(),
        );
    }
    std::fs::create_dir_all(&s.outdir).map_err(|e| format!("Can't make the output folder: {e}"))?;
    let mut child = match spawn(s, url, false) {
        Ok(c) => c,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound && s.program.trim().is_empty() => {
            spawn(s, url, true).map_err(|_| {
                "Couldn't find ytmusic-dl. Install it with: python -m pip install git+https://github.com/partham20/ytmusic-dl \
                 (or set its path in Settings)."
                    .to_string()
            })?
        }
        Err(e) => return Err(format!("Couldn't start ytmusic-dl: {e}")),
    };

    // Forward every event and repaint the window.
    let (inner_tx, inner_rx) = mpsc::channel::<Event>();
    thread::spawn(move || {
        for ev in inner_rx {
            let _ = tx.send(ev);
            wake();
        }
    });

    // Lyrics run beside the downloads, one song at a time.
    let (lyr_tx, lyr_rx) = mpsc::channel::<TrackInfo>();
    let lyr_worker = {
        let s = s.clone();
        let tx = inner_tx.clone();
        thread::spawn(move || {
            for t in lyr_rx {
                if s.lyrics {
                    let status = lyrics::fetch_and_apply(&s, &t);
                    let _ = tx.send(Event::Lyrics {
                        id: t.id.clone(),
                        status,
                    });
                }
            }
        })
    };

    let out = pump(
        child.stdout.take().unwrap(),
        inner_tx.clone(),
        lyr_tx.clone(),
    );
    let err = pump(child.stderr.take().unwrap(), inner_tx.clone(), lyr_tx);
    let child = Arc::new(Mutex::new(Some(child)));
    let cancelled = Arc::new(AtomicBool::new(false));
    {
        let child = child.clone();
        let cancelled = cancelled.clone();
        thread::spawn(move || {
            let status = loop {
                if let Some(c) = child.lock().unwrap().as_mut() {
                    if let Ok(Some(st)) = c.try_wait() {
                        break st;
                    }
                }
                thread::sleep(Duration::from_millis(200));
            };
            let _ = out.join();
            let _ = err.join(); // both pumps done -> lyrics queue closes
            let _ = lyr_worker.join();
            let _ = inner_tx.send(Event::Finished {
                ok: status.success(),
                cancelled: cancelled.load(Ordering::SeqCst),
            });
        });
    }
    Ok(Job { child, cancelled })
}

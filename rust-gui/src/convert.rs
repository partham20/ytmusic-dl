//! Convert audio files you already have (for example opus to mp3 for a CD), keeping tags,
//! cover art and lyrics, into a separate folder. ffmpeg does the audio; lofty copies the tags.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};

use lofty::config::WriteOptions;
use lofty::prelude::*;
use lofty::tag::{ItemKey, Tag, TagType};

pub const AUDIO_EXTS: &[&str] = &[
    "mp3", "m4a", "aac", "opus", "ogg", "oga", "flac", "wav", "webm", "wma", "aiff", "aif",
];
pub const TARGETS: &[&str] = &["mp3", "m4a", "opus", "ogg", "flac", "wav"];
/// Bitrates the encoders handle well; "Fit to CD" picks the largest that fits.
pub const KBPS: &[u32] = &[320, 256, 224, 192, 160, 128, 112, 96, 80, 64];
/// A 700 MB data CD (what burning software calls 700 MB: 700 MiB).
pub const CD_BYTES: u64 = 700 * 1024 * 1024;
/// Room for file-system overhead, tags and cover art per file.
const PER_FILE_OVERHEAD: u64 = 150 * 1024;

#[derive(Clone, Debug, PartialEq)]
pub enum State {
    Waiting,
    Working,
    Done(u64),
    Skipped,
    Failed(String),
}

#[derive(Clone, Debug)]
pub struct Item {
    pub src: PathBuf,
    /// Path under the output folder, with the source's extension (keeps a folder's sub-folders).
    pub rel: PathBuf,
    pub secs: f64,
    pub bytes: u64,
    pub state: State,
}

pub fn is_audio(p: &Path) -> bool {
    p.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| AUDIO_EXTS.contains(&e.to_ascii_lowercase().as_str()))
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<_> = rd.flatten().map(|e| e.path()).collect();
    entries.sort();
    for p in entries {
        if p.is_dir() {
            walk(&p, out);
        } else if is_audio(&p) {
            out.push(p);
        }
    }
}

/// Audio files under the picked files and folders. A folder keeps its name and sub-folders
/// in the output; a single file goes straight into the output folder.
pub fn scan(inputs: &[PathBuf]) -> Vec<Item> {
    let mut items = Vec::new();
    for input in inputs {
        let mut files = Vec::new();
        let base = if input.is_dir() {
            walk(input, &mut files);
            input.parent().map(Path::to_path_buf)
        } else {
            if is_audio(input) {
                files.push(input.clone());
            }
            input.parent().map(Path::to_path_buf)
        };
        for f in files {
            let rel = base
                .as_deref()
                .and_then(|b| f.strip_prefix(b).ok())
                .unwrap_or_else(|| Path::new(f.file_name().unwrap_or_default()))
                .to_path_buf();
            let secs = lofty::read_from_path(&f)
                .map(|t| t.properties().duration().as_secs_f64())
                .unwrap_or(0.0);
            let bytes = std::fs::metadata(&f).map(|m| m.len()).unwrap_or(0);
            items.push(Item {
                src: f,
                rel,
                secs,
                bytes,
                state: State::Waiting,
            });
        }
    }
    items
}

/// Rough kbps a setting produces, for size estimates.
pub fn est_kbps(fmt: &str, kbps: Option<u32>) -> f64 {
    match (fmt, kbps) {
        ("wav", _) => 1411.0,
        ("flac", _) => 900.0,
        (_, Some(k)) => f64::from(k),
        ("mp3", None) => 245.0,
        ("opus", None) => 192.0,
        (_, None) => 256.0,
    }
}

/// Estimated size of the output.
pub fn estimate(items: &[Item], fmt: &str, kbps: Option<u32>) -> u64 {
    let secs: f64 = items.iter().map(|i| i.secs).sum();
    (secs * est_kbps(fmt, kbps) * 1000.0 / 8.0) as u64 + items.len() as u64 * PER_FILE_OVERHEAD
}

/// The highest bitrate in `KBPS` whose output fits in `limit` bytes.
pub fn fit_kbps(items: &[Item], limit: u64) -> Option<u32> {
    KBPS.iter()
        .copied()
        .find(|&k| estimate(items, "mp3", Some(k)) <= limit)
}

fn codec_args(fmt: &str, kbps: Option<u32>) -> Vec<String> {
    let k = |d: u32| format!("{}k", kbps.unwrap_or(d));
    let v: Vec<&str> = match fmt {
        "mp3" => match kbps {
            Some(_) => vec!["-c:a", "libmp3lame", "-b:a"],
            None => vec!["-c:a", "libmp3lame", "-q:a", "0"],
        },
        "m4a" => vec!["-c:a", "aac", "-b:a"],
        "opus" => vec!["-c:a", "libopus", "-b:a"],
        "ogg" => match kbps {
            Some(_) => vec!["-c:a", "libvorbis", "-b:a"],
            None => vec!["-c:a", "libvorbis", "-q:a", "8"],
        },
        "flac" => vec!["-c:a", "flac"],
        _ => vec!["-c:a", "pcm_s16le"],
    };
    let mut out: Vec<String> = v.iter().map(|s| s.to_string()).collect();
    if out.last().is_some_and(|l| l == "-b:a") {
        out.push(match fmt {
            "opus" => k(192),
            _ => k(256),
        });
    }
    out
}

/// Copy tags, cover art and lyrics from `src` to `dest` (between any formats lofty knows).
pub fn copy_tags(src: &Path, dest: &Path) -> Result<(), String> {
    let from = lofty::read_from_path(src).map_err(|e| e.to_string())?;
    let Some(old) = from.primary_tag().or_else(|| from.first_tag()) else {
        return Ok(());
    };
    let mut to = lofty::read_from_path(dest).map_err(|e| e.to_string())?;
    let mut tag = Tag::new(to.primary_tag_type());
    let mut lyrics = None;
    for item in old.items() {
        match item.key() {
            // mp3 keeps lyrics in USLT (UnsyncLyrics); other formats use Lyrics.
            ItemKey::Lyrics | ItemKey::UnsyncLyrics => {
                lyrics = item.value().text().map(str::to_string).or(lyrics);
            }
            _ => {
                tag.insert(item.clone());
            }
        }
    }
    if let Some(text) = lyrics {
        let key = if tag.tag_type() == TagType::Id3v2 {
            ItemKey::UnsyncLyrics
        } else {
            ItemKey::Lyrics
        };
        tag.insert_text(key, text);
    }
    for pic in old.pictures() {
        tag.push_picture(pic.clone());
    }
    to.insert_tag(tag);
    to.save_to_path(dest, WriteOptions::default())
        .map_err(|e| e.to_string())
}

/// Convert one file. Same format at "best" copies the audio untouched.
pub fn convert_one(
    ffmpeg: &Path,
    src: &Path,
    dest: &Path,
    fmt: &str,
    kbps: Option<u32>,
) -> Result<u64, String> {
    if let Some(d) = dest.parent() {
        std::fs::create_dir_all(d).map_err(|e| format!("Can't make {}: {e}", d.display()))?;
    }
    let part = dest.with_extension(format!("part.{fmt}"));
    let same = src
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case(fmt));
    let mut cmd = Command::new(ffmpeg);
    cmd.args(["-hide_banner", "-nostdin", "-loglevel", "error", "-y", "-i"])
        .arg(src)
        .args(["-map", "0:a:0", "-vn", "-map_metadata", "0"]);
    if same && kbps.is_none() {
        cmd.args(["-c:a", "copy"]);
    } else {
        cmd.args(codec_args(fmt, kbps));
    }
    cmd.arg(&part)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let out = cmd
        .output()
        .map_err(|e| format!("Couldn't run ffmpeg: {e}"))?;
    if !out.status.success() {
        let _ = std::fs::remove_file(&part);
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(err
            .lines()
            .last()
            .unwrap_or("ffmpeg failed")
            .trim()
            .to_string());
    }
    // Tags are best effort: the audio is the part that matters.
    let _ = copy_tags(src, &part);
    std::fs::rename(&part, dest).map_err(|e| e.to_string())?;
    let lrc = src.with_extension("lrc");
    if lrc.is_file() {
        let _ = std::fs::copy(&lrc, dest.with_extension("lrc"));
    }
    Ok(std::fs::metadata(dest).map(|m| m.len()).unwrap_or(0))
}

pub struct Job {
    pub ffmpeg: PathBuf,
    pub out_dir: PathBuf,
    pub fmt: String,
    pub kbps: Option<u32>,
    pub skip_existing: bool,
}

/// Convert `items` on a few threads; sends (index, state) as each one starts and ends.
pub fn run(
    job: Job,
    items: Vec<(usize, PathBuf, PathBuf)>,
    tx: Sender<(usize, State)>,
    stop: Arc<AtomicBool>,
) {
    let queue = Arc::new(Mutex::new(VecDeque::from(items)));
    let job = Arc::new(job);
    let n = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(2)
        .clamp(1, 4);
    let workers: Vec<_> = (0..n)
        .map(|_| {
            let (queue, job, tx, stop) = (queue.clone(), job.clone(), tx.clone(), stop.clone());
            std::thread::spawn(move || loop {
                if stop.load(Ordering::Relaxed) {
                    break;
                }
                let Some((i, src, rel)) = queue.lock().ok().and_then(|mut q| q.pop_front()) else {
                    break;
                };
                let dest = job.out_dir.join(rel).with_extension(&job.fmt);
                if job.skip_existing && dest.is_file() {
                    let _ = tx.send((i, State::Skipped));
                    continue;
                }
                let _ = tx.send((i, State::Working));
                let st = match convert_one(&job.ffmpeg, &src, &dest, &job.fmt, job.kbps) {
                    Ok(b) => State::Done(b),
                    Err(e) => State::Failed(e),
                };
                let _ = tx.send((i, st));
            })
        })
        .collect();
    for w in workers {
        let _ = w.join();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(secs: f64) -> Item {
        Item {
            src: "a.opus".into(),
            rel: "a".into(),
            secs,
            bytes: 0,
            state: State::Waiting,
        }
    }

    #[test]
    fn fits_a_cd() {
        // 80 minutes of music: 192 kbps is ~115 MB, so 320 fits easily.
        let items: Vec<_> = (0..20).map(|_| item(240.0)).collect();
        assert_eq!(fit_kbps(&items, CD_BYTES), Some(320));
        // 6 hours: 256 kbps ~ 690 MB + overhead is too big; 224 fits.
        let long: Vec<_> = (0..90).map(|_| item(240.0)).collect();
        let k = fit_kbps(&long, CD_BYTES).unwrap();
        assert!(estimate(&long, "mp3", Some(k)) <= CD_BYTES);
        assert!(k < 320);
        assert_eq!(
            fit_kbps(
                &(0..2000).map(|_| item(600.0)).collect::<Vec<_>>(),
                CD_BYTES
            ),
            None
        );
    }

    #[test]
    fn codec_choices() {
        assert_eq!(
            codec_args("mp3", Some(192)),
            ["-c:a", "libmp3lame", "-b:a", "192k"]
        );
        assert_eq!(codec_args("mp3", None), ["-c:a", "libmp3lame", "-q:a", "0"]);
        assert_eq!(
            codec_args("opus", None),
            ["-c:a", "libopus", "-b:a", "192k"]
        );
        assert_eq!(codec_args("flac", Some(128)), ["-c:a", "flac"]);
    }

    #[test]
    fn folder_keeps_structure() {
        let d = std::env::temp_dir().join("ytmd-scan-test");
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("Album/CD1")).unwrap();
        std::fs::write(d.join("Album/CD1/01 Song.opus"), b"x").unwrap();
        std::fs::write(d.join("Album/cover.jpg"), b"x").unwrap();
        let items = scan(&[d.join("Album")]);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].rel, Path::new("Album/CD1/01 Song.opus"));
        let one = scan(&[d.join("Album/CD1/01 Song.opus")]);
        assert_eq!(one[0].rel, Path::new("01 Song.opus"));
    }

    #[test]
    fn opus_to_mp3_keeps_tags_and_cover() {
        if Command::new("ffmpeg").arg("-version").output().is_err() {
            return;
        }
        let d = std::env::temp_dir().join("ytmd-conv-test");
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let src = d.join("Song 1.5 remix.opus");
        let ok = Command::new("ffmpeg")
            .args([
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                "sine=f=440:d=3",
                "-c:a",
                "libopus",
            ])
            .arg(&src)
            .status()
            .unwrap();
        assert!(ok.success());
        let mut t = lofty::read_from_path(&src).unwrap();
        let mut tag = Tag::new(t.primary_tag_type());
        tag.set_title("Song".into());
        tag.set_artist("Artist".into());
        tag.insert_text(ItemKey::Lyrics, "la la".into());
        tag.push_picture(
            lofty::picture::Picture::unchecked(vec![
                0x89, b'P', b'N', b'G', 13, 10, 26, 10, 1, 2, 3,
            ])
            .pic_type(lofty::picture::PictureType::CoverFront)
            .mime_type(lofty::picture::MimeType::Png)
            .build(),
        );
        t.insert_tag(tag);
        t.save_to_path(&src, WriteOptions::default()).unwrap();
        std::fs::write(src.with_extension("lrc"), "[00:01.00]la la").unwrap();

        let dest = d
            .join("out")
            .join("Song 1.5 remix.opus")
            .with_extension("mp3");
        let size = convert_one(Path::new("ffmpeg"), &src, &dest, "mp3", Some(128)).unwrap();
        assert!(size > 0);
        assert_eq!(dest.file_name().unwrap(), "Song 1.5 remix.mp3");
        let out = lofty::read_from_path(&dest).unwrap();
        let tag = out.primary_tag().unwrap();
        assert_eq!(tag.title().as_deref(), Some("Song"));
        assert_eq!(tag.artist().as_deref(), Some("Artist"));
        assert_eq!(tag.get_string(ItemKey::UnsyncLyrics), Some("la la"));
        assert_eq!(tag.pictures().len(), 1);
        assert!(dest.with_extension("lrc").is_file());
    }
}

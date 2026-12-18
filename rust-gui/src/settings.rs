use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Formats, same table as the Python tool: name -> (yt-dlp codec, lossless, can hold cover art).
pub const FORMATS: &[(&str, &str, bool, bool)] = &[
    ("mp3", "mp3", false, true),
    ("m4a", "m4a", false, true),
    ("aac", "m4a", false, true),
    ("opus", "opus", false, true),
    ("ogg", "vorbis", false, true),
    ("flac", "flac", true, true),
    ("wav", "wav", true, false),
];
pub const BITRATES: &[&str] = &["best", "64", "96", "128", "160", "192", "256", "320"];
/// What YouTube actually serves: ~160 kbps Opus / 128 kbps AAC (256 AAC with Premium cookies).
pub const SOURCE_KBPS: u32 = 160;
pub const BROWSERS: &[&str] = &[
    "", "chrome", "edge", "firefox", "brave", "opera", "vivaldi", "chromium",
];

pub fn format_info(fmt: &str) -> (&'static str, bool, bool) {
    FORMATS
        .iter()
        .find(|f| f.0 == fmt)
        .map(|f| (f.1, f.2, f.3))
        .unwrap_or(("mp3", false, true))
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub format: String,
    pub bitrate: String,
    pub outdir: String,
    pub cover: bool,
    pub square_cover: bool,
    /// Skip tracks already downloaded into this folder (keeps a playlist in sync).
    pub archive: bool,
    pub lyrics: bool,
    /// Write a synced `.lrc` file next to the song when synced lyrics exist.
    pub lrc_file: bool,
    /// Embed the synced (timestamped) text instead of plain text.
    pub embed_synced: bool,
    /// Optional, the user's own key from developer.musixmatch.com. Used only when LRCLIB has nothing.
    pub musixmatch_key: String,
    pub cookies_from_browser: String,
    /// Spotify: songs downloaded at once.
    pub threads: u32,
    /// Path to the ytmusic-dl program. Empty = next to this app, then PATH, then `python -m ytmusic_dl`.
    pub program: String,
    /// Folder holding ffmpeg, put first on PATH for ytmusic-dl. Empty = use PATH as is.
    pub ffmpeg_dir: String,
    /// Extra ytmusic-dl arguments (space separated), e.g. `--cookies cookies.txt`.
    pub extra_args: String,
    /// "system", "dark" or "light".
    pub theme: String,
    /// Convert page: target format, bitrate ("best" or kbps) and output folder (empty = <outdir>/Converted).
    pub conv_format: String,
    pub conv_bitrate: String,
    pub conv_outdir: String,
    /// Convert page: leave files that already exist in the output folder alone.
    pub conv_skip_existing: bool,
}

impl Default for Settings {
    fn default() -> Self {
        let music = directories::UserDirs::new()
            .and_then(|u| u.audio_dir().map(|p| p.to_path_buf()))
            .unwrap_or_else(|| PathBuf::from("."));
        Self {
            format: "opus".into(),
            bitrate: "best".into(),
            outdir: music.to_string_lossy().into_owned(),
            cover: true,
            square_cover: true,
            archive: true,
            lyrics: true,
            lrc_file: true,
            embed_synced: false,
            musixmatch_key: String::new(),
            cookies_from_browser: String::new(),
            threads: 4,
            program: String::new(),
            ffmpeg_dir: String::new(),
            extra_args: String::new(),
            theme: "system".into(),
            conv_format: "mp3".into(),
            conv_bitrate: "192".into(),
            conv_outdir: String::new(),
            conv_skip_existing: true,
        }
    }
}

fn config_file() -> Option<PathBuf> {
    directories::ProjectDirs::from("", "", "ytmusic-dl-gui")
        .map(|d| d.config_dir().join("settings.json"))
}

impl Settings {
    pub fn load() -> Self {
        config_file()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) {
        if let Some(p) = config_file() {
            if let Some(dir) = p.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            if let Ok(s) = serde_json::to_string_pretty(self) {
                let _ = std::fs::write(p, s);
            }
        }
    }

    /// Notes worth showing next to the format/bitrate pickers.
    pub fn warnings(&self) -> Vec<String> {
        let (_, lossless, can_cover) = format_info(&self.format);
        let mut w = Vec::new();
        if lossless {
            w.push(format!(
                "{} from YouTube's lossy audio is bigger, not better",
                self.format
            ));
        } else if let Ok(k) = self.bitrate.parse::<u32>() {
            if k > SOURCE_KBPS {
                w.push(format!(
                    "YouTube serves about {SOURCE_KBPS} kbps; {k} kbps is a re-encode and won't sound better"
                ));
            }
        }
        if !can_cover && self.cover {
            w.push(
                "wav can't hold cover art, tags or embedded lyrics (a .lrc file is still written)"
                    .into(),
            );
        }
        w
    }
}

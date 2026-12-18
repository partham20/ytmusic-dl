//! ffmpeg for the app: found in Settings, in the app's own data folder, next to the app, or on PATH.
//! On Windows the app downloads the latest build on first run (yt-dlp's FFmpeg builds, which are
//! made for yt-dlp) and checks it against the SHA-256 that the release publishes.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use crate::settings::Settings;

const RELEASE: &str = "https://github.com/yt-dlp/FFmpeg-Builds/releases/download/latest";
const ASSET: &str = "ffmpeg-master-latest-win64-gpl-shared.zip";

fn exe(name: &str) -> String {
    if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_string()
    }
}

/// Where the app keeps its own ffmpeg (Windows: `%LOCALAPPDATA%\ytmusic-dl-gui\data\ffmpeg`).
pub fn own_dir() -> Option<PathBuf> {
    directories::ProjectDirs::from("", "", "ytmusic-dl-gui")
        .map(|d| d.data_local_dir().join("ffmpeg"))
}

/// The app's own ffmpeg folder, if ffmpeg has been set up there.
pub fn own_ffmpeg() -> Option<PathBuf> {
    own_dir().filter(|d| d.join(exe("ffmpeg")).is_file())
}

/// Whether the app can download ffmpeg itself on this system.
pub fn can_download() -> bool {
    cfg!(all(windows, target_arch = "x86_64"))
}

fn on_path(name: &str) -> Option<PathBuf> {
    let name = exe(name);
    std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
        .map(|d| d.join(&name))
        .find(|p| p.is_file())
}

/// The folder holding the ffmpeg to use: Settings, the app's own copy, the bundled one, then PATH.
pub fn ffmpeg_dir(s: &Settings) -> Option<PathBuf> {
    let set = s.ffmpeg_dir.trim();
    if !set.is_empty() && Path::new(set).join(exe("ffmpeg")).is_file() {
        return Some(PathBuf::from(set));
    }
    own_ffmpeg()
        .or_else(|| {
            crate::engine::bundle_dir()
                .map(|d| d.join("ffmpeg"))
                .filter(|d| d.join(exe("ffmpeg")).is_file())
        })
        .or_else(|| on_path("ffmpeg").and_then(|p| p.parent().map(Path::to_path_buf)))
}

/// Full path of the ffmpeg program to run.
pub fn ffmpeg(s: &Settings) -> PathBuf {
    ffmpeg_dir(s)
        .map(|d| d.join(exe("ffmpeg")))
        .unwrap_or_else(|| PathBuf::from(exe("ffmpeg")))
}

/// When the app's own ffmpeg was set up, as "YYYY-MM-DD", for Settings.
pub fn own_version() -> Option<String> {
    std::fs::read_to_string(own_dir()?.join("SOURCE.txt"))
        .ok()?
        .lines()
        .find_map(|l| l.strip_prefix("date: ").map(str::to_string))
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// The SHA-256 for `asset` in a `checksums.sha256` file ("<hash>  <name>" lines).
pub fn checksum_for(list: &str, asset: &str) -> Option<String> {
    list.lines().find_map(|l| {
        let mut it = l.split_whitespace();
        let (h, n) = (it.next()?, it.next()?);
        (n.trim_start_matches('*') == asset
            && h.len() == 64
            && h.chars().all(|c| c.is_ascii_hexdigit()))
        .then(|| h.to_ascii_lowercase())
    })
}

/// Download the latest ffmpeg into the app's data folder. `progress(done, total)` gets bytes.
pub fn download_ffmpeg(progress: &dyn Fn(u64, u64)) -> Result<PathBuf, String> {
    if !can_download() {
        return Err(
            "Install ffmpeg with your package manager (for example: sudo apt install ffmpeg)."
                .into(),
        );
    }
    let dir = own_dir().ok_or("Can't find the app's data folder.")?;
    let parent = dir.parent().ok_or("Bad data folder.")?.to_path_buf();
    std::fs::create_dir_all(&parent)
        .map_err(|e| format!("Can't make {}: {e}", parent.display()))?;
    let agent = crate::lyrics::http(None);

    let mut r = agent
        .get(&format!("{RELEASE}/checksums.sha256"))
        .call()
        .map_err(|e| format!("Couldn't reach GitHub for ffmpeg: {e}"))?;
    if r.status() != 200 {
        return Err(format!("ffmpeg checksums: HTTP {}", r.status()));
    }
    let list = r.body_mut().read_to_string().map_err(|e| e.to_string())?;
    let want = checksum_for(&list, ASSET)
        .ok_or("The ffmpeg release has no checksum for the Windows build.")?;

    let mut r = agent
        .get(&format!("{RELEASE}/{ASSET}"))
        .call()
        .map_err(|e| format!("Couldn't download ffmpeg: {e}"))?;
    if r.status() != 200 {
        return Err(format!("ffmpeg download: HTTP {}", r.status()));
    }
    let total: u64 = r
        .headers()
        .get("content-length")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    let zip_path = parent.join("ffmpeg-download.zip");
    let mut file = std::fs::File::create(&zip_path).map_err(|e| e.to_string())?;
    let mut hasher = Sha256::new();
    let mut reader = r.body_mut().as_reader();
    let mut buf = vec![0u8; 256 * 1024];
    let mut done = 0u64;
    loop {
        let n = reader
            .read(&mut buf)
            .map_err(|e| format!("ffmpeg download stopped: {e}"))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        file.write_all(&buf[..n]).map_err(|e| e.to_string())?;
        done += n as u64;
        progress(done, total);
    }
    drop(file);
    let got = hex(&hasher.finalize());
    if got != want {
        let _ = std::fs::remove_file(&zip_path);
        return Err(
            "The ffmpeg download didn't match its published checksum, so it wasn't used.".into(),
        );
    }

    let tmp = parent.join("ffmpeg-new");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).map_err(|e| e.to_string())?;
    unpack(&zip_path, &tmp)?;
    if !tmp.join(exe("ffmpeg")).is_file() {
        return Err("The ffmpeg download had no ffmpeg.exe in it.".into());
    }
    let date = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() / 86400)
        .unwrap_or(0);
    let _ = std::fs::write(
        tmp.join("SOURCE.txt"),
        format!(
            "from: {RELEASE}/{ASSET}\nsha256: {got}\ndate: {}\n",
            civil(date)
        ),
    );
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::rename(&tmp, &dir).map_err(|e| format!("Couldn't put ffmpeg in place: {e}"))?;
    let _ = std::fs::remove_file(&zip_path);
    Ok(dir)
}

/// Copy bin/*.exe and *.dll (not ffplay) and LICENSE.txt out of the zip, flat into `to`.
fn unpack(zip_path: &Path, to: &Path) -> Result<(), String> {
    let f = std::fs::File::open(zip_path).map_err(|e| e.to_string())?;
    let mut z = zip::ZipArchive::new(f).map_err(|e| format!("Bad ffmpeg zip: {e}"))?;
    for i in 0..z.len() {
        let mut e = z.by_index(i).map_err(|e| e.to_string())?;
        let Some(name) = e.enclosed_name() else {
            continue;
        };
        let Some(file) = name
            .file_name()
            .and_then(|n| n.to_str())
            .map(str::to_string)
        else {
            continue;
        };
        let in_bin = name
            .parent()
            .and_then(|p| p.file_name())
            .is_some_and(|p| p == "bin");
        let keep =
            (in_bin && (file.ends_with(".exe") || file.ends_with(".dll")) && file != "ffplay.exe")
                || file == "LICENSE.txt";
        if !keep || e.is_dir() {
            continue;
        }
        let mut out = std::fs::File::create(to.join(&file)).map_err(|e| e.to_string())?;
        std::io::copy(&mut e, &mut out).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Days since 1970-01-01 to "YYYY-MM-DD".
fn civil(days: u64) -> String {
    let z = days as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_checksum_line() {
        let list = "305114d6ed24eea2b908c7349670978a3bb247198622146b3dc8e293639b0f78  ffmpeg-master-latest-win64-gpl-shared.zip\n\
                    95f2e98de89251d9ec8dea18a3b1f164e9a28fa643a721d3bf509839caf883d0  ffmpeg-master-latest-win64-gpl.zip\n";
        assert_eq!(
            checksum_for(list, ASSET).as_deref(),
            Some("305114d6ed24eea2b908c7349670978a3bb247198622146b3dc8e293639b0f78")
        );
        assert_eq!(checksum_for(list, "nope.zip"), None);
    }

    #[test]
    fn dates() {
        assert_eq!(civil(0), "1970-01-01");
        assert_eq!(civil(20_805), "2026-12-18");
    }
}

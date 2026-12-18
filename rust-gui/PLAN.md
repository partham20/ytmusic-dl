# Plan: Rust GUI for ytmusic-dl

Goal (Paartha, 18 Dec 2026): a Rust desktop GUI for his own ytmusic-dl (not yt-dlp directly),
with tags, and lyrics from Musixmatch "or any other one".

1. ytmusic-dl gets `--events`: JSON progress lines on stdout (YouTube via yt-dlp hooks, Spotify via spotDL). ✓
2. egui app runs `ytmusic-dl --events`, shows per-track progress, settings saved. ✓
3. Lyrics after each song: LRCLIB (synced .lrc + tag), Musixmatch fallback with the user's key only (no scraping). ✓
4. CI builds Windows + Linux binaries. ✓
5. Next ideas: bundle ytmusic-dl + ffmpeg next to the exe (PyInstaller) for a one-download install;
   lyrics language/translation; drag-and-drop links; a queue of several links.

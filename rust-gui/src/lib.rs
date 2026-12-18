//! Engine for the GUI: builds the yt-dlp command, runs it, turns its output
//! into per-track events, and fetches/embeds lyrics. No UI code here.

pub mod engine;
pub mod lyrics;
pub mod settings;

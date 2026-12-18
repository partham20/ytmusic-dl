#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod convert_page;
mod theme;

use eframe::egui::{
    self, text::LayoutJob, Align, Align2, Color32, CornerRadius, FontId, Layout, Margin, RichText,
    Sense, Stroke, TextFormat, Ui, Vec2,
};
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use theme::{card, palette, pill, primary_button, segmented, semibold, toggle};
use ytmd::engine::{self, Event, Job};
use ytmd::settings::{Settings, BITRATES, BROWSERS, FORMATS};
use ytmd::{convert, tools};

const VERSION: &str = env!("CARGO_PKG_VERSION");
#[cfg(windows)]
const REINSTALL: &str =
    "python -m pip install --force-reinstall --no-deps git+https://github.com/partham20/ytmusic-dl";
#[cfg(not(windows))]
const REINSTALL: &str =
    "python3 -m pip install --force-reinstall --no-deps git+https://github.com/partham20/ytmusic-dl";

#[derive(Clone, PartialEq)]
enum State {
    Queued,
    Downloading,
    Tagging,
    Done,
    Failed(String),
}

struct Row {
    id: String,
    index: Option<u32>,
    title: String,
    artist: String,
    album: String,
    file: Option<String>,
    percent: f32,
    detail: String,
    state: State,
    lyrics: String,
}

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Downloads,
    Convert,
    Settings,
    Log,
    About,
}

#[derive(Clone, Copy, PartialEq)]
enum Section {
    Output,
    Lyrics,
    Advanced,
    Appearance,
}

struct Banner {
    ok: bool,
    msg: String,
    /// A command the user can copy to fix the problem.
    fix: Option<String>,
}

impl Banner {
    fn new(ok: bool, msg: impl Into<String>) -> Self {
        Self {
            ok,
            msg: msg.into(),
            fix: None,
        }
    }
}

/// First-run ffmpeg download, shared with its thread.
#[derive(Default)]
struct Setup {
    running: bool,
    done: u64,
    total: u64,
    error: Option<String>,
}

struct App {
    s: Settings,
    saved: Settings,
    url: String,
    rows: Vec<Row>,
    log: Vec<String>,
    job: Option<Job>,
    rx: Option<Receiver<Event>>,
    banner: Option<Banner>,
    tab: Tab,
    section: Section,
    selected: Option<String>,
    show_details: bool,
    collapsed: [bool; 4],
    old_cli: bool,
    setup: Arc<Mutex<Setup>>,
    conv: Vec<convert::Item>,
    conv_rx: Option<Receiver<(usize, convert::State)>>,
    conv_scan: Option<Receiver<Vec<convert::Item>>>,
    conv_thread: Option<std::thread::JoinHandle<()>>,
    conv_stop: Arc<AtomicBool>,
    conv_banner: Option<Banner>,
}

impl App {
    fn new(cc: &eframe::CreationContext, url: Option<String>) -> Self {
        let s = Settings::load();
        theme::install(&cc.egui_ctx);
        theme::set_theme(&cc.egui_ctx, &s.theme);
        let mut app = Self {
            saved: s.clone(),
            s,
            url: url.clone().unwrap_or_default(),
            rows: Vec::new(),
            log: Vec::new(),
            job: None,
            rx: None,
            banner: None,
            tab: Tab::Downloads,
            section: Section::Output,
            selected: None,
            show_details: true,
            collapsed: [false; 4],
            old_cli: false,
            setup: Arc::default(),
            conv: Vec::new(),
            conv_rx: None,
            conv_scan: None,
            conv_thread: None,
            conv_stop: Arc::default(),
            conv_banner: None,
        };
        // Debug builds only: fill the Convert list from a folder, for screenshots.
        #[cfg(debug_assertions)]
        if let Some(d) = std::env::var_os("YTMD_DEMO_CONVERT") {
            app.conv = convert::scan(&[d.into()]);
            app.tab = Tab::Convert;
        }
        // First run on Windows: fetch the latest ffmpeg into the app's own folder.
        if tools::can_download()
            && tools::own_ffmpeg().is_none()
            && app.s.ffmpeg_dir.trim().is_empty()
        {
            app.get_ffmpeg(&cc.egui_ctx);
        }
        // `ytmusic-dl-gui <link>` starts downloading that link right away.
        if url.is_some() {
            app.start(&cc.egui_ctx);
        }
        app
    }

    fn row(&mut self, id: &str) -> &mut Row {
        if let Some(i) = self.rows.iter().position(|r| r.id == id) {
            return &mut self.rows[i];
        }
        self.rows.push(Row {
            id: id.to_string(),
            index: None,
            title: id.to_string(),
            artist: String::new(),
            album: String::new(),
            file: None,
            percent: 0.0,
            detail: String::new(),
            state: State::Queued,
            lyrics: String::new(),
        });
        self.rows.last_mut().unwrap()
    }

    fn count(&self, f: impl Fn(&State) -> bool) -> usize {
        self.rows.iter().filter(|r| f(&r.state)).count()
    }

    fn quality(&self) -> String {
        if self.s.bitrate == "best" {
            "Best".to_string()
        } else {
            format!("{} kbps", self.s.bitrate)
        }
    }

    fn get_ffmpeg(&mut self, ctx: &egui::Context) {
        {
            let mut st = self.setup.lock().unwrap();
            if st.running {
                return;
            }
            *st = Setup {
                running: true,
                ..Default::default()
            };
        }
        let (setup, c) = (self.setup.clone(), ctx.clone());
        std::thread::spawn(move || {
            let r = tools::download_ffmpeg(&|done, total| {
                if let Ok(mut st) = setup.lock() {
                    st.done = done;
                    st.total = total;
                }
                c.request_repaint();
            });
            if let Ok(mut st) = setup.lock() {
                st.running = false;
                st.error = r.err();
            }
            c.request_repaint();
        });
    }

    /// ffmpeg is available and not being set up right now.
    fn ffmpeg_ready(&self) -> bool {
        !self.setup.lock().map(|s| s.running).unwrap_or(false)
            && tools::ffmpeg_dir(&self.s).is_some()
    }

    /// The first-run ffmpeg card: progress, or what to do when ffmpeg is missing.
    fn setup_card(&mut self, ui: &mut Ui) {
        let (running, done, total, error) = {
            let st = self.setup.lock().unwrap();
            (st.running, st.done, st.total, st.error.clone())
        };
        let have = tools::ffmpeg_dir(&self.s).is_some();
        if !running && have {
            return;
        }
        let p = palette(ui);
        let color = if running { p.accent } else { p.warn };
        let mut retry = false;
        egui::Frame::new()
            .fill(color.gamma_multiply(0.12))
            .stroke(Stroke::new(1.0_f32, color.gamma_multiply(0.45)))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::symmetric(14, 10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                if running {
                    let mb = |b: u64| b as f64 / 1_048_576.0;
                    let t = if total > 0 {
                        format!(
                            "Getting ffmpeg, first run only · {:.0} of {:.0} MB",
                            mb(done),
                            mb(total)
                        )
                    } else {
                        format!("Getting ffmpeg, first run only · {:.0} MB", mb(done))
                    };
                    ui.label(RichText::new(t).color(p.ink));
                    let f = if total > 0 {
                        done as f32 / total as f32
                    } else {
                        0.0
                    };
                    ui.add(egui::ProgressBar::new(f).desired_height(4.0));
                } else {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("⚠").color(color).size(15.0));
                        let msg = match &error {
                            Some(e) => format!("Couldn't get ffmpeg: {e}"),
                            None if tools::can_download() => "ffmpeg isn't set up yet.".to_string(),
                            None => {
                                "ffmpeg isn't installed. Install it with your package manager, \
                                     or set its folder in Settings › Advanced."
                                    .to_string()
                            }
                        };
                        ui.label(RichText::new(msg).color(p.ink));
                        if tools::can_download() {
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui.button("⬇  Get ffmpeg").clicked() {
                                    retry = true;
                                }
                            });
                        }
                    });
                }
            });
        if retry {
            self.get_ffmpeg(ui.ctx());
        }
    }

    fn start(&mut self, ctx: &egui::Context) {
        if self.url.trim().is_empty() || !self.ffmpeg_ready() {
            return;
        }
        self.rows.clear();
        self.log.clear();
        self.banner = None;
        self.selected = None;
        self.old_cli = false;
        self.tab = Tab::Downloads;
        let (tx, rx) = mpsc::channel();
        let c = ctx.clone();
        match engine::start(&self.s, self.url.trim(), tx, move || c.request_repaint()) {
            Ok(job) => {
                self.job = Some(job);
                self.rx = Some(rx);
            }
            Err(e) => self.banner = Some(Banner::new(false, e)),
        }
    }

    fn handle(&mut self, ev: Event) {
        match ev {
            Event::Started(t) => {
                let r = self.row(&t.id);
                r.index = t.index;
                r.title = t.title;
                r.artist = t.artist;
                r.album = t.album;
            }
            Event::Progress {
                id,
                percent,
                detail,
            } => {
                let r = self.row(&id);
                if r.state == State::Done {
                    return;
                }
                r.percent = percent / 100.0;
                if percent >= 100.0 {
                    r.state = State::Tagging;
                    r.detail.clear();
                } else {
                    r.state = State::Downloading;
                    r.detail = detail;
                }
            }
            Event::Done(t) => {
                let lyrics_on = self.s.lyrics;
                let r = self.row(&t.id);
                if r.title == r.id {
                    (r.title, r.artist, r.index) = (t.title, t.artist, t.index);
                }
                if r.album.is_empty() {
                    r.album = t.album;
                }
                r.file = t.file;
                r.percent = 1.0;
                r.state = State::Done;
                r.detail.clear();
                if lyrics_on {
                    r.lyrics = "looking…".into();
                }
            }
            Event::Lyrics { id, status } => self.row(&id).lyrics = status,
            Event::Failed { id, msg } => {
                self.log.push(format!("ERROR: {msg}"));
                if let Some(id) = id {
                    let short = msg.rsplit(": ").next().unwrap_or(&msg).to_string();
                    self.row(&id).state = State::Failed(short);
                }
            }
            Event::Log(l) => {
                if l.contains("unrecognized arguments") && l.contains("--events") {
                    self.old_cli = true;
                }
                self.log.push(l);
                if self.log.len() > 2000 {
                    self.log.drain(..500);
                }
            }
            Event::Finished { ok, cancelled } => {
                self.job = None;
                let done = self.count(|s| *s == State::Done);
                let failed = self.count(|s| matches!(s, State::Failed(_)));
                self.banner = Some(if self.old_cli {
                    Banner {
                        ok: false,
                        msg: "Your ytmusic-dl is older than this app. Run this once in a terminal, then try again:".into(),
                        fix: Some(REINSTALL.into()),
                    }
                } else if cancelled {
                    Banner::new(false, format!("Stopped. {done} saved."))
                } else if self.rows.is_empty() && ok {
                    Banner::new(
                        true,
                        "Nothing new to download. Everything is already in this folder.",
                    )
                } else if failed > 0 || !ok {
                    Banner::new(
                        false,
                        format!("Finished with problems: {done} saved, {failed} failed. The Log tab has the details."),
                    )
                } else {
                    Banner::new(true, format!("All done: {done} saved to {}", self.s.outdir))
                });
            }
        }
    }
}

/// One stat card: label, colour, big number, unit, line under it, progress bar.
type Vital = (&'static str, Color32, String, String, String, Option<f32>);

// ---------- small drawing helpers ----------

/// One line of text, cut with "…" when it doesn't fit `width`.
fn clipped(
    ui: &Ui,
    text: &str,
    font: FontId,
    color: Color32,
    width: f32,
) -> std::sync::Arc<egui::Galley> {
    let mut job = LayoutJob::single_section(
        text.to_string(),
        TextFormat {
            font_id: font,
            color,
            ..Default::default()
        },
    );
    job.wrap.max_width = width.max(1.0);
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    job.wrap.overflow_character = Some('…');
    ui.fonts(|f| f.layout_job(job))
}

fn dot(ui: &mut Ui, color: Color32) {
    let (r, _) = ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
    ui.painter().circle_filled(r.center(), 3.5, color);
}

/// Which service a link is from, shown as a tag in the link box.
fn source_name(url: &str) -> &'static str {
    let u = url.to_ascii_lowercase();
    if u.trim().is_empty() {
        ""
    } else if u.contains("spotify.com") {
        "Spotify"
    } else if u.contains("music.youtube.com") {
        "YouTube Music"
    } else if u.contains("youtube.com") || u.contains("youtu.be") {
        "YouTube"
    } else {
        "Search"
    }
}

fn lyrics_found(status: &str) -> bool {
    let l = status.to_ascii_lowercase();
    !l.is_empty()
        && !l.contains("look")
        && !l.contains("none")
        && !l.contains("not found")
        && !l.contains("fail")
        && !l.starts_with("no ")
        && !l.contains("error")
}

fn reveal(path: &str) {
    let p = std::path::Path::new(path);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let arg = if p.is_file() {
            format!("/select,\"{}\"", p.display())
        } else {
            format!("\"{}\"", p.display())
        };
        let _ = std::process::Command::new("explorer").raw_arg(arg).spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open").arg("-R").arg(p).spawn();
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let dir = if p.is_file() {
            p.parent().unwrap_or(p)
        } else {
            p
        };
        let _ = std::process::Command::new("xdg-open").arg(dir).spawn();
    }
}

fn page_frame(ctx: &egui::Context, left: i8, right: i8) -> egui::Frame {
    egui::Frame::new()
        .fill(ctx.style().visuals.panel_fill)
        .inner_margin(Margin {
            left,
            right,
            top: 10,
            bottom: 0,
        })
}

/// A Windows-settings style row: icon, title, description, control on the right.
fn setting(ui: &mut Ui, icon: &str, title: &str, desc: &str, control: impl FnOnce(&mut Ui)) {
    let p = palette(ui);
    card(p)
        .inner_margin(Margin::symmetric(18, 12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.set_min_height(40.0);
                let (r, _) = ui.allocate_exact_size(Vec2::splat(28.0), Sense::hover());
                ui.painter().text(
                    r.center(),
                    Align2::CENTER_CENTER,
                    icon,
                    FontId::proportional(18.0),
                    p.ink,
                );
                ui.add_space(6.0);
                let right = 340.0_f32.min(ui.available_width() * 0.5);
                ui.allocate_ui(
                    Vec2::new((ui.available_width() - right).max(120.0), 40.0),
                    |ui| {
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            ui.label(RichText::new(title).size(14.0).color(p.ink));
                            ui.add(
                                egui::Label::new(RichText::new(desc).size(12.5).color(p.ink2))
                                    .wrap(),
                            );
                        });
                    },
                );
                ui.with_layout(Layout::right_to_left(Align::Center), control);
            });
        });
}

// ---------- pages ----------

impl App {
    fn header(&mut self, ctx: &egui::Context) {
        let running = self.job.is_some();
        egui::TopBottomPanel::top("header")
            .frame(
                egui::Frame::new()
                    .fill(ctx.style().visuals.panel_fill)
                    .inner_margin(Margin {
                        left: 18,
                        right: 18,
                        top: 12,
                        bottom: 0,
                    }),
            )
            .show_separator_line(false)
            .show(ctx, |ui| {
                let p = palette(ui);
                let mut go = false;
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(Vec2::splat(28.0), Sense::hover());
                    ui.painter().rect_filled(r, 7.0, p.accent);
                    ui.painter().text(
                        r.center(),
                        Align2::CENTER_CENTER,
                        "♫",
                        FontId::proportional(17.0),
                        p.on_accent,
                    );
                    ui.label(RichText::new("ytmusic-dl").font(semibold(16.0)).color(p.ink));
                    ui.add_space(16.0);

                    // the link box, styled like a search field
                    let btn_w = 140.0;
                    let w = (ui.available_width() - btn_w - 12.0).clamp(220.0, 820.0);
                    let src = source_name(&self.url);
                    egui::Frame::new()
                        .fill(if ui.visuals().dark_mode {
                            Color32::from_rgb(0x1b, 0x1b, 0x1b)
                        } else {
                            Color32::WHITE
                        })
                        .stroke(Stroke::new(1.0_f32, p.stroke_strong))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(Margin::symmetric(10, 2))
                        .show(ui, |ui| {
                            ui.set_width(w - 22.0);
                            ui.horizontal(|ui| {
                                ui.label(RichText::new("🔗").color(p.ink3));
                                let tag_w = if src.is_empty() { 0.0 } else { 112.0 };
                                let resp = ui.add_enabled(
                                    !running,
                                    egui::TextEdit::singleline(&mut self.url)
                                        .hint_text("Paste a Spotify, YouTube Music or YouTube link, or type artist - song")
                                        .frame(false)
                                        .margin(Margin::symmetric(2, 7))
                                        .desired_width(ui.available_width() - tag_w),
                                );
                                if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                                    go = true;
                                }
                                if !src.is_empty() {
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        pill(ui, src, p.accent);
                                    });
                                }
                            });
                        });
                    if running {
                        if primary_button(ui, "⏹  Stop", true).clicked() {
                            if let Some(j) = &self.job {
                                j.stop();
                            }
                        }
                    } else {
                        let has_url = !self.url.trim().is_empty() && self.ffmpeg_ready();
                        let b = ui.add_enabled_ui(has_url, |ui| primary_button(ui, "⬇  Download", false));
                        if b.inner.clicked() {
                            go = true;
                        }
                    }
                });
                if go && !running {
                    self.start(ctx);
                }

                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    for (tab, name) in [
                        (Tab::Downloads, "Downloads"),
                        (Tab::Convert, "Convert"),
                        (Tab::Settings, "Settings"),
                        (Tab::Log, "Log"),
                        (Tab::About, "About"),
                    ] {
                        let on = self.tab == tab;
                        let text = if on {
                            RichText::new(name).font(semibold(14.0)).color(p.ink)
                        } else {
                            RichText::new(name).size(14.0).color(p.ink2)
                        };
                        let resp = ui.add(
                            egui::Button::new(text)
                                .fill(Color32::TRANSPARENT)
                                .stroke(Stroke::NONE)
                                .min_size(Vec2::new(0.0, 36.0)),
                        );
                        if on {
                            let r = resp.rect;
                            let bar = egui::Rect::from_center_size(
                                egui::pos2(r.center().x, r.bottom() - 2.0),
                                Vec2::new(18.0, 3.0),
                            );
                            ui.painter().rect_filled(bar, 1.5, p.accent);
                        }
                        if resp.clicked() {
                            self.tab = tab;
                        }
                    }
                    if self.tab == Tab::Downloads {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let t = if self.show_details { "Hide details" } else { "Show details" };
                            if ui
                                .add(egui::Button::new(RichText::new(t).color(p.ink2)).fill(p.layer))
                                .clicked()
                            {
                                self.show_details = !self.show_details;
                            }
                        });
                    }
                });
                ui.add_space(4.0);
            });
    }

    fn status_bar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::bottom("status")
            .frame(
                egui::Frame::new()
                    .fill(ctx.style().visuals.panel_fill)
                    .inner_margin(Margin::symmetric(18, 8)),
            )
            .show_separator_line(false)
            .show(ctx, |ui| {
                let p = palette(ui);
                ui.horizontal(|ui| {
                    pill(ui, &format!("v{VERSION}"), p.ink2);
                    ui.add_space(6.0);
                    let item = |ui: &mut Ui, k: &str, v: &str| {
                        ui.label(RichText::new(k).size(12.5).color(p.ink3));
                        ui.label(RichText::new(v).size(12.5).color(p.ink2));
                        ui.add_space(10.0);
                    };
                    item(
                        ui,
                        "Format",
                        &format!("{} · {}", self.s.format, self.quality()),
                    );
                    item(ui, "Lyrics", if self.s.lyrics { "on" } else { "off" });
                    item(ui, "Folder", &self.s.outdir);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let (color, text) = if self.conv_thread.is_some() {
                            let n = self.conv.len();
                            let done = self
                                .conv
                                .iter()
                                .filter(|i| {
                                    !matches!(
                                        i.state,
                                        convert::State::Waiting | convert::State::Working
                                    )
                                })
                                .count();
                            (p.violet, format!("Converting · {done} of {n}"))
                        } else if self.job.is_some() {
                            let done = self.count(|s| *s == State::Done);
                            let n = self.rows.len();
                            let t = if n == 0 {
                                "Reading the link…".to_string()
                            } else {
                                format!("Downloading · {done} of {n}")
                            };
                            (p.accent, t)
                        } else {
                            (p.ok, "Ready".to_string())
                        };
                        ui.label(RichText::new(text).size(12.5).color(p.ink2));
                        dot(ui, color);
                    });
                });
            });
    }

    fn vitals(&self, ui: &mut Ui) {
        let p = palette(ui);
        let n = self.rows.len();
        let done = self.count(|s| *s == State::Done);
        let failed = self.count(|s| matches!(s, State::Failed(_)));
        let active = self.count(|s| matches!(s, State::Downloading | State::Tagging));
        let lyrics = self.rows.iter().filter(|r| lyrics_found(&r.lyrics)).count();
        let overall = if n == 0 {
            0.0
        } else {
            self.rows.iter().map(|r| r.percent).sum::<f32>() / n as f32
        };
        let cards: [Vital; 4] = [
            (
                "Progress",
                p.accent,
                format!("{:.0}", overall * 100.0),
                "%".into(),
                format!("{active} downloading now"),
                Some(overall),
            ),
            (
                "Saved",
                p.ok,
                done.to_string(),
                format!("/ {n}"),
                "with tags and cover art".into(),
                None,
            ),
            (
                "Lyrics",
                p.violet,
                lyrics.to_string(),
                String::new(),
                if self.s.lyrics {
                    "found and added".into()
                } else {
                    "turned off".into()
                },
                None,
            ),
            (
                "Failed",
                p.pink,
                failed.to_string(),
                String::new(),
                if failed > 0 {
                    "see the Log tab".into()
                } else {
                    "no problems".into()
                },
                None,
            ),
        ];
        let gap = 10.0;
        let w = ((ui.available_width() - gap * 3.0) / 4.0).floor();
        ui.with_layout(Layout::left_to_right(Align::Min), |ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for (label, color, big, unit, sub, bar) in cards {
                card(p)
                    .inner_margin(Margin::symmetric(16, 12))
                    .show(ui, |ui| {
                        ui.set_width(w - 34.0);
                        ui.set_height(92.0);
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 3.0;
                            ui.horizontal(|ui| {
                                dot(ui, color);
                                ui.label(RichText::new(label).size(13.0).color(p.ink2));
                            });
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 4.0;
                                ui.label(
                                    RichText::new(big)
                                        .font(FontId::proportional(32.0))
                                        .color(p.ink),
                                );
                                if !unit.is_empty() {
                                    ui.label(RichText::new(unit).size(15.0).color(p.ink2));
                                }
                            });
                            // every card keeps the bar's row so all four line up
                            let (r, _) = ui.allocate_exact_size(
                                Vec2::new(ui.available_width(), 4.0),
                                Sense::hover(),
                            );
                            if let Some(v) = bar {
                                ui.painter().rect_filled(r, 2.0, p.stroke_strong);
                                let mut f = r;
                                f.set_width(r.width() * v.clamp(0.0, 1.0));
                                ui.painter().rect_filled(f, 2.0, color);
                            }
                            ui.label(RichText::new(sub).size(12.5).color(p.ink3));
                        });
                    });
            }
        });
    }

    fn options_strip(&mut self, ui: &mut Ui) {
        let p = palette(ui);
        let running = self.job.is_some();
        card(p)
            .inner_margin(Margin::symmetric(14, 10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.add_enabled_ui(!running, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new("Format").size(13.0).color(p.ink2));
                        let opts: Vec<(&str, &str)> = FORMATS.iter().map(|f| (f.0, f.0)).collect();
                        segmented(ui, &mut self.s.format, &opts);
                        ui.add_space(8.0);
                        ui.label(RichText::new("Quality").size(13.0).color(p.ink2));
                        let q = self.quality();
                        egui::ComboBox::from_id_salt("br")
                            .width(110.0)
                            .selected_text(q)
                            .show_ui(ui, |ui| {
                                for b in BITRATES {
                                    let label = if *b == "best" {
                                        "Best".to_string()
                                    } else {
                                        format!("{b} kbps")
                                    };
                                    ui.selectable_value(&mut self.s.bitrate, b.to_string(), label);
                                }
                            });
                    });
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        let sw = |ui: &mut Ui, on: &mut bool, label: &str, tip: &str| {
                            toggle(ui, on).on_hover_text(tip);
                            ui.label(RichText::new(label).color(p.ink))
                                .on_hover_text(tip);
                            ui.add_space(14.0);
                        };
                        sw(
                            ui,
                            &mut self.s.cover,
                            "Cover art",
                            "Embed the album cover in each song",
                        );
                        let cover = self.s.cover;
                        ui.add_enabled_ui(cover, |ui| {
                            sw(
                                ui,
                                &mut self.s.square_cover,
                                "Square cover",
                                "Crop YouTube's wide thumbnail to a square",
                            );
                        });
                        sw(
                            ui,
                            &mut self.s.lyrics,
                            "Lyrics",
                            "Find lyrics and add them to each song",
                        );
                        sw(
                            ui,
                            &mut self.s.archive,
                            "Skip songs already here",
                            "Only download what's new, so a playlist stays in sync",
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let name = std::path::Path::new(&self.s.outdir)
                                .file_name()
                                .map(|n| n.to_string_lossy().into_owned())
                                .unwrap_or_else(|| self.s.outdir.clone());
                            if ui
                                .button(format!("📁  {name}"))
                                .on_hover_text(format!(
                                    "Saving to {}. Click to change.",
                                    self.s.outdir
                                ))
                                .clicked()
                            {
                                if let Some(d) = rfd::FileDialog::new()
                                    .set_directory(&self.s.outdir)
                                    .pick_folder()
                                {
                                    self.s.outdir = d.to_string_lossy().into_owned();
                                }
                            }
                            ui.label(RichText::new("Save to").size(13.0).color(p.ink2));
                        });
                    });
                });
                for w in self.s.warnings() {
                    ui.label(RichText::new(format!("ℹ  {w}")).size(12.5).color(p.warn));
                }
            });
    }

    fn banner(&mut self, ui: &mut Ui) {
        let Some(b) = &self.banner else { return };
        let p = palette(ui);
        let color = if b.ok {
            p.ok
        } else if b.fix.is_some() {
            p.warn
        } else {
            p.danger
        };
        let mut close = false;
        let mut copy = None;
        let mut open = false;
        egui::Frame::new()
            .fill(color.gamma_multiply(0.12))
            .stroke(Stroke::new(1.0_f32, color.gamma_multiply(0.45)))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::symmetric(14, 10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(if b.ok { "✔" } else { "⚠" })
                            .color(color)
                            .size(15.0),
                    );
                    ui.label(RichText::new(&b.msg).color(p.ink));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add(
                                egui::Button::new("✖")
                                    .fill(Color32::TRANSPARENT)
                                    .stroke(Stroke::NONE),
                            )
                            .on_hover_text("Dismiss")
                            .clicked()
                        {
                            close = true;
                        }
                        if b.ok && ui.button("📁  Open folder").clicked() {
                            open = true;
                        }
                    });
                });
                if let Some(fix) = &b.fix {
                    ui.horizontal(|ui| {
                        egui::Frame::new()
                            .fill(p.layer_strong)
                            .corner_radius(CornerRadius::same(6))
                            .inner_margin(Margin::symmetric(10, 6))
                            .show(ui, |ui| {
                                ui.label(RichText::new(fix).monospace().color(p.ink));
                            });
                        if ui.button("📋  Copy").clicked() {
                            copy = Some(fix.clone());
                        }
                    });
                }
            });
        if let Some(c) = copy {
            ui.ctx().copy_text(c);
        }
        if open {
            reveal(&self.s.outdir);
        }
        if close {
            self.banner = None;
        }
    }

    fn empty_state(&self, ui: &mut Ui) {
        let p = palette(ui);
        let running = self.job.is_some();
        ui.vertical_centered(|ui| {
            ui.add_space((ui.available_height() * 0.2).max(16.0));
            let (r, _) = ui.allocate_exact_size(Vec2::splat(64.0), Sense::hover());
            ui.painter().circle_filled(r.center(), 32.0, p.accent.gamma_multiply(0.16));
            ui.painter().text(
                r.center(),
                Align2::CENTER_CENTER,
                "♫",
                FontId::proportional(30.0),
                p.accent,
            );
            ui.add_space(10.0);
            ui.label(
                RichText::new(if running {
                    "Reading the link…"
                } else {
                    "Paste a link to start"
                })
                .font(semibold(18.0))
                .color(p.ink),
            );
            ui.label(
                RichText::new(if running {
                    "Tracks show up here as soon as they start downloading."
                } else {
                    "Playlists, albums and single songs from Spotify, YouTube Music and YouTube all work."
                })
                .color(p.ink2),
            );
        });
    }

    fn tracks(&mut self, ui: &mut Ui) {
        let p = palette(ui);
        let n = self.rows.len();
        let group_of = |s: &State| match s {
            State::Downloading | State::Tagging => 0,
            State::Queued => 1,
            State::Done => 2,
            State::Failed(_) => 3,
        };
        let groups = [
            ("Downloading", p.accent),
            ("Waiting", p.ink3),
            ("Saved", p.ok),
            ("Failed", p.pink),
        ];

        card(p).inner_margin(Margin::same(0)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.set_min_height(ui.available_height());
            let full = ui.available_width();
            let pad = 16.0;
            let col_num = pad;
            let col_title = pad + 40.0;
            let col_status = (full * 0.55).max(col_title + 220.0);
            let col_lyrics = col_status + (full - col_status) * 0.6;
            let title_w = col_status - col_title - 16.0;
            let status_w = col_lyrics - col_status - 16.0;
            let lyrics_w = full - col_lyrics - pad;

            let (hr, _) = ui.allocate_exact_size(Vec2::new(full, 54.0), Sense::hover());
            let painter = ui.painter_at(hr);
            painter.text(
                egui::pos2(hr.left() + pad, hr.top() + 17.0),
                Align2::LEFT_CENTER,
                format!("{n} tracks"),
                semibold(16.0),
                p.ink,
            );
            for (x, t) in [
                (col_num, "#"),
                (col_title, "Title"),
                (col_status, "Status"),
                (col_lyrics, "Lyrics"),
            ] {
                painter.text(
                    egui::pos2(hr.left() + x, hr.top() + 40.0),
                    Align2::LEFT_CENTER,
                    t,
                    FontId::proportional(12.5),
                    p.ink2,
                );
            }
            ui.painter()
                .hline(hr.x_range(), hr.bottom(), Stroke::new(1.0_f32, p.stroke));

            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    for (g, (gname, gcolor)) in groups.iter().enumerate() {
                        let members: Vec<usize> = (0..n)
                            .filter(|&i| group_of(&self.rows[i].state) == g)
                            .collect();
                        if members.is_empty() {
                            continue;
                        }
                        let (gr, gresp) =
                            ui.allocate_exact_size(Vec2::new(full, 36.0), Sense::click());
                        let pt = ui.painter_at(gr);
                        pt.rect_filled(
                            gr,
                            0.0,
                            gcolor.gamma_multiply(if gresp.hovered() { 0.13 } else { 0.07 }),
                        );
                        let x0 = gr.left() + pad;
                        let cy = gr.center().y;
                        pt.text(
                            egui::pos2(x0, cy),
                            Align2::LEFT_CENTER,
                            if self.collapsed[g] { "▸" } else { "▾" },
                            FontId::proportional(13.0),
                            p.ink2,
                        );
                        pt.rect_filled(
                            egui::Rect::from_center_size(
                                egui::pos2(x0 + 24.0, cy),
                                Vec2::splat(9.0),
                            ),
                            2.0,
                            *gcolor,
                        );
                        let tg = pt.text(
                            egui::pos2(x0 + 36.0, cy),
                            Align2::LEFT_CENTER,
                            *gname,
                            semibold(14.5),
                            p.ink,
                        );
                        let count = members.len().to_string();
                        let badge = egui::Rect::from_min_size(
                            egui::pos2(tg.right() + 8.0, cy - 9.0),
                            Vec2::new(12.0 + 7.5 * count.len() as f32, 18.0),
                        );
                        pt.rect_filled(badge, 9.0, gcolor.gamma_multiply(0.25));
                        pt.text(
                            badge.center(),
                            Align2::CENTER_CENTER,
                            count,
                            FontId::proportional(12.0),
                            p.ink,
                        );
                        let line_end = gr.left() + col_status - 16.0;
                        if line_end > badge.right() + 20.0 {
                            pt.hline(
                                (badge.right() + 10.0)..=line_end,
                                cy,
                                Stroke::new(1.0_f32, gcolor.gamma_multiply(0.3)),
                            );
                        }
                        if gresp.clicked() {
                            self.collapsed[g] = !self.collapsed[g];
                        }
                        if self.collapsed[g] {
                            continue;
                        }
                        for i in members {
                            let (rr, resp) =
                                ui.allocate_exact_size(Vec2::new(full, 44.0), Sense::click());
                            if !ui.is_rect_visible(rr) {
                                continue;
                            }
                            let r = &self.rows[i];
                            let sel = self.selected.as_deref() == Some(r.id.as_str());
                            let pt = ui.painter_at(rr);
                            let inner = rr.shrink2(Vec2::new(6.0, 2.0));
                            if sel {
                                pt.rect_filled(inner, 6.0, p.accent.gamma_multiply(0.14));
                                pt.rect_filled(
                                    egui::Rect::from_min_size(
                                        egui::pos2(inner.left(), inner.center().y - 8.0),
                                        Vec2::new(3.0, 16.0),
                                    ),
                                    1.5,
                                    p.accent,
                                );
                            } else if resp.hovered() {
                                pt.rect_filled(inner, 6.0, p.hover);
                            }
                            let cy = rr.center().y;
                            pt.text(
                                egui::pos2(rr.left() + col_num, cy),
                                Align2::LEFT_CENTER,
                                r.index.map(|i| i.to_string()).unwrap_or_else(|| "·".into()),
                                FontId::proportional(13.0),
                                p.ink3,
                            );
                            // title, then artist · album dimmer on the same line
                            let tgal = clipped(
                                ui,
                                &r.title,
                                FontId::proportional(14.0),
                                p.ink,
                                title_w * 0.6,
                            );
                            let tw = tgal.size().x;
                            pt.galley(
                                egui::pos2(rr.left() + col_title, cy - tgal.size().y / 2.0),
                                tgal,
                                p.ink,
                            );
                            let sub = if r.album.is_empty() || r.album == r.title {
                                r.artist.clone()
                            } else if r.artist.is_empty() {
                                r.album.clone()
                            } else {
                                format!("{} · {}", r.artist, r.album)
                            };
                            let room = title_w - tw - 10.0;
                            if !sub.is_empty() && room > 30.0 {
                                let agal =
                                    clipped(ui, &sub, FontId::proportional(13.0), p.ink3, room);
                                pt.galley(
                                    egui::pos2(
                                        rr.left() + col_title + tw + 10.0,
                                        cy - agal.size().y / 2.0,
                                    ),
                                    agal,
                                    p.ink3,
                                );
                            }
                            let sx = rr.left() + col_status;
                            match &r.state {
                                State::Downloading => {
                                    let bar = egui::Rect::from_min_size(
                                        egui::pos2(sx, cy + 6.0),
                                        Vec2::new((status_w * 0.75).max(40.0), 4.0),
                                    );
                                    pt.rect_filled(bar, 2.0, p.stroke_strong);
                                    let mut f = bar;
                                    f.set_width(bar.width() * r.percent.clamp(0.0, 1.0));
                                    pt.rect_filled(f, 2.0, p.accent);
                                    let t =
                                        format!("{:.0}%   {}", r.percent * 100.0, r.detail.trim());
                                    let g = clipped(
                                        ui,
                                        &t,
                                        FontId::proportional(12.5),
                                        p.ink2,
                                        status_w,
                                    );
                                    pt.galley(egui::pos2(sx, cy - 15.0), g, p.ink2);
                                }
                                State::Tagging => {
                                    pt.text(
                                        egui::pos2(sx, cy),
                                        Align2::LEFT_CENTER,
                                        "Converting and tagging…",
                                        FontId::proportional(13.0),
                                        p.accent,
                                    );
                                }
                                State::Queued => {
                                    pt.text(
                                        egui::pos2(sx, cy),
                                        Align2::LEFT_CENTER,
                                        "Waiting",
                                        FontId::proportional(13.0),
                                        p.ink3,
                                    );
                                }
                                State::Done => {
                                    pt.text(
                                        egui::pos2(sx, cy),
                                        Align2::LEFT_CENTER,
                                        "✔  Saved",
                                        FontId::proportional(13.0),
                                        p.ok,
                                    );
                                }
                                State::Failed(e) => {
                                    let g = clipped(
                                        ui,
                                        &format!("✖  {e}"),
                                        FontId::proportional(13.0),
                                        p.danger,
                                        status_w,
                                    );
                                    pt.galley(egui::pos2(sx, cy - g.size().y / 2.0), g, p.danger);
                                }
                            }
                            if !r.lyrics.is_empty() {
                                let c = if lyrics_found(&r.lyrics) {
                                    p.violet
                                } else {
                                    p.ink3
                                };
                                let g =
                                    clipped(ui, &r.lyrics, FontId::proportional(13.0), c, lyrics_w);
                                pt.galley(
                                    egui::pos2(rr.left() + col_lyrics, cy - g.size().y / 2.0),
                                    g,
                                    c,
                                );
                            }
                            if resp.clicked() {
                                self.selected = if sel { None } else { Some(r.id.clone()) };
                                self.show_details = true;
                            }
                        }
                    }
                    ui.add_space(8.0);
                });
        });
    }

    fn details(&self, ui: &mut Ui) {
        let p = palette(ui);
        let sel = self
            .selected
            .as_ref()
            .and_then(|id| self.rows.iter().find(|r| &r.id == id));
        let field = |ui: &mut Ui, icon: &str, color: Color32, label: &str, value: &str| {
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(Vec2::splat(36.0), Sense::hover());
                ui.painter().rect_filled(r, 8.0, color.gamma_multiply(0.16));
                ui.painter().text(
                    r.center(),
                    Align2::CENTER_CENTER,
                    icon,
                    FontId::proportional(16.0),
                    color,
                );
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    ui.label(RichText::new(label).size(12.0).color(p.ink2));
                    ui.add(egui::Label::new(RichText::new(value).color(p.ink)).wrap());
                });
            });
            ui.add_space(10.0);
        };
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| match sel {
                Some(r) => {
                    ui.add(egui::Label::new(RichText::new(&r.title).font(semibold(20.0)).color(p.ink)).wrap());
                    if !r.artist.is_empty() {
                        ui.label(RichText::new(&r.artist).size(14.5).color(p.ink2));
                    }
                    ui.add_space(14.0);
                    let status = match &r.state {
                        State::Queued => "Waiting".to_string(),
                        State::Downloading => format!("Downloading, {:.0}%", r.percent * 100.0),
                        State::Tagging => "Converting and tagging".to_string(),
                        State::Done => "Saved".to_string(),
                        State::Failed(e) => format!("Failed: {e}"),
                    };
                    field(ui, "●", p.accent, "Status", &status);
                    if !r.album.is_empty() {
                        field(ui, "💿", p.violet, "Album", &r.album);
                    }
                    if let Some(i) = r.index {
                        field(ui, "#", p.ink2, "Track number", &i.to_string());
                    }
                    field(
                        ui,
                        "♪",
                        p.pink,
                        "Lyrics",
                        if r.lyrics.is_empty() { "Not looked up" } else { &r.lyrics },
                    );
                    if let Some(f) = &r.file {
                        field(ui, "📄", p.warn, "File", f);
                        ui.horizontal(|ui| {
                            if ui.button("📁  Show in folder").clicked() {
                                reveal(f);
                            }
                            if ui.button("📋  Copy path").clicked() {
                                ui.ctx().copy_text(f.clone());
                            }
                        });
                    }
                }
                None => {
                    ui.label(RichText::new("This download").font(semibold(20.0)).color(p.ink));
                    ui.add_space(12.0);
                    card(p).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(RichText::new("💡  Tips").font(semibold(13.5)).color(p.ink));
                        for t in [
                            "Select a track to see its file, album and lyrics.",
                            "Keep \u{201c}Skip songs already here\u{201d} on and run the same playlist later to fetch only new songs.",
                            "For Premium's 256 kbps audio, pick m4a and choose your browser in Settings, Advanced.",
                        ] {
                            ui.add(egui::Label::new(RichText::new(format!("•  {t}")).size(13.0).color(p.ink2)).wrap());
                        }
                    });
                    ui.add_space(14.0);
                    field(ui, "♫", p.accent, "Format", &format!("{} · {}", self.s.format, self.quality()));
                    field(ui, "📁", p.warn, "Saving to", &self.s.outdir);
                    field(
                        ui,
                        "♪",
                        p.violet,
                        "Lyrics",
                        if !self.s.lyrics {
                            "Off"
                        } else if self.s.musixmatch_key.is_empty() {
                            "From LRCLIB"
                        } else {
                            "From LRCLIB, then Musixmatch"
                        },
                    );
                    field(
                        ui,
                        "🖼",
                        p.pink,
                        "Cover art",
                        if !self.s.cover {
                            "Off"
                        } else if self.s.square_cover {
                            "Square, embedded"
                        } else {
                            "Wide, embedded"
                        },
                    );
                }
            });
    }

    fn downloads(&mut self, ctx: &egui::Context) {
        if self.show_details {
            egui::SidePanel::right("details")
                .resizable(true)
                .default_width(320.0)
                .width_range(260.0..=460.0)
                .show_separator_line(false)
                .frame(page_frame(ctx, 0, 18))
                .show(ctx, |ui| {
                    let p = palette(ui);
                    card(p).inner_margin(Margin::same(18)).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.set_min_height(ui.available_height());
                        self.details(ui);
                    });
                });
        }
        egui::CentralPanel::default()
            .frame(page_frame(ctx, 18, 12))
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing.y = 10.0;
                self.vitals(ui);
                self.options_strip(ui);
                self.setup_card(ui);
                self.banner(ui);
                if self.rows.is_empty() {
                    self.empty_state(ui);
                } else {
                    self.tracks(ui);
                }
            });
    }

    fn settings_page(&mut self, ctx: &egui::Context) {
        egui::SidePanel::left("rail")
            .exact_width(230.0)
            .resizable(false)
            .show_separator_line(false)
            .frame(page_frame(ctx, 18, 8))
            .show(ctx, |ui| {
                let p = palette(ui);
                ui.add_space(44.0);
                for (sec, icon, name) in [
                    (Section::Output, "⬇", "Output"),
                    (Section::Lyrics, "♪", "Lyrics"),
                    (Section::Advanced, "⚙", "Advanced"),
                    (Section::Appearance, "◐", "Appearance"),
                ] {
                    let on = self.section == sec;
                    let (r, resp) = ui
                        .allocate_exact_size(Vec2::new(ui.available_width(), 40.0), Sense::click());
                    if on || resp.hovered() {
                        ui.painter()
                            .rect_filled(r, 6.0, if on { p.layer_strong } else { p.hover });
                    }
                    if on {
                        ui.painter().rect_filled(
                            egui::Rect::from_min_size(
                                egui::pos2(r.left(), r.top() + 11.0),
                                Vec2::new(3.0, 18.0),
                            ),
                            1.5,
                            p.accent,
                        );
                    }
                    ui.painter().text(
                        egui::pos2(r.left() + 18.0, r.center().y),
                        Align2::LEFT_CENTER,
                        icon,
                        FontId::proportional(15.0),
                        p.ink2,
                    );
                    ui.painter().text(
                        egui::pos2(r.left() + 44.0, r.center().y),
                        Align2::LEFT_CENTER,
                        name,
                        FontId::proportional(14.0),
                        p.ink,
                    );
                    if resp.clicked() {
                        self.section = sec;
                    }
                }
            });
        egui::CentralPanel::default()
            .frame(page_frame(ctx, 16, 18))
            .show(ctx, |ui| {
                let p = palette(ui);
                let title = match self.section {
                    Section::Output => "Output",
                    Section::Lyrics => "Lyrics",
                    Section::Advanced => "Advanced",
                    Section::Appearance => "Appearance",
                };
                ui.label(RichText::new(title).font(semibold(22.0)).color(p.ink));
                ui.add_space(6.0);
                let running = self.job.is_some();
                if running && self.section != Section::Appearance {
                    ui.label(
                        RichText::new("These apply to the next download.")
                            .size(12.5)
                            .color(p.ink3),
                    );
                }
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 4.0;
                        match self.section {
                            Section::Output => self.output_settings(ui),
                            Section::Lyrics => self.lyrics_settings(ui),
                            Section::Advanced => self.advanced_settings(ui),
                            Section::Appearance => self.appearance_settings(ui),
                        }
                    });
            });
    }

    fn output_settings(&mut self, ui: &mut Ui) {
        let opts: Vec<(&str, &str)> = FORMATS.iter().map(|f| (f.0, f.0)).collect();
        setting(
            ui,
            "♫",
            "Audio format",
            "opus and m4a keep YouTube's audio as it is. mp3 plays everywhere.",
            |ui| {
                segmented(ui, &mut self.s.format, &opts);
            },
        );
        let q = self.quality();
        setting(
            ui,
            "◔",
            "Quality",
            "Best keeps the source bitrate. Higher numbers only make files bigger.",
            |ui| {
                egui::ComboBox::from_id_salt("br2")
                    .selected_text(q)
                    .show_ui(ui, |ui| {
                        for b in BITRATES {
                            let label = if *b == "best" {
                                "Best".to_string()
                            } else {
                                format!("{b} kbps")
                            };
                            ui.selectable_value(&mut self.s.bitrate, b.to_string(), label);
                        }
                    });
            },
        );
        setting(ui, "📁", "Save to", "Songs go into this folder.", |ui| {
            if ui.button("Browse").clicked() {
                if let Some(d) = rfd::FileDialog::new()
                    .set_directory(&self.s.outdir)
                    .pick_folder()
                {
                    self.s.outdir = d.to_string_lossy().into_owned();
                }
            }
            ui.add(
                egui::TextEdit::singleline(&mut self.s.outdir)
                    .desired_width(230.0)
                    .margin(Margin::symmetric(8, 6)),
            );
        });
        setting(
            ui,
            "🖼",
            "Cover art",
            "Embed the album cover in each song.",
            |ui| {
                toggle(ui, &mut self.s.cover);
            },
        );
        let cover = self.s.cover;
        setting(
            ui,
            "▣",
            "Square cover",
            "Crop YouTube's wide thumbnail to a square, like a real album cover.",
            |ui| {
                ui.add_enabled_ui(cover, |ui| toggle(ui, &mut self.s.square_cover));
            },
        );
        setting(
            ui,
            "⟳",
            "Skip songs already in the folder",
            "Run the same playlist again later and only new songs download.",
            |ui| {
                toggle(ui, &mut self.s.archive);
            },
        );
        let p = palette(ui);
        for w in self.s.warnings() {
            ui.label(RichText::new(format!("ℹ  {w}")).size(12.5).color(p.warn));
        }
    }

    fn lyrics_settings(&mut self, ui: &mut Ui) {
        setting(
            ui,
            "♪",
            "Find lyrics",
            "Look up each song on LRCLIB and add the lyrics to it.",
            |ui| {
                toggle(ui, &mut self.s.lyrics);
            },
        );
        let on = self.s.lyrics;
        setting(
            ui,
            "📄",
            "Save a .lrc file",
            "Synced lyrics in a file next to each song, for players that scroll lyrics.",
            |ui| {
                ui.add_enabled_ui(on, |ui| toggle(ui, &mut self.s.lrc_file));
            },
        );
        setting(
            ui,
            "⏱",
            "Embed synced lyrics",
            "Put the timestamped text inside the song instead of plain text.",
            |ui| {
                ui.add_enabled_ui(on, |ui| toggle(ui, &mut self.s.embed_synced));
            },
        );
        setting(
            ui,
            "🔑",
            "Musixmatch API key",
            "Optional. Your own key from developer.musixmatch.com, used when LRCLIB has nothing.",
            |ui| {
                ui.add_enabled(
                    on,
                    egui::TextEdit::singleline(&mut self.s.musixmatch_key)
                        .password(true)
                        .desired_width(240.0)
                        .margin(Margin::symmetric(8, 6))
                        .hint_text("not set"),
                );
            },
        );
    }

    fn advanced_settings(&mut self, ui: &mut Ui) {
        setting(
            ui,
            "⌨",
            "ytmusic-dl program",
            "Leave empty to use the one built into this app, then PATH, then python -m ytmusic_dl.",
            |ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.s.program)
                        .desired_width(260.0)
                        .margin(Margin::symmetric(8, 6))
                        .hint_text("automatic"),
                );
            },
        );
        setting(
            ui,
            "🎞",
            "ffmpeg folder",
            "Leave empty to use the built-in ffmpeg, or the one on PATH.",
            |ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.s.ffmpeg_dir)
                        .desired_width(260.0)
                        .margin(Margin::symmetric(8, 6))
                        .hint_text("automatic"),
                );
            },
        );
        if tools::can_download() {
            let running = self.setup.lock().map(|s| s.running).unwrap_or(false);
            let desc = match tools::own_version() {
                Some(d) => {
                    format!("The app's own copy, downloaded {d}. Update to get the newest build.")
                }
                None => "Not downloaded yet.".to_string(),
            };
            let mut get = false;
            setting(ui, "⬇", "Built-in ffmpeg", &desc, |ui| {
                let label = if running {
                    "Downloading…"
                } else {
                    "Update ffmpeg"
                };
                if ui
                    .add_enabled(
                        !running && self.job.is_none() && self.conv_thread.is_none(),
                        egui::Button::new(label),
                    )
                    .clicked()
                {
                    get = true;
                }
            });
            if get {
                self.get_ffmpeg(ui.ctx());
            }
        }
        let current = if self.s.cookies_from_browser.is_empty() {
            "None".to_string()
        } else {
            self.s.cookies_from_browser.clone()
        };
        setting(
            ui,
            "🍪",
            "Cookies from browser",
            "Needed for private playlists, or Premium's 256 kbps audio with the m4a format.",
            |ui| {
                egui::ComboBox::from_id_salt("ck")
                    .selected_text(current)
                    .show_ui(ui, |ui| {
                        for b in BROWSERS {
                            ui.selectable_value(
                                &mut self.s.cookies_from_browser,
                                b.to_string(),
                                if b.is_empty() { "None" } else { b },
                            );
                        }
                    });
            },
        );
        setting(
            ui,
            "⇶",
            "Spotify songs at once",
            "How many Spotify songs download in parallel.",
            |ui| {
                ui.add(egui::DragValue::new(&mut self.s.threads).range(1..=16));
            },
        );
        setting(
            ui,
            "…",
            "Extra arguments",
            "Passed to ytmusic-dl as they are, for example --cookies cookies.txt",
            |ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.s.extra_args)
                        .desired_width(260.0)
                        .margin(Margin::symmetric(8, 6)),
                );
            },
        );
    }

    fn appearance_settings(&mut self, ui: &mut Ui) {
        let mut changed = false;
        setting(
            ui,
            "◐",
            "Theme",
            "Follow your system, or always use light or dark.",
            |ui| {
                changed = segmented(
                    ui,
                    &mut self.s.theme,
                    &[("system", "System"), ("light", "Light"), ("dark", "Dark")],
                );
            },
        );
        if changed {
            theme::set_theme(ui.ctx(), &self.s.theme);
        }
    }

    fn log_page(&mut self, ctx: &egui::Context) {
        egui::CentralPanel::default()
            .frame(page_frame(ctx, 18, 18))
            .show(ctx, |ui| {
                let p = palette(ui);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Log").font(semibold(22.0)).color(p.ink));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.button("Clear").clicked() {
                            self.log.clear();
                        }
                        if ui.button("📋  Copy all").clicked() {
                            ui.ctx().copy_text(self.log.join("\n"));
                        }
                    });
                });
                ui.add_space(6.0);
                card(p).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.set_min_height(ui.available_height());
                    if self.log.is_empty() {
                        ui.label(
                            RichText::new(
                                "Nothing yet. Messages from ytmusic-dl show here while it runs.",
                            )
                            .color(p.ink3),
                        );
                    }
                    egui::ScrollArea::vertical()
                        .auto_shrink([false, false])
                        .stick_to_bottom(true)
                        .show(ui, |ui| {
                            for l in &self.log {
                                let c = if l.starts_with("ERROR") || l.contains("error:") {
                                    p.danger
                                } else if l.starts_with("WARNING") {
                                    p.warn
                                } else {
                                    p.ink2
                                };
                                ui.label(RichText::new(l).monospace().color(c));
                            }
                        });
                });
            });
    }

    fn about_page(&mut self, ctx: &egui::Context) {
        egui::CentralPanel::default()
            .frame(page_frame(ctx, 18, 18))
            .show(ctx, |ui| {
                let p = palette(ui);
                card(p).inner_margin(Margin::same(22)).show(ui, |ui| {
                    ui.set_width(ui.available_width().min(720.0));
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(Vec2::splat(56.0), Sense::hover());
                        ui.painter().rect_filled(r, 12.0, p.accent);
                        ui.painter().text(
                            r.center(),
                            Align2::CENTER_CENTER,
                            "♫",
                            FontId::proportional(30.0),
                            p.on_accent,
                        );
                        ui.vertical(|ui| {
                            ui.label(RichText::new("ytmusic-dl").font(semibold(22.0)).color(p.ink));
                            ui.label(RichText::new(format!("Desktop app, version {VERSION}")).color(p.ink2));
                        });
                    });
                    ui.add_space(12.0);
                    ui.add(egui::Label::new(RichText::new(
                        "Downloads songs, albums and playlists from Spotify, YouTube Music and YouTube with tags, cover art and lyrics. It runs the ytmusic-dl command-line tool, which uses yt-dlp, spotDL and ffmpeg.",
                    ).color(p.ink2)).wrap());
                    ui.add_space(6.0);
                    ui.add(egui::Label::new(RichText::new(
                        "Lyrics come from LRCLIB, and from Musixmatch only when you add your own API key.",
                    ).color(p.ink2)).wrap());
                    ui.add_space(10.0);
                    ui.hyperlink_to("github.com/partham20/ytmusic-dl", "https://github.com/partham20/ytmusic-dl");
                });
            });
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let events: Vec<Event> = self
            .rx
            .as_ref()
            .map(|rx| rx.try_iter().collect())
            .unwrap_or_default();
        for ev in events {
            self.handle(ev);
        }
        self.convert_poll(ctx);
        if self.s != self.saved {
            self.s.save();
            self.saved = self.s.clone();
        }
        self.header(ctx);
        self.status_bar(ctx);
        match self.tab {
            Tab::Downloads => self.downloads(ctx),
            Tab::Convert => self.convert_page(ctx),
            Tab::Settings => self.settings_page(ctx),
            Tab::Log => self.log_page(ctx),
            Tab::About => self.about_page(ctx),
        }
    }
}

/// Window icon: a rounded accent square with a music note, drawn here so no image file ships.
fn icon() -> egui::IconData {
    let n = 64usize;
    let mut rgba = vec![0u8; n * n * 4];
    for y in 0..n {
        for x in 0..n {
            let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
            let r = 14.0;
            let cx = fx.clamp(r, n as f32 - r);
            let cy = fy.clamp(r, n as f32 - r);
            if ((fx - cx).powi(2) + (fy - cy).powi(2)).sqrt() > r {
                continue;
            }
            let head = (fx - 27.0).powi(2) / 70.0 + (fy - 44.0).powi(2) / 40.0 <= 1.0;
            let stem = (32.0..=36.0).contains(&fx) && (14.0..=44.0).contains(&fy);
            let flag = (36.0..=46.0).contains(&fx) && {
                let top = 14.0 + (fx - 36.0) * 0.6;
                (top..=top + 6.0).contains(&fy)
            };
            let c = if head || stem || flag {
                [0x00, 0x21, 0x3b, 255]
            } else {
                [0x4c, 0xc2, 0xff, 255]
            };
            let i = (y * n + x) * 4;
            rgba[i..i + 4].copy_from_slice(&c);
        }
    }
    egui::IconData {
        rgba,
        width: n as u32,
        height: n as u32,
    }
}

fn main() -> eframe::Result<()> {
    let url = std::env::args().nth(1).filter(|a| !a.trim().is_empty());
    // `ytmusic-dl-gui --setup-ffmpeg`: get ffmpeg without opening a window (used by CI).
    if url.as_deref() == Some("--setup-ffmpeg") {
        match tools::download_ffmpeg(&|_, _| {}) {
            Ok(d) => {
                println!("{}", d.display());
                std::process::exit(0)
            }
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(1)
            }
        }
    }
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("ytmusic-dl")
            .with_inner_size([1180.0, 760.0])
            .with_min_inner_size([860.0, 540.0])
            .with_icon(icon()),
        ..Default::default()
    };
    eframe::run_native(
        "ytmusic-dl",
        opts,
        Box::new(move |cc| Ok(Box::new(App::new(cc, url)))),
    )
}

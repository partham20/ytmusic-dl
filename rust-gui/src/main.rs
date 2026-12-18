#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use eframe::egui;
use std::sync::mpsc::{self, Receiver};
use ytmd::engine::{self, Event, Job};
use ytmd::settings::{Settings, BITRATES, BROWSERS, FORMATS};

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
    percent: f32,
    detail: String,
    state: State,
    lyrics: String,
}

struct App {
    s: Settings,
    saved: Settings,
    url: String,
    rows: Vec<Row>,
    log: Vec<String>,
    job: Option<Job>,
    rx: Option<Receiver<Event>>,
    banner: Option<(bool, String)>,
    show_settings: bool,
}

impl App {
    fn new() -> Self {
        let s = Settings::load();
        Self {
            saved: s.clone(),
            s,
            url: String::new(),
            rows: Vec::new(),
            log: Vec::new(),
            job: None,
            rx: None,
            banner: None,
            show_settings: false,
        }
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
            percent: 0.0,
            detail: String::new(),
            state: State::Queued,
            lyrics: String::new(),
        });
        self.rows.last_mut().unwrap()
    }

    fn start(&mut self, ctx: &egui::Context) {
        self.rows.clear();
        self.log.clear();
        self.banner = None;
        let (tx, rx) = mpsc::channel();
        let c = ctx.clone();
        match engine::start(&self.s, &self.url, tx, move || c.request_repaint()) {
            Ok(job) => {
                self.job = Some(job);
                self.rx = Some(rx);
            }
            Err(e) => self.banner = Some((false, e)),
        }
    }

    fn handle(&mut self, ev: Event) {
        match ev {
            Event::Started(t) => {
                let r = self.row(&t.id);
                r.index = t.index;
                r.title = t.title;
                r.artist = t.artist;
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
                self.log.push(l);
                if self.log.len() > 500 {
                    self.log.drain(..100);
                }
            }
            Event::Finished { ok, cancelled } => {
                self.job = None;
                let done = self.rows.iter().filter(|r| r.state == State::Done).count();
                let failed = self
                    .rows
                    .iter()
                    .filter(|r| matches!(r.state, State::Failed(_)))
                    .count();
                let msg = if cancelled {
                    format!("Stopped. {done} saved.")
                } else if self.rows.is_empty() && ok {
                    "Nothing new to download (already in this folder).".to_string()
                } else if failed > 0 || !ok {
                    format!("Finished: {done} saved, {failed} failed. See the log for details.")
                } else {
                    format!("Finished: {done} saved to {}", self.s.outdir)
                };
                self.banner = Some((ok && failed == 0 && !cancelled, msg));
            }
        }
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
        if self.s != self.saved {
            self.s.save();
            self.saved = self.s.clone();
        }
        let running = self.job.is_some();

        egui::TopBottomPanel::top("controls").show(ctx, |ui| {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let w = ui.available_width() - 110.0;
                ui.add_enabled(
                    !running,
                    egui::TextEdit::singleline(&mut self.url)
                        .hint_text("Spotify / YouTube / YouTube Music link, or artist - song")
                        .desired_width(w),
                );
                if running {
                    if ui.button("⏹ Stop").clicked() {
                        if let Some(j) = &self.job {
                            j.stop();
                        }
                    }
                } else if ui.button("⬇ Download").clicked() {
                    self.start(ctx);
                }
            });
            ui.add_enabled_ui(!running, |ui| {
                ui.horizontal(|ui| {
                    ui.label("Format");
                    egui::ComboBox::from_id_salt("fmt")
                        .selected_text(&self.s.format)
                        .show_ui(ui, |ui| {
                            for f in FORMATS {
                                ui.selectable_value(&mut self.s.format, f.0.to_string(), f.0);
                            }
                        });
                    ui.label("Bitrate");
                    egui::ComboBox::from_id_salt("br")
                        .selected_text(&self.s.bitrate)
                        .show_ui(ui, |ui| {
                            for b in BITRATES {
                                let label = if *b == "best" {
                                    "best".to_string()
                                } else {
                                    format!("{b} kbps")
                                };
                                ui.selectable_value(&mut self.s.bitrate, b.to_string(), label);
                            }
                        });
                    ui.label("Folder");
                    ui.add(egui::TextEdit::singleline(&mut self.s.outdir).desired_width(260.0));
                    if ui.button("📁").on_hover_text("Choose folder").clicked() {
                        if let Some(p) = rfd::FileDialog::new()
                            .set_directory(&self.s.outdir)
                            .pick_folder()
                        {
                            self.s.outdir = p.to_string_lossy().into_owned();
                        }
                    }
                });
                ui.horizontal(|ui| {
                    ui.checkbox(&mut self.s.cover, "Cover art");
                    ui.add_enabled(
                        self.s.cover,
                        egui::Checkbox::new(&mut self.s.square_cover, "Square cover"),
                    );
                    ui.checkbox(&mut self.s.lyrics, "Lyrics");
                    ui.checkbox(&mut self.s.archive, "Skip songs already in folder");
                    ui.toggle_value(&mut self.show_settings, "⚙ Settings");
                });
            });
            for w in self.s.warnings() {
                ui.colored_label(egui::Color32::from_rgb(200, 150, 40), format!("ℹ {w}"));
            }
            if let Some((ok, msg)) = &self.banner {
                let c = if *ok {
                    egui::Color32::from_rgb(60, 170, 90)
                } else {
                    egui::Color32::from_rgb(210, 80, 70)
                };
                ui.colored_label(c, msg);
            }
            ui.add_space(4.0);
        });

        if self.show_settings {
            egui::Window::new("Settings")
                .open(&mut self.show_settings)
                .show(ctx, |ui| {
                    egui::Grid::new("set")
                        .num_columns(2)
                        .spacing([10.0, 6.0])
                        .show(ui, |ui| {
                            ui.label("ytmusic-dl program");
                            ui.add(
                                egui::TextEdit::singleline(&mut self.s.program)
                                    .hint_text("auto: next to this app, PATH, then python -m"),
                            );
                            ui.end_row();
                            ui.label("ffmpeg folder");
                            ui.add(
                                egui::TextEdit::singleline(&mut self.s.ffmpeg_dir)
                                    .hint_text("auto: PATH"),
                            );
                            ui.end_row();
                            ui.label("Cookies from browser");
                            egui::ComboBox::from_id_salt("ck")
                                .selected_text(if self.s.cookies_from_browser.is_empty() {
                                    "none"
                                } else {
                                    &self.s.cookies_from_browser
                                })
                                .show_ui(ui, |ui| {
                                    for b in BROWSERS {
                                        ui.selectable_value(
                                            &mut self.s.cookies_from_browser,
                                            b.to_string(),
                                            if b.is_empty() { "none" } else { b },
                                        );
                                    }
                                })
                                .response
                                .on_hover_text("For private playlists, or Premium's 256 kbps AAC");
                            ui.end_row();
                            ui.label("Write .lrc file");
                            ui.checkbox(&mut self.s.lrc_file, "synced lyrics next to each song");
                            ui.end_row();
                            ui.label("Embedded lyrics");
                            ui.checkbox(
                                &mut self.s.embed_synced,
                                "embed synced (timestamped) text, not plain",
                            );
                            ui.end_row();
                            ui.label("Musixmatch API key");
                            ui.add(
                                egui::TextEdit::singleline(&mut self.s.musixmatch_key)
                                    .password(true)
                                    .hint_text("optional, used when LRCLIB has nothing"),
                            );
                            ui.end_row();
                            ui.label("Spotify songs at once");
                            ui.add(egui::DragValue::new(&mut self.s.threads).range(1..=16));
                            ui.end_row();
                            ui.label("Extra ytmusic-dl args");
                            ui.add(egui::TextEdit::singleline(&mut self.s.extra_args));
                            ui.end_row();
                        });
                });
        }

        egui::TopBottomPanel::bottom("log")
            .resizable(true)
            .show(ctx, |ui| {
                egui::CollapsingHeader::new(format!("Log ({})", self.log.len())).show(ui, |ui| {
                    egui::ScrollArea::vertical()
                        .max_height(160.0)
                        .stick_to_bottom(true)
                        .show(ui, |ui| {
                            for l in &self.log {
                                ui.monospace(l);
                            }
                        });
                });
            });

        egui::CentralPanel::default().show(ctx, |ui| {
            if self.rows.is_empty() {
                ui.centered_and_justified(|ui| {
                    ui.label(if running {
                        "Reading the link…"
                    } else {
                        "Tracks show here as they download."
                    });
                });
                return;
            }
            let done = self.rows.iter().filter(|r| r.state == State::Done).count();
            ui.label(format!("{done} / {} tracks", self.rows.len()));
            egui::ScrollArea::vertical().show(ui, |ui| {
                egui::Grid::new("tracks")
                    .num_columns(5)
                    .striped(true)
                    .spacing([12.0, 6.0])
                    .show(ui, |ui| {
                        ui.strong("#");
                        ui.strong("Title");
                        ui.strong("Artist");
                        ui.strong("Progress");
                        ui.strong("Lyrics");
                        ui.end_row();
                        for r in &self.rows {
                            ui.label(r.index.map(|i| format!("{i:03}")).unwrap_or_default());
                            ui.label(&r.title);
                            ui.label(&r.artist);
                            match &r.state {
                                State::Failed(e) => {
                                    ui.colored_label(
                                        egui::Color32::from_rgb(210, 80, 70),
                                        format!("✖ {e}"),
                                    );
                                }
                                st => {
                                    let text = match st {
                                        State::Done => "✔ done".to_string(),
                                        State::Tagging => "converting + tagging…".to_string(),
                                        State::Queued => "waiting".to_string(),
                                        _ => format!("{:.0}%  {}", r.percent * 100.0, r.detail),
                                    };
                                    ui.add(
                                        egui::ProgressBar::new(r.percent)
                                            .desired_width(220.0)
                                            .text(text),
                                    );
                                }
                            }
                            ui.label(&r.lyrics);
                            ui.end_row();
                        }
                    });
            });
        });
    }
}

fn main() -> eframe::Result<()> {
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([900.0, 620.0])
            .with_min_inner_size([640.0, 360.0]),
        ..Default::default()
    };
    eframe::run_native("ytmusic-dl", opts, Box::new(|_cc| Ok(Box::new(App::new()))))
}

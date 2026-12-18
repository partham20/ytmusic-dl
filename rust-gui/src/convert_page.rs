//! The Convert page: turn songs you already have into another format (for example opus to mp3
//! for a CD), keeping tags, cover art and lyrics, into a separate folder.

use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::mpsc;

use eframe::egui::{self, Align, Layout, Margin, RichText, Ui};

use crate::theme::{card, palette, pill, primary_button, segmented, semibold, toggle};
use crate::{clipped, dot, page_frame, reveal, App, Banner};
use ytmd::convert::{self, State};
use ytmd::tools;

fn mb(b: u64) -> String {
    let m = b as f64 / 1_048_576.0;
    if m >= 1024.0 {
        format!("{:.2} GB", m / 1024.0)
    } else {
        format!("{m:.0} MB")
    }
}

fn hms(secs: f64) -> String {
    let s = secs.round() as u64;
    let (h, m) = (s / 3600, (s % 3600) / 60);
    if h > 0 {
        format!("{h} h {m} min")
    } else {
        format!("{m} min {} s", s % 60)
    }
}

impl App {
    fn conv_out(&self) -> PathBuf {
        if self.s.conv_outdir.trim().is_empty() {
            Path::new(&self.s.outdir).join("Converted")
        } else {
            PathBuf::from(self.s.conv_outdir.trim())
        }
    }

    fn conv_kbps(&self) -> Option<u32> {
        self.s.conv_bitrate.parse().ok()
    }

    fn conv_busy(&self) -> bool {
        self.conv_thread.is_some() || self.conv_scan.is_some()
    }

    fn conv_add(&mut self, ctx: &egui::Context, inputs: Vec<PathBuf>) {
        if inputs.is_empty() || self.conv_busy() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        let c = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(convert::scan(&inputs));
            c.request_repaint();
        });
        self.conv_scan = Some(rx);
    }

    /// Pick up scan results and conversion progress; called every frame.
    pub(crate) fn convert_poll(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.conv_scan {
            if let Ok(items) = rx.try_recv() {
                let known: std::collections::HashSet<PathBuf> =
                    self.conv.iter().map(|i| i.src.clone()).collect();
                let new: Vec<_> = items
                    .into_iter()
                    .filter(|i| !known.contains(&i.src))
                    .collect();
                if new.is_empty() {
                    self.conv_banner = Some(Banner::new(false, "No new audio files there."));
                }
                self.conv.extend(new);
                self.conv_scan = None;
            }
        }
        if let Some(rx) = &self.conv_rx {
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
            for (i, st) in rx.try_iter() {
                if let Some(it) = self.conv.get_mut(i) {
                    it.state = st;
                }
            }
        }
        if self.conv_thread.as_ref().is_some_and(|t| t.is_finished()) {
            self.conv_thread = None;
            self.conv_rx = None;
            let failed = self
                .conv
                .iter()
                .filter(|i| matches!(i.state, State::Failed(_)))
                .count();
            let done = self
                .conv
                .iter()
                .filter(|i| matches!(i.state, State::Done(_)))
                .count();
            let msg = if self.conv_stop.load(Ordering::Relaxed) {
                format!("Stopped: {done} converted.")
            } else if failed > 0 {
                format!("Finished: {done} converted, {failed} failed (hover a song to see why).")
            } else {
                format!(
                    "Finished: {done} converted into {}.",
                    self.conv_out().display()
                )
            };
            self.conv_banner = Some(Banner::new(failed == 0, msg));
        }
        // Files dropped on the window go to the Convert list.
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.clone())
                .collect()
        });
        if !dropped.is_empty() {
            self.tab = crate::Tab::Convert;
            self.conv_add(ctx, dropped);
        }
    }

    fn conv_start(&mut self, ctx: &egui::Context) {
        if self.conv.is_empty() || self.conv_busy() || !self.ffmpeg_ready() {
            return;
        }
        for it in &mut self.conv {
            it.state = State::Waiting;
        }
        self.conv_banner = None;
        self.conv_stop.store(false, Ordering::Relaxed);
        let job = convert::Job {
            ffmpeg: tools::ffmpeg(&self.s),
            out_dir: self.conv_out(),
            fmt: self.s.conv_format.clone(),
            kbps: self.conv_kbps(),
            skip_existing: self.s.conv_skip_existing,
        };
        let items: Vec<_> = self
            .conv
            .iter()
            .enumerate()
            .map(|(i, it)| (i, it.src.clone(), it.rel.clone()))
            .collect();
        let (tx, rx) = mpsc::channel();
        let (stop, c) = (self.conv_stop.clone(), ctx.clone());
        self.conv_thread = Some(std::thread::spawn(move || {
            convert::run(job, items, tx, stop);
            c.request_repaint();
        }));
        self.conv_rx = Some(rx);
    }

    fn conv_fit_cd(&mut self) {
        match convert::fit_kbps(&self.conv, convert::CD_BYTES) {
            Some(k) => {
                self.s.conv_format = "mp3".into();
                self.s.conv_bitrate = k.to_string();
                self.conv_banner = Some(Banner::new(
                    true,
                    format!("mp3 at {k} kbps fits a 700 MB CD."),
                ));
            }
            None => {
                self.conv_banner = Some(Banner::new(
                    false,
                    "These songs don't fit on one 700 MB CD even at 64 kbps. Remove some, or split them over two CDs.",
                ));
            }
        }
    }

    pub(crate) fn convert_page(&mut self, ctx: &egui::Context) {
        egui::CentralPanel::default()
            .frame(page_frame(ctx, 18, 18))
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing.y = 10.0;
                self.conv_files_card(ui);
                self.conv_options_card(ui);
                self.setup_card(ui);
                self.conv_banner_ui(ui);
                self.conv_list(ui);
            });
    }

    fn conv_files_card(&mut self, ui: &mut Ui) {
        let p = palette(ui);
        let busy = self.conv_busy();
        let mut add = Vec::new();
        let mut start = false;
        card(p).inner_margin(Margin::symmetric(14, 12)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(RichText::new("Convert songs you already have").font(semibold(16.0)).color(p.ink));
                    let secs: f64 = self.conv.iter().map(|i| i.secs).sum();
                    let bytes: u64 = self.conv.iter().map(|i| i.bytes).sum();
                    let t = if self.conv_scan.is_some() {
                        "Reading files…".to_string()
                    } else if self.conv.is_empty() {
                        "Add files or a folder, or drop them on this window. Tags, cover art and lyrics are kept.".to_string()
                    } else {
                        format!("{} songs · {} · {} now", self.conv.len(), hms(secs), mb(bytes))
                    };
                    ui.label(RichText::new(t).size(13.0).color(p.ink2));
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if self.conv_thread.is_some() {
                        if primary_button(ui, "⏹  Stop", true).clicked() {
                            self.conv_stop.store(true, Ordering::Relaxed);
                        }
                    } else {
                        let n = self.conv.len();
                        let ok = n > 0 && !busy && self.ffmpeg_ready();
                        let label = if n == 1 { "⟳  Convert 1 song".to_string() } else { format!("⟳  Convert {n} songs") };
                        if ui.add_enabled_ui(ok, |ui| primary_button(ui, &label, false)).inner.clicked() {
                            start = true;
                        }
                    }
                    ui.add_enabled_ui(!busy, |ui| {
                        if ui.button("Clear").clicked() {
                            self.conv.clear();
                            self.conv_banner = None;
                        }
                        if ui.button("📂  Add folder").clicked() {
                            if let Some(d) = rfd::FileDialog::new().pick_folder() {
                                add.push(d);
                            }
                        }
                        if ui.button("➕  Add files").clicked() {
                            if let Some(f) = rfd::FileDialog::new()
                                .add_filter("Audio", convert::AUDIO_EXTS)
                                .pick_files()
                            {
                                add.extend(f);
                            }
                        }
                    });
                });
            });
        });
        let ctx = ui.ctx().clone();
        self.conv_add(&ctx, add);
        if start {
            self.conv_start(&ctx);
        }
    }

    fn conv_options_card(&mut self, ui: &mut Ui) {
        let p = palette(ui);
        let busy = self.conv_busy();
        let mut fit = false;
        card(p).inner_margin(Margin::symmetric(14, 10)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add_enabled_ui(!busy, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("To").size(13.0).color(p.ink2));
                    let opts: Vec<(&str, &str)> = convert::TARGETS.iter().map(|f| (*f, *f)).collect();
                    segmented(ui, &mut self.s.conv_format, &opts);
                    ui.add_space(8.0);
                    let lossless = matches!(self.s.conv_format.as_str(), "flac" | "wav");
                    ui.add_enabled_ui(!lossless, |ui| {
                        ui.label(RichText::new("Bitrate").size(13.0).color(p.ink2));
                        let cur = match self.conv_kbps() {
                            Some(k) => format!("{k} kbps"),
                            None => "Best".to_string(),
                        };
                        egui::ComboBox::from_id_salt("conv_br")
                            .width(110.0)
                            .selected_text(cur)
                            .show_ui(ui, |ui| {
                                ui.selectable_value(&mut self.s.conv_bitrate, "best".to_string(), "Best");
                                for k in convert::KBPS {
                                    ui.selectable_value(&mut self.s.conv_bitrate, k.to_string(), format!("{k} kbps"));
                                }
                            });
                    });
                    ui.add_space(8.0);
                    if ui
                        .add_enabled(!self.conv.is_empty(), egui::Button::new("💿  Fit to CD"))
                        .on_hover_text("Pick the best mp3 bitrate that fits these songs on one 700 MB CD")
                        .clicked()
                    {
                        fit = true;
                    }
                });
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    toggle(ui, &mut self.s.conv_skip_existing)
                        .on_hover_text("Leave songs that are already in the output folder alone");
                    ui.label(RichText::new("Skip songs already converted").color(p.ink));
                    ui.add_space(14.0);
                    if !self.conv.is_empty() {
                        let est = convert::estimate(&self.conv, &self.s.conv_format, self.conv_kbps());
                        let (color, t) = if est <= convert::CD_BYTES {
                            (p.ok, format!("About {} · fits a 700 MB CD", mb(est)))
                        } else {
                            (p.warn, format!("About {} · too big for one 700 MB CD", mb(est)))
                        };
                        pill(ui, &t, color);
                        let secs: f64 = self.conv.iter().map(|i| i.secs).sum();
                        if secs > 80.0 * 60.0 {
                            pill(ui, "Over 80 min: needs a data (MP3) CD, not an audio CD", p.ink2)
                                .on_hover_text("An audio CD that any CD player plays holds 80 minutes, whatever the format.");
                        }
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let out = self.conv_out();
                        let name = out.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                        if ui
                            .button(format!("📁  {name}"))
                            .on_hover_text(format!("Saving to {}. Click to change.", out.display()))
                            .clicked()
                        {
                            if let Some(d) = rfd::FileDialog::new().set_directory(&self.s.outdir).pick_folder() {
                                self.s.conv_outdir = d.to_string_lossy().into_owned();
                            }
                        }
                        ui.label(RichText::new("Save to").size(13.0).color(p.ink2));
                    });
                });
            });
        });
        if fit {
            self.conv_fit_cd();
        }
    }

    fn conv_banner_ui(&mut self, ui: &mut Ui) {
        let Some(b) = &self.conv_banner else { return };
        let p = palette(ui);
        let color = if b.ok { p.ok } else { p.warn };
        let (mut close, mut open) = (false, false);
        egui::Frame::new()
            .fill(color.gamma_multiply(0.12))
            .stroke(egui::Stroke::new(1.0_f32, color.gamma_multiply(0.45)))
            .corner_radius(egui::CornerRadius::same(8))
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
                            .add(egui::Button::new("✖").frame(false))
                            .on_hover_text("Dismiss")
                            .clicked()
                        {
                            close = true;
                        }
                        if self.conv.iter().any(|i| matches!(i.state, State::Done(_)))
                            && ui.button("📁  Open folder").clicked()
                        {
                            open = true;
                        }
                    });
                });
            });
        if open {
            reveal(&self.conv_out().to_string_lossy());
        }
        if close {
            self.conv_banner = None;
        }
    }

    fn conv_list(&mut self, ui: &mut Ui) {
        let p = palette(ui);
        if self.conv.is_empty() {
            return;
        }
        let mut remove = None;
        let busy = self.conv_busy();
        card(p)
            .inner_margin(Margin::symmetric(6, 6))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        for (i, it) in self.conv.iter().enumerate() {
                            let (color, state, tip) = match &it.state {
                                State::Waiting => (p.ink3, "Waiting".to_string(), None),
                                State::Working => (p.accent, "Converting…".to_string(), None),
                                State::Done(b) => (p.ok, format!("Done · {}", mb(*b)), None),
                                State::Skipped => (p.ink2, "Already there".to_string(), None),
                                State::Failed(e) => {
                                    (p.danger, "Failed".to_string(), Some(e.clone()))
                                }
                            };
                            let r = ui
                                .horizontal(|ui| {
                                    ui.set_min_height(30.0);
                                    ui.add_space(8.0);
                                    dot(ui, color);
                                    ui.add_space(4.0);
                                    let name = it.rel.to_string_lossy();
                                    let w = (ui.available_width() - 300.0).max(80.0);
                                    let g = clipped(
                                        ui,
                                        &name,
                                        egui::FontId::proportional(14.0),
                                        p.ink,
                                        w,
                                    );
                                    let (rect, _) = ui.allocate_exact_size(
                                        egui::vec2(w, 20.0),
                                        egui::Sense::hover(),
                                    );
                                    ui.painter().galley(
                                        rect.left_center() - egui::vec2(0.0, g.size().y / 2.0),
                                        g,
                                        p.ink,
                                    );
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        ui.add_space(6.0);
                                        if !busy
                                            && ui
                                                .add(
                                                    egui::Button::new(
                                                        RichText::new("✖").color(p.ink3),
                                                    )
                                                    .frame(false),
                                                )
                                                .on_hover_text("Remove from the list")
                                                .clicked()
                                        {
                                            remove = Some(i);
                                        }
                                        ui.add_sized(
                                            [130.0, 20.0],
                                            egui::Label::new(
                                                RichText::new(state).size(13.0).color(color),
                                            ),
                                        );
                                        ui.add_sized(
                                            [90.0, 20.0],
                                            egui::Label::new(
                                                RichText::new(hms(it.secs))
                                                    .size(13.0)
                                                    .color(p.ink2),
                                            ),
                                        );
                                    });
                                })
                                .response;
                            if let Some(t) = tip {
                                r.on_hover_text(t);
                            }
                        }
                    });
            });
        if let Some(i) = remove {
            self.conv.remove(i);
        }
    }
}

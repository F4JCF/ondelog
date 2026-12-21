//! Fenêtre « RTTY et PSK31 » : réception en continu avec chute d'eau d'accord, macros, émission, notation au carnet.
use super::{theme, App};
use crate::modem::{self, Psk31Rx, RttyRx};
use eframe::egui::{self, text::LayoutJob, Color32, FontId, RichText, TextFormat};
use rustfft::{num_complex::Complex32, FftPlanner};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub const F_LO: f32 = 200.0;
pub const F_HI: f32 = 3000.0;
const COLS: usize = 560;
const ROWS: usize = 70;

pub const DEFAULT_MACROS: &[(&str, &str)] = &[
    ("CQ", "CQ CQ CQ DE {MYCALL} {MYCALL} {MYCALL} PSE K"),
    ("Réponse", "{CALL} DE {MYCALL} {MYCALL} K"),
    ("Report", "{CALL} DE {MYCALL} TNX FOR CALL UR RST {RST} {RST} NAME {OP} QTH {MYQTH} LOC {MYGRID} HW? {CALL} DE {MYCALL} K"),
    ("BTU", "{CALL} DE {MYCALL} TNX {NAME} FB UR RST {RST} BTU {CALL} DE {MYCALL} K"),
    ("73", "{CALL} DE {MYCALL} TNX FOR QSO {NAME} 73 ES GL {CALL} DE {MYCALL} SK"),
];

#[derive(Clone, Copy, PartialEq, Default)]
pub enum Mode {
    #[default]
    Psk31,
    Rtty,
}

#[derive(Default)]
pub struct State {
    pub mode: Mode,
    pub freq: f32,
    pub set_freq: Option<f32>,
    pub afc: bool,
    pub reverse: bool,
    pub squelch: f32,
    /// texte reçu et émis : (émis ?, texte)
    pub text: Vec<(bool, String)>,
    pub quality: f32,
    pub transmitting: bool,
    pub msg: String,
    pub rows: VecDeque<Vec<f32>>,
    pub gen: u64,
    pub last_audio: f64,
}

impl State {
    fn push(&mut self, tx: bool, s: &str) {
        if s.is_empty() {
            return;
        }
        match self.text.last_mut() {
            Some((t, txt)) if *t == tx => txt.push_str(s),
            _ => self.text.push((tx, s.to_string())),
        }
        // on garde les 20 000 derniers caractères
        let total: usize = self.text.iter().map(|(_, t)| t.len()).sum();
        if total > 20_000 && self.text.len() > 1 {
            self.text.remove(0);
        }
    }
}

pub struct Engine {
    pub st: Arc<Mutex<State>>,
    run: Arc<AtomicBool>,
    stop_tx: Arc<AtomicBool>,
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.run.store(false, Ordering::SeqCst);
        self.stop_tx.store(true, Ordering::SeqCst);
    }
}

impl Engine {
    pub fn start(mode: Mode, freq: f32) -> Engine {
        let freq = if (F_LO..=F_HI).contains(&freq) { freq } else { 1000.0 };
        let st = Arc::new(Mutex::new(State { mode, freq, afc: true, squelch: 0.3, ..Default::default() }));
        let run = Arc::new(AtomicBool::new(true));
        let (st2, run2) = (st.clone(), run.clone());
        std::thread::spawn(move || {
            let rx = crate::audio::subscribe();
            let mut psk = Psk31Rx::default();
            let mut rtty = RttyRx::default();
            psk.set_freq(freq);
            rtty.set_freq(freq);
            let mut cur = (mode, freq, false);
            // chute d'eau d'accord
            let mut acc: Vec<f32> = Vec::new();
            let mut planner = FftPlanner::<f32>::new();
            let mut fft_n = 0usize;
            let mut fft = planner.plan_fft_forward(1024);
            let mut floor = 0f32;
            while run2.load(Ordering::SeqCst) {
                let Ok((b, sr)) = rx.recv_timeout(Duration::from_millis(500)) else { continue };
                let (mode, req, rev, afc, sq, tx) = {
                    let mut g = st2.lock().unwrap();
                    g.last_audio = crate::txaudio::now_secs();
                    (g.mode, g.set_freq.take(), g.reverse, g.afc, g.squelch, g.transmitting)
                };
                if mode != cur.0 || rev != cur.2 || req.is_some() {
                    let f = req.unwrap_or(cur.1);
                    psk.set_freq(f);
                    rtty.reverse = rev;
                    rtty.set_freq(f);
                    cur = (mode, f, rev);
                }
                psk.afc = afc;
                psk.squelch = sq;
                rtty.squelch = sq;
                let (text, q, f) = if tx {
                    (String::new(), 0.0, cur.1)
                } else {
                    match mode {
                        Mode::Psk31 => {
                            let t = psk.feed(&b, sr);
                            (t, psk.quality.max(0.0), psk.freq)
                        }
                        Mode::Rtty => {
                            let t = rtty.feed(&b, sr);
                            (t, rtty.qual(), rtty.freq)
                        }
                    }
                };
                cur.1 = f;
                // spectre pour l'accord, toutes les ~100 ms
                let n = ((sr as f32 / 6.0) as usize).next_power_of_two();
                if n != fft_n {
                    fft_n = n;
                    fft = planner.plan_fft_forward(n);
                    acc.clear();
                }
                acc.extend(b.iter());
                let mut row = None;
                if acc.len() >= n {
                    let mut buf: Vec<Complex32> = acc[acc.len() - n..]
                        .iter()
                        .enumerate()
                        .map(|(i, v)| Complex32::new(v * (0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / n as f32).cos()), 0.0))
                        .collect();
                    acc.clear();
                    fft.process(&mut buf);
                    let binw = sr as f32 / n as f32;
                    let mut r: Vec<f32> = (0..COLS)
                        .map(|c| {
                            let fa = F_LO + (F_HI - F_LO) * c as f32 / COLS as f32;
                            let fb = F_LO + (F_HI - F_LO) * (c + 1) as f32 / COLS as f32;
                            let (ia, ib) = ((fa / binw) as usize, ((fb / binw) as usize).max((fa / binw) as usize + 1));
                            let p = (ia..ib).map(|i| buf.get(i).map(|c| c.norm_sqr()).unwrap_or(0.0)).fold(0.0, f32::max);
                            10.0 * (p + 1e-12).log10()
                        })
                        .collect();
                    let mut sorted = r.clone();
                    sorted.sort_by(|a, b| a.total_cmp(b));
                    let med = sorted[sorted.len() / 2];
                    floor = if floor == 0.0 { med } else { 0.9 * floor + 0.1 * med };
                    r.iter_mut().for_each(|v| *v = ((*v - floor + 3.0) / 35.0).clamp(0.0, 1.0));
                    row = Some(r);
                }
                let mut g = st2.lock().unwrap();
                g.push(false, &text);
                g.quality = q;
                if g.set_freq.is_none() {
                    g.freq = f;
                }
                if let Some(r) = row {
                    g.rows.push_front(r);
                    g.rows.truncate(ROWS);
                    g.gen += 1;
                }
            }
        });
        Engine { st, run, stop_tx: Arc::new(AtomicBool::new(false)) }
    }

    pub fn send(&self, sh: Arc<crate::shared::Shared>, text: String, dev: String, level: f32) {
        let (mode, f, rev) = {
            let g = self.st.lock().unwrap();
            if g.transmitting {
                return;
            }
            (g.mode, g.freq, g.reverse)
        };
        let st = self.st.clone();
        let stop = self.stop_tx.clone();
        stop.store(false, Ordering::SeqCst);
        std::thread::spawn(move || {
            let rate = match crate::txaudio::output_rate(&dev) {
                Ok(r) => r,
                Err(e) => {
                    st.lock().unwrap().msg = e;
                    return;
                }
            };
            let wave = match mode {
                Mode::Psk31 => modem::psk31_modulate(&text, f, rate, 0.9),
                Mode::Rtty => modem::rtty_modulate(&text, f, rate, 45.45, 170.0, 0.9, rev),
            };
            {
                let mut g = st.lock().unwrap();
                g.transmitting = true;
                g.msg.clear();
                let t = if mode == Mode::Rtty { text.to_uppercase() } else { text.clone() };
                g.push(true, &format!("\n{t}\n"));
            }
            if let Err(e) = crate::txaudio::play(&sh, wave, &dev, level, &stop, None) {
                st.lock().unwrap().msg = e;
            }
            st.lock().unwrap().transmitting = false;
            sh.ctx.request_repaint();
        });
    }

    pub fn stop(&self) {
        self.stop_tx.store(true, Ordering::SeqCst);
    }
}

#[derive(Default)]
pub struct KbdUi {
    pub open: bool,
    pub engine: Option<Engine>,
    pub tx_text: String,
    pub tex: Option<egui::TextureHandle>,
    pub tex_gen: u64,
    pub outs: Vec<String>,
    /// macro en cours de modification : (numéro, nom, texte)
    pub edit_macro: Option<(usize, String, String)>,
}

impl App {
    pub(crate) fn kbd_expand(&self, text: &str) -> String {
        let c = self.cw_ctx();
        let prof = self.active_profile().cloned().unwrap_or_default();
        let op = self.active_op().cloned();
        let grid = op.as_ref().map(|o| o.my_gridsquare.clone()).filter(|g| !g.is_empty()).unwrap_or(prof.my_gridsquare.clone());
        let rst = if self.form.q.rst_sent.is_empty() || self.form.q.rst_sent == "599" { "599".to_string() } else { self.form.q.rst_sent.clone() };
        crate::cw::expand(text, &crate::cw::MacroCtx { rst, ..c })
            .replace("{MYGRID}", &grid.to_uppercase())
            .replace("{MYQTH}", &prof.my_city.to_uppercase())
    }

    fn kbd_log(&mut self, mode: Mode) {
        if self.form.q.call.trim().is_empty() {
            self.toast("Indiquez d'abord l'indicatif du correspondant");
            return;
        }
        let freq = self.shared.status.lock().unwrap().rig.as_ref().map(|r| r.freq);
        let f = &mut self.form;
        match mode {
            Mode::Psk31 => {
                f.q.mode = "PSK".into();
                f.q.extra.insert("SUBMODE".into(), "PSK31".into());
            }
            Mode::Rtty => {
                f.q.mode = "RTTY".into();
                f.q.extra.remove("SUBMODE");
            }
        }
        // un report FT8 en dB (-10, +05) n'a pas de sens ici : RST 599 par défaut
        let fix = |r: &mut String| {
            if r.trim().is_empty() || r.starts_with('-') || r.starts_with('+') {
                *r = "599".into();
            }
        };
        fix(&mut f.q.rst_sent);
        fix(&mut f.q.rst_rcvd);
        if let Some(fr) = freq {
            f.freq = format!("{fr:.6}");
            f.q.band = crate::bands::band_for(fr).unwrap_or("").to_string();
        }
        self.save_form();
    }

    pub(crate) fn kbd_window(&mut self, ctx: &egui::Context) {
        if !self.kbd.open {
            self.kbd.engine = None;
            return;
        }
        let s = self.shared.settings();
        if self.kbd.engine.is_none() {
            for r in [&mut self.form.q.rst_sent, &mut self.form.q.rst_rcvd] {
                if r.starts_with('-') || r.starts_with('+') {
                    *r = "599".into();
                }
            }
            let mode = if s.kbd_mode == "rtty" { Mode::Rtty } else { Mode::Psk31 };
            self.kbd.engine = Some(Engine::start(mode, s.kbd_freq));
        }
        ctx.request_repaint_after(Duration::from_millis(100));
        let st = self.kbd.engine.as_ref().unwrap().st.clone();
        // texture de la chute d'eau
        {
            let g = st.lock().unwrap();
            if g.gen != self.kbd.tex_gen {
                self.kbd.tex_gen = g.gen;
                let mut img = egui::ColorImage::new([COLS, ROWS], Color32::from_rgb(8, 12, 28));
                for (y, r) in g.rows.iter().enumerate() {
                    for (x, v) in r.iter().enumerate() {
                        img.pixels[y * COLS + x] = crate::audio::colorize(*v);
                    }
                }
                match &mut self.kbd.tex {
                    Some(t) => t.set(img, egui::TextureOptions::LINEAR),
                    None => self.kbd.tex = Some(ctx.load_texture("kbdwf", img, egui::TextureOptions::LINEAR)),
                }
            }
        }
        let rig_hz = self.shared.status.lock().unwrap().rig.as_ref().map(|r| r.freq);
        let mut open = true;
        let mut send: Option<String> = None;
        let mut stop = false;
        let mut log = false;
        let mut new_settings: Option<crate::settings::Settings> = None;
        let mut set_call: Option<String> = None;
        let macros = if s.kbd_macros.is_empty() {
            DEFAULT_MACROS.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect::<Vec<_>>()
        } else {
            s.kbd_macros.clone()
        };
        let previews: Vec<String> = macros.iter().map(|(_, t)| self.kbd_expand(t)).collect();
        let mut switch: Option<crate::dig_ui::DigTab> = None;
        egui::Window::new(crate::i18n::tr("📶 Modes numériques — RTTY / PSK31")).id(egui::Id::new(crate::dig_ui::WIN_ID)).open(&mut open).default_size([860.0, 700.0]).resizable(true).default_rect(crate::theme::full_rect()).show(ctx, |ui| {
            ui.set_min_height(crate::theme::full_rect().height() - 70.0);
            ui.set_min_width(700.0);
            switch = crate::dig_ui::digi_tabs(ui, crate::dig_ui::DigTab::Kbd);
            let mut g = st.lock().unwrap();
            ui.horizontal(|ui| {
                let mut m = g.mode;
                egui::ComboBox::from_id_salt("kmode").width(150.0).selected_text(crate::i18n::tr(if m == Mode::Psk31 { "PSK31" } else { "RTTY 45 bauds, 170 Hz" })).show_ui(ui, |ui| {
                    ui.selectable_value(&mut m, Mode::Psk31, crate::i18n::tr("PSK31"));
                    ui.selectable_value(&mut m, Mode::Rtty, crate::i18n::tr("RTTY 45 bauds, 170 Hz"));
                });
                if m != g.mode {
                    g.mode = m;
                    g.set_freq = Some(g.freq);
                    let mut ns = s.clone();
                    ns.kbd_mode = if m == Mode::Rtty { "rtty".into() } else { "psk31".into() };
                    new_settings = Some(ns);
                }
                ui.label(crate::i18n::tr("Audio"));
                let mut f = g.freq.round() as i32;
                if ui.add(egui::DragValue::new(&mut f).range(F_LO as i32..=F_HI as i32).suffix(" Hz")).changed() {
                    g.freq = f as f32;
                    g.set_freq = Some(f as f32);
                }
                if let Some(r) = rig_hz {
                    ui.label(RichText::new(crate::i18n::tr(format!("= {:.3} kHz", r * 1000.0 + g.freq as f64 / 1000.0))).color(theme::MUTED()))
                        .on_hover_text(crate::i18n::tr("Fréquence réelle du signal (poste en USB)"));
                }
                if g.mode == Mode::Psk31 {
                    ui.checkbox(&mut g.afc, crate::i18n::tr("AFC")).on_hover_text(crate::i18n::tr("Suit une petite dérive du signal"));
                } else if ui.checkbox(&mut g.reverse, crate::i18n::tr("Inverser")).on_hover_text(crate::i18n::tr("Échange les tonalités mark et space (poste en LSB)")).changed() {
                    g.set_freq = Some(g.freq);
                }
                ui.label(crate::i18n::tr("Squelch"));
                ui.add(egui::Slider::new(&mut g.squelch, 0.0..=0.9).show_value(false)).on_hover_text(crate::i18n::tr("Qualité minimale du signal pour afficher le texte"));
                let q = g.quality.clamp(0.0, 1.0);
                ui.add(egui::ProgressBar::new(q).desired_width(70.0).desired_height(8.0).fill(if q > g.squelch { theme::GREEN() } else { theme::AMBER() }))
                    .on_hover_text(crate::i18n::tr("Qualité du signal reçu"));
            });
            // chute d'eau d'accord : clic = fréquence
            if let Some(t) = &self.kbd.tex {
                let w = ui.available_width();
                let resp = ui.add(egui::Image::new(t).maintain_aspect_ratio(false).fit_to_exact_size(egui::vec2(w, 90.0)).sense(egui::Sense::click()));
                let r = resp.rect;
                let x_of = |f: f32| r.left() + (f - F_LO) / (F_HI - F_LO) * r.width();
                let p = ui.painter_at(r);
                let fx = x_of(g.freq);
                let half = if g.mode == Mode::Psk31 { 16.0 } else { 85.0 + 20.0 };
                p.rect_stroke(
                    egui::Rect::from_x_y_ranges(x_of(g.freq - half)..=x_of(g.freq + half), r.top()..=r.bottom()),
                    0.0,
                    egui::Stroke::new(1.0_f32, theme::ORANGE()),
                    egui::StrokeKind::Inside,
                );
                p.line_segment([egui::pos2(fx, r.top()), egui::pos2(fx, r.bottom())], egui::Stroke::new(1.0_f32, theme::ORANGE()));
                for k in (500..=2500).step_by(500) {
                    let x = x_of(k as f32);
                    p.text(egui::pos2(x, r.bottom() - 2.0), egui::Align2::CENTER_BOTTOM, format!("{k}"), FontId::monospace(10.0), Color32::from_gray(200));
                }
                if resp.clicked() {
                    if let Some(pos) = resp.interact_pointer_pos() {
                        let f = F_LO + (pos.x - r.left()) / r.width() * (F_HI - F_LO);
                        g.freq = f.round();
                        g.set_freq = Some(f.round());
                    }
                }
                resp.on_hover_text(crate::i18n::tr("Cliquez sur un signal pour l'écouter"));
            }
            // texte reçu
            let h = (ui.available_height() - 170.0).max(160.0);
            egui::Frame::new().fill(Color32::from_rgb(6, 14, 34)).corner_radius(4.0).inner_margin(6.0).show(ui, |ui| {
                ui.set_min_height(h);
                egui::ScrollArea::vertical().max_height(h).stick_to_bottom(true).auto_shrink([false, false]).show(ui, |ui| {
                    let mut job = LayoutJob::default();
                    job.wrap.max_width = ui.available_width();
                    for (tx, t) in &g.text {
                        let color = if *tx { theme::RED() } else { theme::TEXT() };
                        job.append(t, 0.0, TextFormat { font_id: FontId::monospace(13.0), color, ..Default::default() });
                    }
                    if g.text.is_empty() {
                        job.append(
                            "Le texte reçu s'affiche ici. Cliquez sur un signal dans la chute d'eau pour l'accorder.",
                            0.0,
                            TextFormat { font_id: FontId::proportional(13.0), color: theme::MUTED(), ..Default::default() },
                        );
                    }
                    ui.label(job);
                });
            });
            // indicatifs repérés dans le texte reçu
            let plain: String = g.text.iter().filter(|(tx, _)| !tx).map(|(_, t)| t.as_str()).collect();
            let mycall = self.cw_ctx().mycall;
            let mut calls: Vec<String> = Vec::new();
            for w in plain.split(|c: char| !c.is_ascii_alphanumeric() && c != '/').rev() {
                let w = w.to_uppercase();
                if crate::cw::looks_like_call(&w) && !calls.contains(&w) && w != mycall && w != mycall.split('/').next().unwrap_or("") {
                    calls.push(w);
                }
                if calls.len() >= 6 {
                    break;
                }
            }
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(crate::i18n::tr("Indicatifs vus :")).color(theme::MUTED()));
                for c in &calls {
                    if ui.small_button(crate::i18n::tr(c)).on_hover_text(crate::i18n::tr("Place cet indicatif dans la saisie")).clicked() {
                        set_call = Some(c.clone());
                    }
                }
                if ui.small_button(crate::i18n::tr("Effacer le texte")).clicked() {
                    g.text.clear();
                }
            });
            drop(g);
            // correspondant (champs de la saisie)
            ui.horizontal(|ui| {
                ui.label(crate::i18n::tr("Corresp."));
                ui.add(egui::TextEdit::singleline(&mut self.form.q.call).desired_width(90.0));
                ui.label(crate::i18n::tr("Prénom"));
                ui.add(egui::TextEdit::singleline(&mut self.form.q.name).desired_width(90.0));
                ui.label(crate::i18n::tr("RST env./reçu"));
                ui.add(egui::TextEdit::singleline(&mut self.form.q.rst_sent).desired_width(40.0));
                ui.add(egui::TextEdit::singleline(&mut self.form.q.rst_rcvd).desired_width(40.0));
                if ui.button(crate::i18n::tr("Noter au carnet")).clicked() {
                    log = true;
                }
            });
            // macros
            ui.horizontal_wrapped(|ui| {
                for (i, (label, _)) in macros.iter().enumerate() {
                    let r = ui.button(crate::i18n::tr(format!("F{} {label}", i + 1))).on_hover_text(crate::i18n::tr(format!("{}\n(clic droit : modifier)", previews[i])));
                    if r.clicked() {
                        send = Some(previews[i].clone());
                    }
                    if r.secondary_clicked() {
                        self.kbd.edit_macro = Some((i, macros[i].0.clone(), macros[i].1.clone()));
                    }
                }
            });
            for (i, p) in previews.iter().enumerate().take(12) {
                let key = [egui::Key::F1, egui::Key::F2, egui::Key::F3, egui::Key::F4, egui::Key::F5, egui::Key::F6, egui::Key::F7, egui::Key::F8][i.min(7)];
                if i < 8 && ui.input(|inp| inp.key_pressed(key)) {
                    send = Some(p.clone());
                }
            }
            // texte libre
            ui.horizontal(|ui| {
                let r = ui.add(egui::TextEdit::singleline(&mut self.kbd.tx_text).desired_width(ui.available_width() - 140.0).hint_text(crate::i18n::tr("Texte à émettre puis Entrée")));
                if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && !self.kbd.tx_text.trim().is_empty() {
                    send = Some(self.kbd_expand(self.kbd.tx_text.trim()));
                    self.kbd.tx_text.clear();
                    r.request_focus();
                }
                if ui.button(crate::i18n::tr("Émettre")).clicked() && !self.kbd.tx_text.trim().is_empty() {
                    send = Some(self.kbd_expand(self.kbd.tx_text.trim()));
                    self.kbd.tx_text.clear();
                }
                if ui.button(crate::i18n::tr("Stop")).clicked() {
                    stop = true;
                }
            });
            let g = st.lock().unwrap();
            ui.horizontal(|ui| {
                ui.label(crate::i18n::tr("Sortie audio"));
                let mut out = s.dig_out.clone();
                egui::ComboBox::from_id_salt("kout").width(220.0).selected_text(crate::i18n::tr(if out.is_empty() { "sortie par défaut" } else { out.as_str() })).show_ui(ui, |ui| {
                    ui.selectable_value(&mut out, String::new(), crate::i18n::tr("sortie par défaut"));
                    for o in &self.kbd.outs {
                        ui.selectable_value(&mut out, o.clone(), crate::i18n::tr(o));
                    }
                });
                ui.label(crate::i18n::tr("Niveau"));
                let mut lvl = s.dig_level;
                ui.add(egui::Slider::new(&mut lvl, 0.0..=1.0).show_value(false));
                if out != s.dig_out || (lvl - s.dig_level).abs() > 1e-4 {
                    let mut ns = new_settings.clone().unwrap_or(s.clone());
                    ns.dig_out = out;
                    ns.dig_level = lvl;
                    new_settings = Some(ns);
                }
                let silent = crate::txaudio::now_secs() - g.last_audio > 2.0;
                if g.transmitting {
                    ui.label(RichText::new(crate::i18n::tr("● émission")).color(theme::RED()));
                } else if silent {
                    ui.label(RichText::new(crate::i18n::tr("pas d'audio : activez la chute d'eau (Paramètres › Waterfall)")).color(theme::AMBER()));
                } else if !g.msg.is_empty() {
                    ui.label(RichText::new(crate::i18n::tr(&g.msg)).color(theme::AMBER()));
                } else {
                    ui.label(RichText::new(crate::i18n::tr("réception active")).color(theme::GREEN()));
                }
            });
        });
        if !open {
            self.kbd.open = false;
        }
        if let Some(t) = switch {
            self.digi_open(t);
            return;
        }
        if let Some(c) = set_call {
            self.form.q.call = c;
            self.form.focus_call = false;
        }
        let mode = st.lock().unwrap().mode;
        // fréquence retenue d'une fois sur l'autre
        let f = st.lock().unwrap().freq;
        if (f - s.kbd_freq).abs() > 5.0 && new_settings.is_none() {
            let mut ns = s.clone();
            ns.kbd_freq = f;
            new_settings = Some(ns);
        }
        if let Some(ns) = new_settings {
            ns.save();
            *self.shared.settings.write().unwrap() = ns;
        }
        let s = self.shared.settings();
        if send.is_some() {
            self.dig_ensure_data_mode();
        }
        if let Some(t) = send {
            if let Some(e) = &self.kbd.engine {
                e.send(self.shared.clone(), t, s.dig_out.clone(), s.dig_level);
            }
        }
        if stop {
            if let Some(e) = &self.kbd.engine {
                e.stop();
            }
        }
        if log {
            self.kbd_log(mode);
        }
        self.kbd_macro_editor(ctx, macros);
    }

    fn kbd_macro_editor(&mut self, ctx: &egui::Context, mut macros: Vec<(String, String)>) {
        let Some((i, mut name, mut text)) = self.kbd.edit_macro.take() else { return };
        if i >= macros.len() {
            return;
        }
        let mut open = true;
        let (mut save, mut reset) = (false, false);
        egui::Window::new(crate::i18n::tr("Modifier la macro")).collapsible(false).resizable(false).open(&mut open).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(crate::i18n::tr("Nom"));
                ui.text_edit_singleline(&mut name);
            });
            ui.add(egui::TextEdit::multiline(&mut text).desired_width(480.0).desired_rows(3));
            ui.label(RichText::new(crate::i18n::tr("{MYCALL} {CALL} {NAME} {RST} {OP} {NR} {MYGRID} {MYQTH}")).small().color(theme::MUTED()));
            ui.horizontal(|ui| {
                save = ui.button(crate::i18n::tr("Enregistrer")).clicked();
                reset = ui.button(crate::i18n::tr("Toutes les macros d'origine")).clicked();
            });
        });
        if save || reset {
            if reset {
                macros = DEFAULT_MACROS.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect();
            } else {
                macros[i] = (name, text);
            }
            let mut ns = self.shared.settings();
            ns.kbd_macros = macros;
            ns.save();
            *self.shared.settings.write().unwrap() = ns;
        } else if open {
            self.kbd.edit_macro = Some((i, name, text));
        }
    }
}

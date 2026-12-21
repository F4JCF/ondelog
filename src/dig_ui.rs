//! Fenêtre « Modes numériques » : FT8 et FT4 (liste des décodages, échange en cours, émission,
//! séquence automatique, notation au carnet).
use super::{draw_flag, dxcc, theme, App};
use crate::dig::{self, Log};
use eframe::egui::{self, RichText};
use egui_extras::{Column, TableBuilder};
use std::time::Duration;

#[derive(Default)]
pub struct DigUi {
    pub open: bool,
    pub dx: String,
    pub dx_grid: String,
    /// report que nous donnons (SNR du correspondant)
    pub rpt: i32,
    /// report reçu
    pub rcvd: String,
    pub msgs: [String; 6],
    pub sel: usize,
    pub custom: String,
    pub auto_seq: bool,
    pub recq: bool,
    pub autolog: bool,
    pub band: usize,
    pub logged: bool,
    pub tx_count: u32,
    pub last_tx: String,
    pub filter_me: bool,
    pub seen_seq: u64,
    /// contact établi avec le correspondant : la suite du QSO se fait seule (émission comprise)
    pub engaged: bool,
    /// tonalité d'accord en cours (réglage du niveau) : arrêt
    pub tune: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    /// fréquence audio écoutée (repère vert sur la chute d'eau)
    pub rx_hz: f32,
    /// chute d'eau : lignes de spectre (la plus récente en tête), texture, heure de la dernière ligne
    pub wf_rows: std::collections::VecDeque<Vec<f32>>,
    pub wf_tex: Option<egui::TextureHandle>,
    pub wf_last: f64,
    pub wf_floor: f32,
    /// entités DXCC déjà contactées (recalculées quand le carnet change)
    pub worked_dxcc: std::collections::HashSet<u32>,
    pub worked_n: usize,
}

fn my_base_of(my: &str) -> String {
    my.split('/').next().unwrap_or(my).to_string()
}

/// Onglets du panneau « Modes numériques » (une seule fenêtre, comme dans CAT Pilot)
#[derive(Clone, Copy, PartialEq)]
pub enum DigTab {
    Ft8,
    Kbd,
    Sstv,
}

pub const WIN_ID: &str = "digi_panel";
const WF_COLS: usize = 600;
const WF_ROWS: usize = 60;
const WF_LO: f32 = 100.0;
const WF_HI: f32 = 3200.0;

/// Barre d'onglets en tête de chaque mode ; renvoie l'onglet choisi
pub(crate) fn digi_tabs(ui: &mut egui::Ui, cur: DigTab) -> Option<DigTab> {
    let mut out = None;
    ui.horizontal(|ui| {
        for (t, l) in [(DigTab::Ft8, "FT8 / FT4"), (DigTab::Kbd, "RTTY / PSK31"), (DigTab::Sstv, "SSTV")] {
            if ui.selectable_label(t == cur, RichText::new(crate::i18n::tr(l)).strong()).clicked() && t != cur {
                out = Some(t);
            }
        }
    });
    ui.separator();
    out
}

/// Sortie audio du poste devinée (« USB Audio CODEC »)
pub fn guess_codec(outs: &[String]) -> Option<String> {
    outs.iter().find(|o| o.to_lowercase().contains("codec")).cloned()
}

impl App {
    /// Ouvre le panneau « Modes numériques » sur un onglet (les autres modes s'arrêtent)
    pub(crate) fn digi_open(&mut self, tab: DigTab) {
        self.dig.open = tab == DigTab::Ft8;
        self.kbd.open = tab == DigTab::Kbd;
        self.sstv.open = tab == DigTab::Sstv;
        let outs = crate::txaudio::output_devices();
        // première fois : la sortie audio USB du poste est choisie d'office
        let mut s = self.shared.settings();
        if s.dig_out.is_empty() {
            if let Some(c) = guess_codec(&outs) {
                s.dig_out = c;
                s.save();
                *self.shared.settings.write().unwrap() = s.clone();
            }
        }
        match tab {
            DigTab::Ft8 => {
                self.dig_outs = outs;
                let fr = self.shared.status.lock().unwrap().rig.as_ref().map(|r| r.freq);
                if let Some(b) = fr.and_then(crate::bands::band_for) {
                    let table = if s.dig_ft4 { dig::FT4_FREQS } else { dig::FT8_FREQS };
                    if let Some(i) = table.iter().position(|(n, _)| *n == b) {
                        self.dig.band = i;
                    }
                }
            }
            DigTab::Kbd => self.kbd.outs = outs,
            DigTab::Sstv => self.sstv.outs = outs,
        }
    }

    /// Avant d'émettre : poste en mode données (USB-D, ou FM-D en FM), comme CAT Pilot
    pub(crate) fn dig_ensure_data_mode(&self) {
        let mode = self.shared.status.lock().unwrap().rig.as_ref().map(|r| r.mode.to_uppercase());
        if let Some(m) = mode {
            if !(m.starts_with("PKT") || m.contains("DATA") || m.ends_with("-D")) {
                // C4FM (numérique Yaesu) n'est pas de la FM analogique : données en USB
                let want = if m.contains("FM") && !m.contains("C4FM") { "PKTFM" } else { "PKTUSB" };
                self.shared.rig_cmd(crate::cat::RigCmd::Mode(want.into()));
            }
        }
    }

    /// Nouvelle ligne de chute d'eau d'après l'audio reçu par le moteur FT8
    fn dig_wf_update(&mut self, ctx: &egui::Context) {
        let Some(e) = &self.dig_engine else { return };
        let (buf, sr, end) = {
            let g = e.st.lock().unwrap();
            if g.rx_rate == 0 || g.rx_end - self.dig.wf_last < 0.12 || g.transmitting {
                return;
            }
            let n = ((g.rx_rate as f32 / 6.0) as usize).next_power_of_two();
            if g.rx.len() < n {
                return;
            }
            (g.rx.range(g.rx.len() - n..).copied().collect::<Vec<f32>>(), g.rx_rate, g.rx_end)
        };
        self.dig.wf_last = end;
        let n = buf.len();
        let mut planner = rustfft::FftPlanner::<f32>::new();
        let fft = planner.plan_fft_forward(n);
        let mut c: Vec<rustfft::num_complex::Complex32> = buf
            .iter()
            .enumerate()
            .map(|(i, v)| rustfft::num_complex::Complex32::new(v * (0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / n as f32).cos()), 0.0))
            .collect();
        fft.process(&mut c);
        let binw = sr as f32 / n as f32;
        let mut r: Vec<f32> = (0..WF_COLS)
            .map(|k| {
                let fa = WF_LO + (WF_HI - WF_LO) * k as f32 / WF_COLS as f32;
                let fb = WF_LO + (WF_HI - WF_LO) * (k + 1) as f32 / WF_COLS as f32;
                let (ia, ib) = ((fa / binw) as usize, ((fb / binw) as usize).max((fa / binw) as usize + 1));
                let p = (ia..ib).map(|i| c.get(i).map(|x| x.norm_sqr()).unwrap_or(0.0)).fold(0.0, f32::max);
                10.0 * (p + 1e-12).log10()
            })
            .collect();
        let mut sorted = r.clone();
        sorted.sort_by(|a, b| a.total_cmp(b));
        let med = sorted[sorted.len() / 2];
        let fl = &mut self.dig.wf_floor;
        *fl = if *fl == 0.0 { med } else { 0.9 * *fl + 0.1 * med };
        let floor = *fl;
        r.iter_mut().for_each(|v| *v = ((*v - floor + 3.0) / 35.0).clamp(0.0, 1.0));
        self.dig.wf_rows.push_front(r);
        self.dig.wf_rows.truncate(WF_ROWS);
        let mut img = egui::ColorImage::new([WF_COLS, WF_ROWS], egui::Color32::from_rgb(8, 12, 28));
        for (y, row) in self.dig.wf_rows.iter().enumerate() {
            for (x, v) in row.iter().enumerate() {
                img.pixels[y * WF_COLS + x] = crate::audio::colorize(*v);
            }
        }
        match &mut self.dig.wf_tex {
            Some(t) => t.set(img, egui::TextureOptions::LINEAR),
            None => self.dig.wf_tex = Some(ctx.load_texture("digwf", img, egui::TextureOptions::LINEAR)),
        }
    }

    fn dig_my(&self) -> (String, String) {
        let prof = self.active_profile().cloned().unwrap_or_default();
        let op = self.active_op().cloned();
        let call = op.as_ref().map(|o| o.station_callsign.clone()).filter(|c| !c.is_empty()).unwrap_or(prof.station_callsign.clone());
        let grid = op.as_ref().map(|o| o.my_gridsquare.clone()).filter(|c| !c.is_empty()).unwrap_or(prof.my_gridsquare.clone());
        (call.trim().to_uppercase(), grid.trim().to_uppercase())
    }

    fn dig_refresh_msgs(&mut self) {
        let (my, grid) = self.dig_my();
        let dx = if self.dig.dx.is_empty() { "DX".to_string() } else { self.dig.dx.clone() };
        self.dig.msgs = dig::standard_msgs(&dx, &my, &grid, self.dig.rpt, false);
    }

    fn dig_set_tx(&mut self, idx: usize, enable: bool) {
        self.dig.sel = idx;
        self.dig_refresh_msgs();
        let msg = self.dig.msgs[idx].clone();
        if let Some(e) = &self.dig_engine {
            let mut g = e.st.lock().unwrap();
            g.tx_msg = msg;
            if enable {
                g.tx_enabled = true;
            }
        }
    }

    fn dig_log_qso(&mut self) {
        if self.dig.logged || self.dig.dx.is_empty() {
            return;
        }
        let ft4 = self.dig_engine.as_ref().map(|e| e.st.lock().unwrap().ft4).unwrap_or(false);
        let freq = self.shared.status.lock().unwrap().rig.as_ref().map(|r| r.freq);
        let f = &mut self.form;
        if f.editing {
            f.next();
        }
        f.q.call = self.dig.dx.clone();
        f.q.gridsquare = self.dig.dx_grid.clone();
        f.q.mode = if ft4 { "FT4" } else { "FT8" }.into();
        f.q.rst_sent = format!("{:+03}", self.dig.rpt);
        f.q.rst_rcvd = self.dig.rcvd.clone();
        if let Some(fr) = freq {
            f.freq = format!("{fr:.6}");
            f.q.band = crate::bands::band_for(fr).unwrap_or("").to_string();
        }
        self.dig.logged = true;
        self.save_form();
        if let Some(e) = &self.dig_engine {
            e.st.lock().unwrap().log.push(Log::Info(format!("QSO avec {} noté au carnet", self.dig.dx)));
        }
    }

    /// Traite les nouveaux décodages : échange en cours et séquence automatique
    fn dig_process(&mut self) {
        let Some(e) = &self.dig_engine else { return };
        let (fresh, txlog, seq, enabled, tx_odd) = {
            let mut g = e.st.lock().unwrap();
            let f = std::mem::take(&mut g.fresh);
            let last_tx = g.log.iter().rev().find_map(|l| if let Log::Tx(t) = l { Some(t.clone()) } else { None });
            (f, last_tx, g.tx_seq, g.tx_enabled, g.tx_odd)
        };
        let (my, _) = self.dig_my();
        let my_base = my.split('/').next().unwrap_or(&my).to_string();
        // une nouvelle émission vient de partir
        if let (Some(t), true) = (txlog, seq != self.dig.seen_seq) {
            self.dig.seen_seq = seq;
            if t == self.dig.last_tx {
                self.dig.tx_count += 1;
            } else {
                self.dig.tx_count = 1;
                self.dig.last_tx = t.clone();
            }
            // RR73 ou 73 émis : on relance le CQ ou on s'arrête
            if t.ends_with(" RR73") || t.ends_with(" 73") {
                if self.dig.recq {
                    self.dig.dx.clear();
                    self.dig.dx_grid.clear();
                    self.dig.logged = false;
                    self.dig.engaged = false;
                    self.dig_set_tx(5, false);
                } else if let Some(e) = &self.dig_engine {
                    e.st.lock().unwrap().tx_enabled = false;
                }
            }
        }
        for l in fresh {
            let (to, from, rest) = dig::parts(&l.d.text);
            if !from.is_empty() {
                crate::ft8::remember(&from);
            }
            let to_me = to == my || to == my_base;
            // pendant un échange, ce qui vient de notre propre créneau d'émission est ignoré
            if !to_me || (enabled && l.odd == tx_odd) {
                continue;
            }
            if let Some(e) = &self.dig_engine {
                e.st.lock().unwrap().log.push(Log::Rx(format!("{} {:+} {}", l.utc, l.d.snr, l.d.text)));
            }
            // quelqu'un répond à notre CQ : il devient le correspondant
            if self.dig.dx.is_empty() || (self.dig.dx != from && self.dig.sel == 5) || (!enabled && self.dig.dx != from && !self.dig.engaged) {
                self.dig.dx = from.clone();
                self.dig.dx_grid.clear();
                self.dig.rcvd.clear();
                self.dig.logged = false;
                self.dig.engaged = false;
            }
            if from != self.dig.dx {
                continue;
            }
            // il nous répond pendant que nous émettons vers lui (ou en CQ) : le contact est établi
            if enabled {
                self.dig.engaged = true;
            }
            self.dig.rpt = l.d.snr;
            if dig::is_grid(rest.trim()) {
                self.dig.dx_grid = rest.trim().to_string();
            }
            if let Some(r) = dig::report_of(rest.trim()) {
                self.dig.rcvd = format!("{r:+03}");
            }
            self.dig_refresh_msgs();
            if self.dig.auto_seq {
                let (next, done) = dig::next_step(&rest);
                if done && self.dig.autolog {
                    self.dig_log_qso();
                }
                match next {
                    Some(i) => {
                        // on répond sur le créneau opposé à celui du correspondant
                        if !enabled {
                            if let Some(e) = &self.dig_engine {
                                e.st.lock().unwrap().tx_odd = !l.odd;
                            }
                        }
                        // contact établi : la suite du QSO part toute seule (y compris s'il répète
                        // son R-report après notre RR73). Une station inconnue qui nous appelle,
                        // émission coupée, n'a sa réponse que préparée.
                        let go = self.dig.engaged;
                        if go && !enabled {
                            self.dig_ensure_data_mode();
                        }
                        self.dig_set_tx(i, go);
                    }
                    None => {
                        self.dig.engaged = false;
                        if self.dig.recq {
                            self.dig.dx.clear();
                            self.dig.logged = false;
                            self.dig_set_tx(5, false);
                        } else if let Some(e) = &self.dig_engine {
                            e.st.lock().unwrap().tx_enabled = false;
                        }
                    }
                }
            }
        }
        // garde-fou : le même message plus de 8 fois sans réponse
        if self.dig.tx_count >= 6 && self.dig.sel != 5 {
            if let Some(e) = &self.dig_engine {
                e.st.lock().unwrap().tx_enabled = false;
            }
            self.dig.tx_count = 0;
            self.toast("FT8 : pas de réponse après 6 envois, émission arrêtée");
        }
    }

    /// Répondre à une ligne (double-clic) : le correspondant devient l'émetteur de la ligne
    fn dig_answer(&mut self, l: &dig::Line) {
        let (to, from, rest) = dig::parts(&l.d.text);
        let (my, _) = self.dig_my();
        if from.is_empty() || from == my {
            return;
        }
        self.dig.dx = from.clone();
        self.dig.dx_grid = if dig::is_grid(rest.trim()) { rest.trim().to_string() } else { String::new() };
        self.dig.rpt = l.d.snr;
        self.dig.rcvd.clear();
        self.dig.logged = false;
        self.dig.tx_count = 0;
        self.dig.engaged = to == my || to == my_base_of(&my);
        if let Some(e) = &self.dig_engine {
            let mut g = e.st.lock().unwrap();
            g.tx_odd = !l.odd;
        }
        let my_base = my.split('/').next().unwrap_or(&my).to_string();
        let idx = if to == my || to == my_base { dig::next_step(&rest).0.unwrap_or(1) } else { 0 };
        self.dig.rx_hz = l.d.freq;
        self.dig_ensure_data_mode();
        self.dig_set_tx(idx, true);
        self.form.q.call = from;
        self.form.q.gridsquare = self.dig.dx_grid.clone();
        self.form.focus_call = false;
    }

    pub(crate) fn dig_window(&mut self, ctx: &egui::Context) {
        if !self.dig.open {
            if let Some(t) = self.dig.tune.take() {
                t.store(true, std::sync::atomic::Ordering::SeqCst);
            }
            if self.dig_engine.is_some() {
                self.dig_engine = None;
            }
            return;
        }
        let s = self.shared.settings();
        if self.dig_engine.is_none() {
            let e = dig::Engine::start(self.shared.clone(), s.dig_ft4);
            {
                let mut g = e.st.lock().unwrap();
                g.out_device = s.dig_out.clone();
                g.level = s.dig_level;
                g.tx_freq = s.dig_tx_hz;
            }
            self.dig_engine = Some(e);
            self.dig.auto_seq = true;
            self.dig.autolog = true;
            if self.dig.rpt == 0 {
                self.dig.rpt = -10;
            }
            self.dig_refresh_msgs();
        }
        dig::CLOCK_SYNC.store(s.dig_clock_sync, std::sync::atomic::Ordering::Relaxed);
        self.dig_process();
        if self.dig.rx_hz <= 0.0 {
            self.dig.rx_hz = s.dig_tx_hz;
        }
        self.dig_wf_update(ctx);
        // entités DXCC déjà contactées : un CQ d'un nouveau pays ressort en orange
        if self.dig.worked_n != self.qsos.len() {
            self.dig.worked_n = self.qsos.len();
            self.dig.worked_dxcc = self.qsos.iter().filter(|q| !q.deleted).filter_map(|q| dxcc::lookup(&q.call).map(|e| e.dxcc)).collect();
        }
        let worked_dxcc = self.dig.worked_dxcc.clone();
        ctx.request_repaint_after(Duration::from_millis(150));
        let flags = (self.flags.id(), self.flags.size_vec2());
        let (my, mygrid) = self.dig_my();
        let my_base = my.split('/').next().unwrap_or(&my).to_string();
        let worked: std::collections::HashSet<String> = self.qsos.iter().map(|q| q.call.clone()).collect();
        let engine = self.dig_engine.as_ref().unwrap();
        let st = engine.st.clone();
        let mut open = true;
        let mut answer: Option<dig::Line> = None;
        let mut settings_changed: Option<crate::settings::Settings> = None;
        let mut halt = false;
        let mut cq = false;
        let mut enable = false;
        let mut goto: Option<f64> = None;
        let mut switch: Option<DigTab> = None;
        let mut tune_click = false;
        let wf_tex = self.dig.wf_tex.clone();
        let mut rx_hz = self.dig.rx_hz;
        egui::Window::new(crate::i18n::tr("📶 Modes numériques — FT8 / FT4")).id(egui::Id::new(WIN_ID)).open(&mut open).default_size([860.0, 700.0]).resizable(true).default_rect(crate::theme::full_rect()).show(ctx, |ui| {
            ui.set_min_height(crate::theme::full_rect().height() - 70.0);
            ui.set_min_width(820.0);
            switch = digi_tabs(ui, DigTab::Ft8);
            let mut g = st.lock().unwrap();
            let ft4 = g.ft4;
            // ligne du haut : mode, bande, horloge des créneaux
            ui.horizontal(|ui| {
                let mut m4 = ft4;
                egui::ComboBox::from_id_salt("dmode").width(60.0).selected_text(crate::i18n::tr(if m4 { "FT4" } else { "FT8" })).show_ui(ui, |ui| {
                    ui.selectable_value(&mut m4, false, crate::i18n::tr("FT8"));
                    ui.selectable_value(&mut m4, true, crate::i18n::tr("FT4"));
                });
                if m4 != ft4 {
                    g.ft4 = m4;
                    g.tx_enabled = false;
                    let mut ns = s.clone();
                    ns.dig_ft4 = m4;
                    settings_changed = Some(ns);
                    self.dig.band = 0;
                }
                let table = if g.ft4 { dig::FT4_FREQS } else { dig::FT8_FREQS };
                if self.dig.band >= table.len() {
                    self.dig.band = 0;
                }
                let (b, f) = table[self.dig.band];
                egui::ComboBox::from_id_salt("dband").width(130.0).selected_text(crate::i18n::tr(format!("{b}  {:.1} kHz", f * 1000.0))).show_ui(ui, |ui| {
                    for (i, (b, f)) in table.iter().enumerate() {
                        ui.selectable_value(&mut self.dig.band, i, crate::i18n::tr(format!("{b}  {:.1} kHz", f * 1000.0)));
                    }
                });
                if ui.button(crate::i18n::tr("Aller")).on_hover_text(crate::i18n::tr("Place le poste sur cette fréquence en USB données")).clicked() {
                    goto = Some(table[self.dig.band].1);
                }
                let t = dig::now_secs();
                let (start, n) = dig::slot_of(t, g.ft4);
                let frac = ((t - start) / dig::period(g.ft4)) as f32;
                let utc = chrono::Utc::now().format("%H:%M:%S").to_string();
                let par = if n % 2 == 0 { "1er créneau" } else { "2e créneau" };
                let txt = if g.transmitting { format!("{utc} UTC · {par} · ÉMISSION") } else { format!("{utc} UTC · {par}") };
                ui.label(RichText::new(crate::i18n::tr(txt)).color(if g.transmitting { theme::RED() } else { theme::AMBER() }));
                ui.add(egui::ProgressBar::new(frac).desired_width(180.0).desired_height(8.0).fill(if g.transmitting { theme::RED() } else { theme::AMBER() }));
            });
            // décodages
            let lines: Vec<dig::Line> = if self.dig.filter_me {
                g.lines.iter().filter(|l| l.d.text.contains(&my_base) || (!self.dig.dx.is_empty() && l.d.text.contains(&self.dig.dx))).cloned().collect()
            } else {
                g.lines.iter().rev().take(400).rev().cloned().collect()
            };
            // chute d'eau : clic = fréquence écoutée (vert), Maj+clic ou clic droit = fréquence d'émission (rouge)
            if let Some(t) = &wf_tex {
                let w = ui.available_width();
                let resp = ui.add(egui::Image::new(t).maintain_aspect_ratio(false).fit_to_exact_size(egui::vec2(w, 70.0)).sense(egui::Sense::click()));
                let r = resp.rect;
                let x_of = |f: f32| r.left() + (f - WF_LO) / (WF_HI - WF_LO) * r.width();
                let p = ui.painter_at(r);
                for k in (500..=3000).step_by(500) {
                    p.text(egui::pos2(x_of(k as f32), r.bottom() - 2.0), egui::Align2::CENTER_BOTTOM, format!("{k}"), egui::FontId::monospace(10.0), egui::Color32::from_gray(200));
                }
                let bw = if g.ft4 { 83.0 } else { 50.0 };
                for (f, c, l) in [(rx_hz, theme::GREEN(), "RX"), (g.tx_freq, theme::RED(), "TX")] {
                    let rr = egui::Rect::from_x_y_ranges(x_of(f)..=x_of(f + bw), r.top()..=r.bottom());
                    p.rect_stroke(rr, 0.0, egui::Stroke::new(1.5_f32, c), egui::StrokeKind::Inside);
                    p.text(egui::pos2(rr.left() + 2.0, r.top() + if l == "RX" { 1.0 } else { 13.0 }), egui::Align2::LEFT_TOP, l, egui::FontId::monospace(10.0), c);
                }
                let hz_at = |pos: egui::Pos2| (WF_LO + (pos.x - r.left()) / r.width() * (WF_HI - WF_LO)).round().clamp(200.0, 3000.0);
                let shift = ui.input(|i| i.modifiers.shift);
                if resp.clicked() {
                    if let Some(pos) = resp.interact_pointer_pos() {
                        if shift {
                            g.tx_freq = hz_at(pos);
                        } else {
                            rx_hz = hz_at(pos);
                        }
                    }
                }
                if resp.secondary_clicked() {
                    if let Some(pos) = resp.interact_pointer_pos() {
                        g.tx_freq = hz_at(pos);
                    }
                }
                resp.on_hover_text(crate::i18n::tr("Clic : fréquence écoutée (RX). Maj+clic ou clic droit : fréquence d'émission (TX)."));
            } else {
                ui.label(RichText::new(crate::i18n::tr("La chute d'eau apparaît dès que l'audio du poste arrive (Paramètres › Waterfall).")).small().color(theme::MUTED()));
            }
            let h = (ui.available_height() - 250.0).max(180.0);
            ui.allocate_ui(egui::vec2(ui.available_width(), h), |ui| {
                ui.set_min_height(h);
                ui.style_mut().interaction.selectable_labels = false;
                TableBuilder::new(ui)
                    .striped(true)
                    .stick_to_bottom(true)
                    .max_scroll_height(h)
                    .min_scrolled_height(h)
                    .sense(egui::Sense::click())
                    .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
                    .column(Column::exact(62.0))
                    .column(Column::exact(34.0))
                    .column(Column::exact(34.0))
                    .column(Column::exact(44.0))
                    .column(Column::remainder().at_least(220.0))
                    .column(Column::initial(170.0).clip(true))
                    .column(Column::initial(70.0).clip(true))
                    .header(20.0, |mut hd| {
                        for t in ["UTC", "dB", "DT", "Hz", "Message", "Pays", "Distance"] {
                            hd.col(|ui| {
                                ui.label(RichText::new(crate::i18n::tr(t)).strong());
                            });
                        }
                    })
                    .body(|body| {
                        body.rows(20.0, lines.len(), |mut row| {
                            let l = &lines[row.index()];
                            let (to, from, rest) = dig::parts(&l.d.text);
                            let to_me = to == my || to == my_base;
                            // QSO terminé (noté au carnet) : ses lignes passent en gris
                            let fini = |c: &str| worked.contains(c) && (self.dig.dx != c || self.dig.logged);
                            let col = if (to_me && fini(&from)) || (from == my && fini(&to)) || (!to_me && to != "CQ" && fini(&from) && from == self.dig.dx) {
                                theme::MUTED()
                            } else if to_me {
                                theme::RED()
                            } else if !self.dig.dx.is_empty() && from == self.dig.dx {
                                theme::AMBER()
                            } else if to == "CQ" {
                                if worked.contains(&from) {
                                    theme::MUTED()
                                } else if dxcc::lookup(&from).map(|e| !worked_dxcc.contains(&e.dxcc)).unwrap_or(false) {
                                    theme::ORANGE()
                                } else {
                                    theme::GREEN()
                                }
                            } else {
                                theme::TEXT()
                            };
                            row.col(|ui| {
                                ui.label(RichText::new(crate::i18n::tr(format!("{}:{}:{}", &l.utc[0..2], &l.utc[2..4], &l.utc[4..6]))).monospace().size(12.0));
                            });
                            row.col(|ui| {
                                ui.label(RichText::new(crate::i18n::tr(format!("{:+}", l.d.snr))).monospace().size(12.0));
                            });
                            row.col(|ui| {
                                ui.label(RichText::new(crate::i18n::tr(format!("{:.1}", (l.d.dt * 10.0).round() / 10.0 + 0.0))).monospace().size(12.0));
                            });
                            row.col(|ui| {
                                ui.label(RichText::new(crate::i18n::tr(format!("{:.0}", l.d.freq))).monospace().size(12.0));
                            });
                            row.col(|ui| {
                                ui.label(RichText::new(crate::i18n::tr(&l.d.text)).monospace().color(col));
                            });
                            row.col(|ui| {
                                if let Some(e) = dxcc::lookup(&from) {
                                    draw_flag(ui, flags, e.flag, 12.0);
                                    ui.label(RichText::new(crate::i18n::tr(&e.name)).size(12.0).color(theme::MUTED()));
                                }
                            });
                            row.col(|ui| {
                                if dig::is_grid(rest.trim()) {
                                    if let Some(km) = dig::distance_km(&mygrid, rest.trim()) {
                                        ui.label(RichText::new(crate::i18n::tr(format!("{km:.0} km"))).size(12.0).color(theme::MUTED()));
                                    }
                                }
                            });
                            let r = row.response();
                            if r.double_clicked() {
                                answer = Some(l.clone());
                            }
                        });
                    });
            });
            // échanges
            egui::Frame::new().fill(theme::PANEL()).corner_radius(4.0).inner_margin(6.0).show(ui, |ui| {
                ui.set_min_height(70.0);
                ui.set_width(ui.available_width());
                egui::ScrollArea::vertical().id_salt("dlog").max_height(70.0).stick_to_bottom(true).auto_shrink([false, false]).show(ui, |ui| {
                    if g.log.is_empty() {
                        ui.label(RichText::new(crate::i18n::tr("Vos échanges (émis et reçus) s'affichent ici. Double-clic sur une ligne : répondre à cette station.")).color(theme::MUTED()));
                    }
                    let n = g.log.len();
                    for l in &g.log[n.saturating_sub(60)..] {
                        match l {
                            Log::Rx(t) => ui.label(RichText::new(crate::i18n::tr(format!("◀ {t}"))).monospace().color(theme::TEXT())),
                            Log::Tx(t) => ui.label(RichText::new(crate::i18n::tr(format!("▶ {t}"))).monospace().color(theme::RED())),
                            Log::Info(t) => ui.label(RichText::new(crate::i18n::tr(t)).small().color(theme::MUTED())),
                        };
                    }
                });
            });
            // correspondant et émission
            ui.horizontal(|ui| {
                ui.label(crate::i18n::tr("Corresp."));
                let r1 = ui.add(egui::TextEdit::singleline(&mut self.dig.dx).desired_width(100.0));
                ui.label(crate::i18n::tr("Loc."));
                ui.add(egui::TextEdit::singleline(&mut self.dig.dx_grid).desired_width(60.0));
                ui.label(crate::i18n::tr("Report"));
                let r2 = ui.add(egui::DragValue::new(&mut self.dig.rpt).range(-30..=30));
                if r1.changed() || r2.changed() {
                    self.dig.dx = self.dig.dx.to_uppercase();
                    self.dig_refresh_msgs();
                }
                ui.label(crate::i18n::tr("TX"));
                let mut f = g.tx_freq;
                if ui.add(egui::DragValue::new(&mut f).range(200.0..=3000.0).speed(5.0).suffix(" Hz")).changed() {
                    g.tx_freq = f;
                    let mut ns = s.clone();
                    ns.dig_tx_hz = f;
                    settings_changed = Some(ns);
                }
                ui.radio_value(&mut g.tx_odd, false, crate::i18n::tr("1er créneau"));
                ui.radio_value(&mut g.tx_odd, true, crate::i18n::tr("2e créneau"));
            });
            ui.horizontal(|ui| {
                let cur = g.tx_msg.clone();
                egui::ComboBox::from_id_salt("dmsg").width(260.0).selected_text(crate::i18n::tr(if cur.is_empty() { "message à émettre" } else { &cur })).show_ui(ui, |ui| {
                    for (i, m) in self.dig.msgs.clone().iter().enumerate() {
                        if ui.selectable_label(cur == *m, crate::i18n::tr(format!("Tx{}  {m}", i + 1))).clicked() {
                            self.dig.sel = i;
                            g.tx_msg = m.clone();
                        }
                    }
                    ui.separator();
                    ui.horizontal(|ui| {
                        ui.add(egui::TextEdit::singleline(&mut self.dig.custom).hint_text(crate::i18n::tr("message libre (13 caractères)")).desired_width(170.0));
                        if ui.button(crate::i18n::tr("Utiliser")).clicked() && !self.dig.custom.trim().is_empty() {
                            g.tx_msg = self.dig.custom.trim().to_uppercase();
                        }
                    });
                });
                if ui.add(if g.tx_enabled { egui::Button::new(RichText::new(crate::i18n::tr("● Émission activée")).color(egui::Color32::WHITE)).fill(theme::RED()) } else { egui::Button::new(crate::i18n::tr("Activer l'émission")) }).on_hover_text(crate::i18n::tr("Émet le message choisi à chaque créneau choisi")).clicked() {
                    enable = true;
                }
                if ui.button(crate::i18n::tr("Appeler CQ")).clicked() {
                    cq = true;
                }
                if ui.button(crate::i18n::tr("Stop")).clicked() {
                    halt = true;
                }
                ui.checkbox(&mut self.dig.auto_seq, crate::i18n::tr("Séquence auto"));
                ui.checkbox(&mut self.dig.recq, crate::i18n::tr("Relancer CQ"));
                ui.checkbox(&mut self.dig.autolog, crate::i18n::tr("Noter au carnet"));
            });
            ui.horizontal(|ui| {
                let status = if g.decoding { "décodage…".to_string() } else { g.last_decode.clone() };
                ui.label(RichText::new(crate::i18n::tr(status)).small().color(theme::MUTED()));
                ui.checkbox(&mut self.dig.filter_me, crate::i18n::tr("Seulement mes échanges"));
                let mut sync = s.dig_clock_sync;
                let ofs = dig::clock_offset();
                let lab = if sync && ofs.abs() >= 0.05 {
                    format!("Recaler l'horloge ({:+.1} s)", ofs).replace('.', crate::i18n::comma())
                } else {
                    "Recaler l'horloge".to_string()
                };
                if ui.checkbox(&mut sync, crate::i18n::tr(lab)).on_hover_text(crate::i18n::tr("Corrige l'heure du PC d'après le décalage (DT) des stations reçues, pour la réception et l'émission. Utile quand l'horloge de Windows dérive de plus d'une demi-seconde.")).changed() {
                    let mut ns = settings_changed.clone().unwrap_or(s.clone());
                    ns.dig_clock_sync = sync;
                    settings_changed = Some(ns);
                    dig::CLOCK_SYNC.store(sync, std::sync::atomic::Ordering::Relaxed);
                    if !sync {
                        dig::set_clock_offset(0.0);
                    }
                }
                if ofs.abs() >= 1.0 {
                    ui.colored_label(theme::AMBER(), crate::i18n::tr("Horloge du PC décalée : synchronisez l'heure de Windows"));
                }
                if !g.msg.is_empty() {
                    ui.colored_label(theme::AMBER(), crate::i18n::tr(g.msg.clone()));
                }
                if my.is_empty() {
                    ui.colored_label(theme::RED(), crate::i18n::tr("Renseignez votre indicatif dans le profil de station"));
                }
            });
            ui.separator();
            ui.horizontal(|ui| {
                ui.label(crate::i18n::tr("Sortie audio"));
                let devs = self.dig_outs.clone();
                let mut dev = g.out_device.clone();
                egui::ComboBox::from_id_salt("dout").width(300.0).selected_text(crate::i18n::tr(if dev.is_empty() { "sortie par défaut" } else { &dev })).show_ui(ui, |ui| {
                    ui.selectable_value(&mut dev, String::new(), crate::i18n::tr("sortie par défaut"));
                    for d in &devs {
                        ui.selectable_value(&mut dev, d.clone(), crate::i18n::tr(d));
                    }
                });
                if dev != g.out_device {
                    g.out_device = dev.clone();
                    let mut ns = settings_changed.clone().unwrap_or(s.clone());
                    ns.dig_out = dev;
                    settings_changed = Some(ns);
                }
                ui.label(crate::i18n::tr("Niveau"));
                let mut lv = g.level.max(0.01);
                if ui
                    .add(egui::Slider::new(&mut lv, 0.01..=1.0).custom_formatter(|v, _| format!("{:.0} %", v * 100.0)))
                    .on_hover_text(crate::i18n::tr("Niveau du son envoyé au poste. Avec « Accord », réglez-le pour que l'ALC bouge à peine et que la puissance soit atteinte."))
                    .changed()
                {
                    g.level = lv;
                    let mut ns = settings_changed.clone().unwrap_or(s.clone());
                    ns.dig_level = lv;
                    settings_changed = Some(ns);
                }
                let tuning = self.dig.tune.as_ref().map(|t| !t.load(std::sync::atomic::Ordering::SeqCst)).unwrap_or(false);
                let tb = if tuning {
                    egui::Button::new(RichText::new(crate::i18n::tr("■ Arrêter l'accord")).color(egui::Color32::WHITE)).fill(theme::RED())
                } else {
                    egui::Button::new(crate::i18n::tr("Accord"))
                };
                if ui.add_enabled(!g.transmitting || tuning, tb).on_hover_text(crate::i18n::tr("Émet une tonalité continue à la fréquence TX (10 s au plus) pour régler le niveau : regardez la puissance et l'ALC du poste.")).clicked() {
                    tune_click = true;
                }
                if g.level < 0.05 {
                    ui.colored_label(theme::RED(), crate::i18n::tr("niveau trop bas : rien ne part"));
                }
                let audio_ok = g.rx_end > 0.0 && dig::now_secs() - g.rx_end < 2.0;
                ui.label(RichText::new(crate::i18n::tr(if g.transmitting { "émission" } else if audio_ok { "réception active" } else { "pas d'audio (Paramètres › Waterfall)" })).color(if g.transmitting {
                    theme::RED()
                } else if audio_ok {
                    theme::GREEN()
                } else {
                    theme::AMBER()
                }));
            });
        });
        self.dig.rx_hz = rx_hz;
        // pendant l'accord, le curseur Niveau agit tout de suite
        let tuning_now = self.dig.tune.as_ref().map(|t| !t.load(std::sync::atomic::Ordering::SeqCst)).unwrap_or(false);
        crate::txaudio::LIVE_LEVEL.store(if tuning_now { st.lock().unwrap().level.max(0.001).to_bits() } else { 0 }, std::sync::atomic::Ordering::Relaxed);
        if tune_click {
            let running = self.dig.tune.as_ref().map(|t| !t.load(std::sync::atomic::Ordering::SeqCst)).unwrap_or(false);
            if running {
                if let Some(t) = &self.dig.tune {
                    t.store(true, std::sync::atomic::Ordering::SeqCst);
                }
            } else {
                self.dig_ensure_data_mode();
                let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
                self.dig.tune = Some(stop.clone());
                let (f, lvl, dev) = {
                    let g = st.lock().unwrap();
                    (g.tx_freq, g.level, g.out_device.clone())
                };
                let (sh, st2) = (self.shared.clone(), st.clone());
                std::thread::spawn(move || {
                    let rate = crate::txaudio::output_rate(&dev).unwrap_or(48000);
                    let n = rate as usize * 10;
                    let w = 2.0 * std::f32::consts::PI * f / rate as f32;
                    let wave: Vec<f32> = (0..n).map(|i| (w * i as f32).sin() * 0.9).collect();
                    st2.lock().unwrap().transmitting = true;
                    if let Err(e) = crate::txaudio::play(&sh, wave, &dev, lvl, &stop, None) {
                        st2.lock().unwrap().msg = e;
                    }
                    st2.lock().unwrap().transmitting = false;
                    stop.store(true, std::sync::atomic::Ordering::SeqCst);
                    crate::txaudio::LIVE_LEVEL.store(0, std::sync::atomic::Ordering::Relaxed);
                    sh.ctx.request_repaint();
                });
            }
        }
        // fréquence d'émission choisie dans la chute d'eau : retenue d'une fois sur l'autre
        let txf = st.lock().unwrap().tx_freq;
        if (txf - s.dig_tx_hz).abs() > 0.5 {
            let mut ns = settings_changed.clone().unwrap_or(s.clone());
            ns.dig_tx_hz = txf;
            settings_changed = Some(ns);
        }
        if let Some(ns) = settings_changed {
            ns.save();
            *self.shared.settings.write().unwrap() = ns;
        }
        if let Some(t) = switch {
            self.digi_open(t);
            return;
        }
        if let Some(f) = goto {
            self.shared.rig_cmd(crate::cat::RigCmd::Freq(f));
            self.shared.rig_cmd(crate::cat::RigCmd::Mode("PKTUSB".into()));
        }
        if let Some(l) = answer {
            self.dig_answer(&l);
        }
        if cq {
            self.dig.engaged = false;
            self.dig.dx.clear();
            self.dig.dx_grid.clear();
            self.dig.logged = false;
            self.dig.tx_count = 0;
            self.dig_ensure_data_mode();
            self.dig_set_tx(5, true);
        }
        if enable {
            self.dig_ensure_data_mode();
            if let Some(e) = &self.dig_engine {
                let mut g = e.st.lock().unwrap();
                if g.tx_msg.is_empty() {
                    g.tx_msg = self.dig.msgs.get(self.dig.sel).cloned().unwrap_or_default();
                }
                g.tx_enabled = !g.tx_enabled;
            }
        }
        if halt {
            if let Some(e) = &self.dig_engine {
                e.halt_tx();
            }
        }
        if !open {
            self.dig.open = false;
            self.dig_engine = None;
        }
    }
}

//! Fenêtre « SSTV » : réception d'images (mode reconnu par l'en-tête VIS, image dessinée ligne par ligne)
//! et émission d'une image avec texte incrusté. Moteur : crate sstv (MIT).
use super::{theme, App};
use eframe::egui::{self, Color32, RichText};
use image::{imageops::FilterType, Rgba, RgbaImage};
use sstv::{modes, Encoder, Mode, RgbPixel, Synthesizer};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Modes proposés, dans l'ordre d'usage courant
pub const MODES: &[(&str, Mode)] = &[
    ("Robot 36", modes::ROBOT_36),
    ("Robot 72", modes::ROBOT_72),
    ("Martin 1", modes::MARTIN_1),
    ("Martin 2", modes::MARTIN_2),
    ("Scottie 1", modes::SCOTTIE_1),
    ("Scottie 2", modes::SCOTTIE_2),
    ("Scottie DX", modes::SCOTTIE_DX),
    ("PD 90", modes::PD_90),
    ("PD 120", modes::PD_120),
    ("PD 180", modes::PD_180),
];

/// Pour chaque mode de MODES, le mode correspondant du décodeur (PD 90 : réception non prise en charge)
const RX_MODES: &[Option<slowrx::SstvMode>] = &[
    Some(slowrx::SstvMode::Robot36),
    Some(slowrx::SstvMode::Robot72),
    Some(slowrx::SstvMode::Martin1),
    Some(slowrx::SstvMode::Martin2),
    Some(slowrx::SstvMode::Scottie1),
    Some(slowrx::SstvMode::Scottie2),
    Some(slowrx::SstvMode::ScottieDx),
    None,
    Some(slowrx::SstvMode::Pd120),
    Some(slowrx::SstvMode::Pd180),
];

/// Fréquences d'appel SSTV habituelles (MHz)
pub const FREQS: &[(&str, f64)] = &[
    ("80m", 3.733),
    ("40m", 7.165),
    ("20m", 14.230),
    ("17m", 18.160),
    ("15m", 21.340),
    ("12m", 24.975),
    ("10m", 28.680),
    ("2m (FM)", 144.500),
    ("70cm (FM)", 433.400),
];

pub fn label_of(m: &Mode) -> String {
    let dbg = format!("{m:?}");
    MODES.iter().find(|(_, x)| format!("{x:?}") == dbg).map(|(l, _)| l.to_string()).unwrap_or(dbg)
}

pub fn sstv_dir() -> PathBuf {
    crate::settings::data_dir().join("sstv")
}

#[derive(Default)]
pub struct State {
    pub img: Vec<Color32>,
    pub w: usize,
    pub h: usize,
    pub mode: String,
    pub row: usize,
    pub receiving: bool,
    pub rx_started: f64,
    /// dimensions de l'image en cours de réception
    pub next: (usize, usize),
    pub rx_secs: f64,
    pub gen: u64,
    pub transmitting: bool,
    pub tx_started: f64,
    pub tx_secs: f64,
    pub msg: String,
    pub last_audio: f64,
    pub saved: Vec<PathBuf>,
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
    pub fn start(fixed: Option<usize>) -> Engine {
        let st = Arc::new(Mutex::new(State { saved: list_saved(), ..Default::default() }));
        let run = Arc::new(AtomicBool::new(true));
        let (st2, run2) = (st.clone(), run.clone());
        std::thread::spawn(move || {
            let rx = crate::audio::subscribe();
            let mut dec: Option<(u32, slowrx::SstvDecoder)> = None;
            while run2.load(Ordering::SeqCst) {
                let Ok((b, sr)) = rx.recv_timeout(Duration::from_millis(300)) else { continue };
                if dec.as_ref().map(|(r, _)| *r != sr).unwrap_or(true) {
                    let Ok(mut d) = slowrx::SstvDecoder::new(sr) else { continue };
                    // mode imposé : rattrape une image dont l'en-tête est perdu ou prise en cours
                    d.set_fallback_mode(fixed.and_then(|i| RX_MODES[i]));
                    dec = Some((sr, d));
                }
                let d = &mut dec.as_mut().unwrap().1;
                let tx = {
                    let mut g = st2.lock().unwrap();
                    g.last_audio = crate::txaudio::now_secs();
                    g.transmitting
                };
                // pendant l'émission, du silence : on ne décode pas sa propre image
                let events = if tx { d.process(&vec![0.0; b.len()]) } else { d.process(&b) };
                for e in events {
                    let mut g = st2.lock().unwrap();
                    match e {
                        slowrx::SstvEvent::VisDetected { mode, .. } | slowrx::SstvEvent::VisFallback { mode, .. } | slowrx::SstvEvent::SyncStart { mode, .. } => {
                            let spec = slowrx::for_mode(mode);
                            // l'image précédente reste affichée : slowrx livre la nouvelle d'un bloc, à la fin
                            g.next = (spec.line_pixels as usize, spec.image_lines as usize);
                            g.mode = spec.name.replace("PD-", "PD ");
                            g.row = 0;
                            g.receiving = true;
                            g.rx_started = crate::txaudio::now_secs();
                            g.rx_secs = MODES
                                .iter()
                                .find(|(l, _)| *l == g.mode)
                                .map(|(_, m)| mode_secs(*m))
                                .unwrap_or(spec.image_lines as f64 * spec.line_seconds);
                            g.gen += 1;
                            g.msg.clear();
                        }
                        slowrx::SstvEvent::LineDecoded { line_index, pixels, .. } => {
                            if line_index == 0 {
                                let (w, h) = g.next;
                                g.img = vec![Color32::from_rgb(8, 12, 28); w * h];
                                g.w = w;
                                g.h = h;
                            }
                            let (w, y) = (g.w, line_index as usize);
                            if y < g.h {
                                for (x, p) in pixels.iter().enumerate().take(w) {
                                    g.img[y * w + x] = Color32::from_rgb(p[0], p[1], p[2]);
                                }
                            }
                            g.row = g.row.max(y + 1);
                            g.gen += 1;
                        }
                        slowrx::SstvEvent::ImageComplete { image, partial, .. } => {
                            g.receiving = false;
                            let (w, h) = (image.width, image.height);
                            if partial && (g.row * 10) < (h as usize * 7) {
                                g.msg = format!("Image {} incomplète ({} lignes sur {h})", g.mode, g.row);
                                continue;
                            }
                            let mut out = RgbaImage::new(w, h);
                            for (i, p) in image.pixels.iter().enumerate() {
                                out.put_pixel(i as u32 % w, i as u32 / w, Rgba([p[0], p[1], p[2], 255]));
                            }
                            let _ = std::fs::create_dir_all(sstv_dir());
                            let name = format!("{}-{}.png", chrono::Utc::now().format("%Y%m%d-%H%M%S"), g.mode.replace(' ', ""));
                            let path = sstv_dir().join(name);
                            match out.save(&path) {
                                Ok(_) => {
                                    g.msg = format!("Image {} reçue et enregistrée", g.mode);
                                    g.saved.insert(0, path);
                                }
                                Err(e) => g.msg = format!("Enregistrement impossible : {e}"),
                            }
                        }
                        _ => {}
                    }
                }
            }
        });
        Engine { st, run, stop_tx: Arc::new(AtomicBool::new(false)) }
    }

    pub fn send(&self, sh: Arc<crate::shared::Shared>, img: RgbaImage, mode: Mode, dev: String, level: f32) {
        if self.st.lock().unwrap().transmitting {
            return;
        }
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
            let pixels: Vec<RgbPixel> = img.pixels().map(|p| RgbPixel::new(p[0], p[1], p[2])).collect();
            let enc = match Encoder::new(mode, pixels.into_iter()) {
                Ok(e) => e,
                Err(e) => {
                    st.lock().unwrap().msg = format!("Codage impossible : {e:?}");
                    return;
                }
            };
            let wave: Vec<f32> = Synthesizer::new(enc, rate).map(|s| s as f32 / 32768.0).collect();
            {
                let mut g = st.lock().unwrap();
                g.transmitting = true;
                g.tx_started = crate::txaudio::now_secs();
                g.tx_secs = wave.len() as f64 / rate as f64;
                g.msg.clear();
            }
            let r = crate::txaudio::play(&sh, wave, &dev, level, &stop, None);
            let mut g = st.lock().unwrap();
            g.transmitting = false;
            g.msg = match r {
                Ok(()) if stop.load(Ordering::SeqCst) => "Émission interrompue".into(),
                Ok(()) => format!("Image émise en {}", label_of(&mode)),
                Err(e) => e,
            };
            sh.ctx.request_repaint();
        });
    }

    pub fn stop(&self) {
        self.stop_tx.store(true, Ordering::SeqCst);
    }
}

fn list_saved() -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(sstv_dir())
        .map(|it| it.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.extension().map(|x| x == "png").unwrap_or(false)).collect())
        .unwrap_or_default();
    v.sort();
    v.reverse();
    v
}

/// Image à émettre : source recadrée à la résolution du mode, texte incrusté en haut (contour noir, lettres blanches)
pub fn compose(src: Option<&image::DynamicImage>, mode: Mode, text: &str, mycall: &str) -> RgbaImage {
    let (w, h) = mode.resolution();
    let mut img = match src {
        Some(s) => s.resize_to_fill(w, h, FilterType::Triangle).to_rgba8(),
        None => {
            // image par défaut : dégradé aux couleurs d'OndeLog et indicatif en grand
            let mut i = RgbaImage::new(w, h);
            for (x, y, p) in i.enumerate_pixels_mut() {
                let t = y as f32 / h as f32;
                let u = x as f32 / w as f32;
                *p = Rgba([(5.0 + 30.0 * u) as u8, (19.0 + 90.0 * t) as u8, (42.0 + 150.0 * t) as u8, 255]);
            }
            let f = crate::qsl::font(false);
            let px = h as f32 / 4.0;
            let tw = crate::qsl::text_width(&f, px, mycall);
            let px = if tw > w as f32 * 0.9 { px * w as f32 * 0.9 / tw } else { px };
            let tw = crate::qsl::text_width(&f, px, mycall);
            crate::qsl::draw_line(&mut i, &f, px, (w as f32 - tw) / 2.0, h as f32 * 0.42, mycall, [242, 140, 15, 255], true);
            i
        }
    };
    let text = text.trim();
    if !text.is_empty() {
        let f = crate::qsl::font(false);
        let mut px = (h as f32 / 9.0).max(14.0);
        let tw = crate::qsl::text_width(&f, px, text);
        if tw > w as f32 - 12.0 {
            px *= (w as f32 - 12.0) / tw;
        }
        let tw = crate::qsl::text_width(&f, px, text);
        let x = (w as f32 - tw) / 2.0;
        for (dx, dy) in [(-2.0, 0.0), (2.0, 0.0), (0.0, -2.0), (0.0, 2.0), (2.0, 2.0)] {
            crate::qsl::draw_line(&mut img, &f, px, x + dx, 4.0 + dy, text, [0, 0, 0, 255], true);
        }
        crate::qsl::draw_line(&mut img, &f, px, x, 4.0, text, [255, 255, 255, 255], true);
    }
    img
}

#[derive(Default)]
pub struct SstvUi {
    pub open: bool,
    pub engine: Option<Engine>,
    pub fixed: Option<usize>,
    pub engine_fixed: Option<usize>,
    pub rx_tex: Option<egui::TextureHandle>,
    pub rx_gen: u64,
    pub src_path: Option<PathBuf>,
    pub src: Option<image::DynamicImage>,
    pub tx_img: Option<RgbaImage>,
    pub tx_tex: Option<egui::TextureHandle>,
    pub tx_key: String,
    pub outs: Vec<String>,
}

fn to_color_image(img: &RgbaImage) -> egui::ColorImage {
    egui::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw())
}

impl App {
    pub(crate) fn sstv_window(&mut self, ctx: &egui::Context) {
        if !self.sstv.open {
            self.sstv.engine = None;
            return;
        }
        let s = self.shared.settings();
        if self.sstv.engine.is_none() || self.sstv.engine_fixed != self.sstv.fixed {
            self.sstv.engine = None;
            self.sstv.engine_fixed = self.sstv.fixed;
            self.sstv.engine = Some(Engine::start(self.sstv.fixed));
        }
        ctx.request_repaint_after(Duration::from_millis(250));
        let st = self.sstv.engine.as_ref().unwrap().st.clone();
        // image reçue
        {
            let g = st.lock().unwrap();
            if g.gen != self.sstv.rx_gen && g.w > 0 {
                self.sstv.rx_gen = g.gen;
                let mut ci = egui::ColorImage::new([g.w, g.h], Color32::BLACK);
                ci.pixels.copy_from_slice(&g.img);
                match &mut self.sstv.rx_tex {
                    Some(t) => t.set(ci, egui::TextureOptions::LINEAR),
                    None => self.sstv.rx_tex = Some(ctx.load_texture("sstvrx", ci, egui::TextureOptions::LINEAR)),
                }
            }
        }
        // image à émettre : recomposée quand la source, le mode ou le texte changent
        let mode_i = MODES.iter().position(|(l, _)| *l == s.sstv_mode).unwrap_or(0);
        let mode = MODES[mode_i].1;
        let mycall = self.cw_ctx().mycall;
        let text = self.kbd_expand(&s.sstv_text);
        let key = format!("{:?}|{}|{}|{}", self.sstv.src_path, mode_i, text, mycall);
        if key != self.sstv.tx_key {
            self.sstv.tx_key = key;
            let img = compose(self.sstv.src.as_ref(), mode, &text, &mycall);
            let ci = to_color_image(&img);
            match &mut self.sstv.tx_tex {
                Some(t) => t.set(ci, egui::TextureOptions::LINEAR),
                None => self.sstv.tx_tex = Some(ctx.load_texture("sstvtx", ci, egui::TextureOptions::LINEAR)),
            }
            self.sstv.tx_img = Some(img);
        }
        let mut open = true;
        let mut ns: Option<crate::settings::Settings> = None;
        let mut send = false;
        let mut stop = false;
        let mut pick = false;
        let mut use_rx: Option<PathBuf> = None;
        let mut goto: Option<f64> = None;
        let mut switch: Option<crate::dig_ui::DigTab> = None;
        egui::Window::new(crate::i18n::tr("📶 Modes numériques — SSTV")).id(egui::Id::new(crate::dig_ui::WIN_ID)).open(&mut open).default_size([860.0, 700.0]).resizable(true).default_rect(crate::theme::full_rect()).show(ctx, |ui| {
            ui.set_min_height(crate::theme::full_rect().height() - 70.0);
            ui.set_min_width(720.0);
            switch = crate::dig_ui::digi_tabs(ui, crate::dig_ui::DigTab::Sstv);
            let g = st.lock().unwrap();
            ui.horizontal(|ui| {
                ui.label(crate::i18n::tr("Bande"));
                for (b, f) in FREQS {
                    if ui.small_button(crate::i18n::tr(*b)).on_hover_text(crate::i18n::tr(format!("{:.3} MHz, USB", f))).clicked() {
                        goto = Some(*f);
                    }
                }
            });
            ui.separator();
            ui.columns(2, |cols| {
                // --- réception
                let ui = &mut cols[0];
                ui.horizontal(|ui| {
                    ui.label(RichText::new(crate::i18n::tr("Réception")).strong());
                    let cur = self.sstv.fixed.map(|i| MODES[i].0).unwrap_or("Auto (en-tête VIS)");
                    egui::ComboBox::from_id_salt("sstvrxm").width(150.0).selected_text(crate::i18n::tr(cur)).show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.sstv.fixed, None, crate::i18n::tr("Auto (en-tête VIS)"));
                        for (i, (l, _)) in MODES.iter().enumerate() {
                            if RX_MODES[i].is_some() {
                                ui.selectable_value(&mut self.sstv.fixed, Some(i), crate::i18n::tr(*l));
                            }
                        }
                    })
                    .response
                    .on_hover_text(crate::i18n::tr("Auto : le mode est lu dans l'en-tête de l'image. Avec un mode choisi, une image dont l'en-tête est perdu, ou prise en cours, est aussi reçue."));
                });
                let w = ui.available_width();
                match &self.sstv.rx_tex {
                    Some(t) => {
                        let (iw, ih) = (g.w.max(1) as f32, g.h.max(1) as f32);
                        ui.add(egui::Image::new(t).fit_to_exact_size(egui::vec2(w, w * ih / iw)));
                    }
                    None => {
                        let (r, _) = ui.allocate_exact_size(egui::vec2(w, w * 0.75), egui::Sense::hover());
                        ui.painter().rect_filled(r, 4.0, Color32::from_rgb(6, 14, 34));
                        ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, "En attente d'une image…", egui::FontId::proportional(14.0), theme::MUTED());
                    }
                }
                let silent = crate::txaudio::now_secs() - g.last_audio > 2.0;
                if g.receiving {
                    let el = crate::txaudio::now_secs() - g.rx_started;
                    let frac = (el / g.rx_secs.max(1.0)).clamp(0.0, 1.0) as f32;
                    ui.horizontal(|ui| {
                        ui.add(egui::ProgressBar::new(frac).desired_width(150.0).fill(theme::GREEN()).text(format!("{:.0} s / {:.0} s", el.min(g.rx_secs), g.rx_secs)));
                        ui.label(RichText::new(crate::i18n::tr(format!("Réception {}", g.mode))).color(theme::GREEN()));
                    })
                    .response
                    .on_hover_text(crate::i18n::tr("L'image s'affiche à la fin de la réception, redressée (correction de la dérive d'horloge)."));
                } else if silent {
                    ui.label(RichText::new(crate::i18n::tr("Pas d'audio : activez la chute d'eau (Paramètres › Waterfall)")).color(theme::AMBER()));
                } else if !g.msg.is_empty() && !g.transmitting {
                    ui.label(RichText::new(crate::i18n::tr(&g.msg)).color(theme::MUTED()));
                } else {
                    ui.label(RichText::new(crate::i18n::tr("En écoute")).color(theme::GREEN()));
                }
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(crate::i18n::tr(format!("{} image(s) reçue(s)", g.saved.len()))).color(theme::MUTED()));
                    if ui.small_button(crate::i18n::tr("Ouvrir le dossier")).clicked() {
                        let _ = std::fs::create_dir_all(sstv_dir());
                        crate::qsl::open_file(&sstv_dir());
                    }
                    if let Some(p) = g.saved.first() {
                        if ui.small_button(crate::i18n::tr("Répondre avec la dernière")).on_hover_text(crate::i18n::tr("Reprend la dernière image reçue comme image à émettre")).clicked() {
                            use_rx = Some(p.clone());
                        }
                    }
                });
                // --- émission
                let ui = &mut cols[1];
                ui.horizontal(|ui| {
                    ui.label(RichText::new(crate::i18n::tr("Émission")).strong());
                    let mut m = s.sstv_mode.clone();
                    if m.is_empty() {
                        m = MODES[0].0.into();
                    }
                    egui::ComboBox::from_id_salt("sstvtxm").width(120.0).selected_text(crate::i18n::tr(m.clone())).show_ui(ui, |ui| {
                        for (l, _) in MODES {
                            ui.selectable_value(&mut m, l.to_string(), crate::i18n::tr(*l));
                        }
                    });
                    if m != s.sstv_mode {
                        let mut n = ns.clone().unwrap_or(s.clone());
                        n.sstv_mode = m;
                        ns = Some(n);
                    }
                    if ui.button(crate::i18n::tr("Choisir une image…")).clicked() {
                        pick = true;
                    }
                });
                let w = ui.available_width();
                if let Some(t) = &self.sstv.tx_tex {
                    let (iw, ih) = mode.resolution();
                    ui.add(egui::Image::new(t).fit_to_exact_size(egui::vec2(w, w * ih as f32 / iw as f32)));
                }
                ui.horizontal(|ui| {
                    ui.label(crate::i18n::tr("Texte"));
                    let mut t = s.sstv_text.clone();
                    if ui.add(egui::TextEdit::singleline(&mut t).desired_width(ui.available_width())).on_hover_text(crate::i18n::tr("{CALL} {MYCALL} {RST} {NAME} {MYGRID}…")).changed() {
                        let mut n = ns.clone().unwrap_or(s.clone());
                        n.sstv_text = t;
                        ns = Some(n);
                    }
                });
                ui.horizontal(|ui| {
                    if g.transmitting {
                        let done = ((crate::txaudio::now_secs() - g.tx_started) / g.tx_secs.max(1.0)).clamp(0.0, 1.0) as f32;
                        ui.add(egui::ProgressBar::new(done).desired_width(160.0).fill(theme::RED()).text(format!("{:.0} s", (g.tx_secs * (1.0 - done as f64)).max(0.0))));
                        if ui.button(crate::i18n::tr("Stop")).clicked() {
                            stop = true;
                        }
                    } else {
                        if ui.add(theme::primary("Émettre l'image")).on_hover_text(crate::i18n::tr(format!("{} : environ {:.0} s", MODES[mode_i].0, mode_secs(mode)))).clicked() {
                            send = true;
                        }
                        if !g.msg.is_empty() && (g.msg.starts_with("Image émise") || g.msg.starts_with("Émission") || g.msg.contains("udio")) {
                            ui.label(RichText::new(crate::i18n::tr(&g.msg)).color(theme::MUTED()));
                        }
                    }
                });
                ui.horizontal(|ui| {
                    ui.label(crate::i18n::tr("Sortie audio"));
                    let mut out = s.dig_out.clone();
                    egui::ComboBox::from_id_salt("sstvout").width(170.0).selected_text(crate::i18n::tr(if out.is_empty() { "sortie par défaut" } else { out.as_str() })).show_ui(ui, |ui| {
                        ui.selectable_value(&mut out, String::new(), crate::i18n::tr("sortie par défaut"));
                        for o in &self.sstv.outs {
                            ui.selectable_value(&mut out, o.clone(), crate::i18n::tr(o));
                        }
                    });
                    let mut lvl = s.dig_level;
                    ui.add(egui::Slider::new(&mut lvl, 0.0..=1.0).show_value(false)).on_hover_text(crate::i18n::tr("Niveau : l'ALC du poste doit à peine bouger"));
                    if out != s.dig_out || (lvl - s.dig_level).abs() > 1e-4 {
                        let mut n = ns.clone().unwrap_or(s.clone());
                        n.dig_out = out;
                        n.dig_level = lvl;
                        ns = Some(n);
                    }
                });
            });
        });
        if !open {
            self.sstv.open = false;
        }
        if let Some(t) = switch {
            self.digi_open(t);
            return;
        }
        if let Some(n) = ns {
            n.save();
            *self.shared.settings.write().unwrap() = n;
        }
        if pick {
            if let Some(p) = rfd::FileDialog::new().add_filter("Images", &["png", "jpg", "jpeg", "PNG", "JPG", "JPEG"]).pick_file() {
                self.sstv_load(p);
            }
        }
        if let Some(p) = use_rx {
            self.sstv_load(p);
        }
        if let Some(f) = goto {
            self.shared.rig_cmd(crate::cat::RigCmd::Freq(f));
            self.shared.rig_cmd(crate::cat::RigCmd::Mode(if f > 100.0 { "FM".into() } else { "PKTUSB".into() }));
        }
        let s = self.shared.settings();
        if send {
            self.dig_ensure_data_mode();
        }
        if send {
            if let (Some(e), Some(img)) = (&self.sstv.engine, &self.sstv.tx_img) {
                e.send(self.shared.clone(), img.clone(), mode, s.dig_out.clone(), s.dig_level);
            }
        }
        if stop {
            if let Some(e) = &self.sstv.engine {
                e.stop();
            }
        }
    }

    fn sstv_load(&mut self, p: PathBuf) {
        match image::open(&p) {
            Ok(i) => {
                self.sstv.src = Some(i);
                self.sstv.src_path = Some(p);
            }
            Err(e) => self.toast(&format!("Image illisible : {e}")),
        }
    }
}

/// Durée d'émission approximative d'un mode (s)
pub fn mode_secs(m: Mode) -> f64 {
    let (w, h) = m.resolution();
    let img = RgbaImage::new(w, h);
    let px: Vec<RgbPixel> = img.pixels().map(|_| RgbPixel::new(0, 0, 0)).collect();
    Encoder::new(m, px.into_iter())
        .map(|e| e.map(|t| t.duration.ns() as f64 / 1e9).sum::<f64>())
        .unwrap_or(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn emission_puis_reception() {
        // une image composée, codée (sstv) puis décodée (slowrx) avec du bruit : l'image revient
        for (i, (name, m)) in MODES.iter().enumerate() {
            if !["Robot 36", "Martin 1", "Scottie 1", "PD 120"].contains(name) {
                continue;
            }
            let img = compose(None, *m, "F4ABC DE F4JCF 595", "F4JCF");
            let px: Vec<RgbPixel> = img.pixels().map(|p| RgbPixel::new(p[0], p[1], p[2])).collect();
            let enc = Encoder::new(*m, px.into_iter()).unwrap();
            let mut wave: Vec<f32> = vec![0.0; 24000];
            wave.extend(Synthesizer::new(enc, 48000).map(|s| s as f32 / 32768.0 * 0.2));
            wave.extend(vec![0.0; 24000]);
            let mut seed = 9u32;
            for v in wave.iter_mut() {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                *v += ((seed >> 8) as f32 / 16777216.0 - 0.5) * 0.3;
            }
            let mut d = slowrx::SstvDecoder::new(48000).unwrap();
            let mut got = None;
            for c in wave.chunks(4800) {
                for e in d.process(c) {
                    if let slowrx::SstvEvent::ImageComplete { image, .. } = e {
                        got = Some(image);
                    }
                }
            }
            let got = got.unwrap_or_else(|| panic!("{name} : pas d'image"));
            assert_eq!(Some(got.mode), RX_MODES[i], "{name}");
            assert_eq!((got.width, got.height), m.resolution(), "{name}");
            let mut err = 0u64;
            for (a, b) in img.pixels().zip(got.pixels.iter()) {
                err += (a[0] as i32 - b[0] as i32).unsigned_abs() as u64 + (a[2] as i32 - b[2] as i32).unsigned_abs() as u64;
            }
            let mean = err as f64 / (2.0 * got.pixels.len() as f64);
            assert!(mean < 25.0, "{name} : écart moyen {mean}");
        }
        assert!((mode_secs(modes::ROBOT_36) - 36.0).abs() < 2.0, "{}", mode_secs(modes::ROBOT_36));
    }
}

#[cfg(test)]
mod essai {
    use super::*;
    /// Fichier d'essai pour l'application : une image Martin 1 (ONDELOG_AUDIOFILE)
    #[test]
    #[ignore]
    fn fichier() {
        let src = image::open("assets/icon.png").ok();
        let img = compose(src.as_ref(), modes::MARTIN_1, "CQ SSTV DE EA3XYZ", "EA3XYZ");
        let px: Vec<RgbPixel> = img.pixels().map(|p| RgbPixel::new(p[0], p[1], p[2])).collect();
        let enc = Encoder::new(modes::MARTIN_1, px.into_iter()).unwrap();
        let mut wave: Vec<f32> = vec![0.0; 48000 * 12];
        wave.extend(Synthesizer::new(enc, 48000).map(|s| s as f32 / 32768.0 * 0.3));
        wave.extend(vec![0.0; 96000]);
        let mut seed = 5u32;
        let out: Vec<u8> = wave.iter().flat_map(|v| {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let n = ((seed >> 8) as f32 / 16777216.0 - 0.5) * 0.15;
            (((v + n).clamp(-1.0, 1.0) * 30000.0) as i16).to_le_bytes()
        }).collect();
        std::fs::write("/tmp/sim/sstv.raw", out).unwrap();
    }
}

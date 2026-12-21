//! Fenêtre « Messages vocaux » : six messages enregistrés au micro du PC (ou importés en WAV), réécoutés
//! sur le PC, émis par la sortie audio du poste avec le PTT, appel CQ automatique ; mémoires vocales du poste.
use super::{theme, App};
use crate::cat::RigCmd;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use eframe::egui::{self, RichText};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const SLOTS: usize = 6;
const MAX_SECS: usize = 90;

pub fn voice_dir() -> PathBuf {
    crate::settings::data_dir().join("voix")
}

fn slot_path(i: usize) -> PathBuf {
    voice_dir().join(format!("message{}.wav", i + 1))
}

/// Écrit un WAV 16 bits mono
pub fn write_wav(path: &std::path::Path, x: &[f32], rate: u32) -> std::io::Result<()> {
    let n = (x.len() * 2) as u32;
    let mut b = Vec::with_capacity(44 + n as usize);
    b.extend(b"RIFF");
    b.extend((36 + n).to_le_bytes());
    b.extend(b"WAVEfmt ");
    b.extend(16u32.to_le_bytes());
    b.extend(1u16.to_le_bytes());
    b.extend(1u16.to_le_bytes());
    b.extend(rate.to_le_bytes());
    b.extend((rate * 2).to_le_bytes());
    b.extend(2u16.to_le_bytes());
    b.extend(16u16.to_le_bytes());
    b.extend(b"data");
    b.extend(n.to_le_bytes());
    for v in x {
        b.extend(((v.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes());
    }
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d)?;
    }
    std::fs::write(path, b)
}

/// Lit un WAV PCM 8/16/24/32 bits ou flottant 32 bits, mono ou stéréo : (échantillons mono, cadence)
pub fn read_wav(data: &[u8]) -> Result<(Vec<f32>, u32), String> {
    if data.len() < 12 || &data[0..4] != b"RIFF" || &data[8..12] != b"WAVE" {
        return Err("ce n'est pas un fichier WAV".into());
    }
    let (mut fmt, mut rate, mut ch, mut bits) = (0u16, 0u32, 1usize, 16u16);
    let mut p = 12;
    while p + 8 <= data.len() {
        let id = &data[p..p + 4];
        let len = u32::from_le_bytes(data[p + 4..p + 8].try_into().unwrap()) as usize;
        let body = &data[p + 8..(p + 8 + len).min(data.len())];
        if id == b"fmt " && body.len() >= 16 {
            fmt = u16::from_le_bytes([body[0], body[1]]);
            ch = u16::from_le_bytes([body[2], body[3]]).max(1) as usize;
            rate = u32::from_le_bytes(body[4..8].try_into().unwrap());
            bits = u16::from_le_bytes([body[14], body[15]]);
            if fmt == 0xFFFE && body.len() >= 26 {
                fmt = u16::from_le_bytes([body[24], body[25]]);
            }
        } else if id == b"data" {
            let bps = (bits / 8) as usize;
            if rate == 0 || bps == 0 {
                return Err("format WAV non reconnu".into());
            }
            let sample = |b: &[u8]| -> f32 {
                match (fmt, bits) {
                    (3, 32) => f32::from_le_bytes(b.try_into().unwrap()),
                    (_, 8) => (b[0] as f32 - 128.0) / 128.0,
                    (_, 16) => i16::from_le_bytes([b[0], b[1]]) as f32 / 32768.0,
                    (_, 24) => (i32::from_le_bytes([0, b[0], b[1], b[2]]) >> 8) as f32 / 8_388_608.0,
                    (_, 32) => i32::from_le_bytes(b.try_into().unwrap()) as f32 / 2_147_483_648.0,
                    _ => 0.0,
                }
            };
            if !matches!((fmt, bits), (1, 8 | 16 | 24 | 32) | (3, 32)) {
                return Err(format!("WAV non géré (format {fmt}, {bits} bits)"));
            }
            let x = body
                .chunks_exact(bps * ch)
                .map(|fr| fr.chunks_exact(bps).map(sample).sum::<f32>() / ch as f32)
                .collect();
            return Ok((x, rate));
        }
        p += 8 + len + (len & 1);
    }
    Err("WAV sans données".into())
}

/// Rééchantillonnage linéaire
pub fn resample(x: &[f32], from: u32, to: u32) -> Vec<f32> {
    if from == to || x.is_empty() {
        return x.to_vec();
    }
    let n = (x.len() as f64 * to as f64 / from as f64) as usize;
    (0..n)
        .map(|i| {
            let t = i as f64 * from as f64 / to as f64;
            let k = t as usize;
            let f = (t - k as f64) as f32;
            let a = x[k.min(x.len() - 1)];
            let b = x[(k + 1).min(x.len() - 1)];
            a + (b - a) * f
        })
        .collect()
}

/// Mise en forme d'un enregistrement : silences du début et de la fin retirés, crête à 0,9, fondus de 10 ms
pub fn tidy(x: &[f32], rate: u32) -> Vec<f32> {
    let peak = x.iter().fold(0f32, |m, v| m.max(v.abs()));
    if peak < 1e-4 {
        return vec![];
    }
    let thr = peak * 0.04;
    let pad = rate as usize / 10;
    let a = x.iter().position(|v| v.abs() > thr).unwrap_or(0).saturating_sub(pad);
    let b = (x.iter().rposition(|v| v.abs() > thr).unwrap_or(x.len() - 1) + pad).min(x.len() - 1);
    let g = 0.9 / peak;
    let mut y: Vec<f32> = x[a..=b].iter().map(|v| v * g).collect();
    let f = (rate as usize / 100).min(y.len() / 2);
    for i in 0..f {
        let k = i as f32 / f as f32;
        y[i] *= k;
        let n = y.len();
        y[n - 1 - i] *= k;
    }
    y
}

struct Rec {
    slot: usize,
    buf: Arc<Mutex<Vec<f32>>>,
    rate: u32,
    _stream: cpal::Stream,
    started: Instant,
}

#[derive(Default)]
struct Busy {
    /// message en cours : (case, émission ?)
    what: Option<(usize, bool)>,
    started: Option<Instant>,
    secs: f32,
    msg: String,
}

pub struct VoiceUi {
    pub open: bool,
    pub outs: Vec<String>,
    pub ins: Vec<String>,
    rec: Option<Rec>,
    busy: Arc<Mutex<Busy>>,
    stop: Arc<AtomicBool>,
    /// appel automatique : (case, prochain envoi, envois faits)
    cq: Option<(usize, Option<Instant>, u32)>,
    lens: [Option<f32>; SLOTS],
    lens_at: Option<Instant>,
}

impl Default for VoiceUi {
    fn default() -> Self {
        VoiceUi {
            open: false,
            outs: vec![],
            ins: vec![],
            rec: None,
            busy: Default::default(),
            stop: Arc::new(AtomicBool::new(false)),
            cq: None,
            lens: [None; SLOTS],
            lens_at: None,
        }
    }
}

fn start_rec(dev: &str, slot: usize) -> Result<Rec, String> {
    let host = cpal::default_host();
    let d = if dev.is_empty() {
        host.default_input_device()
    } else {
        host.input_devices().ok().and_then(|mut it| it.find(|d| d.name().map(|n| n == dev).unwrap_or(false)))
    }
    .ok_or("micro introuvable")?;
    let conf = d.default_input_config().map_err(|e| format!("micro : {e}"))?;
    let rate = conf.sample_rate().0;
    let ch = conf.channels() as usize;
    let buf: Arc<Mutex<Vec<f32>>> = Default::default();
    let b2 = buf.clone();
    let max = rate as usize * MAX_SECS;
    let push = move |it: &mut dyn Iterator<Item = f32>| {
        let mut g = b2.lock().unwrap();
        if g.len() < max {
            g.extend(it);
        }
    };
    let err = |e: cpal::StreamError| eprintln!("micro : {e}");
    let stream = match conf.sample_format() {
        cpal::SampleFormat::F32 => d.build_input_stream(
            &conf.clone().into(),
            move |x: &[f32], _: &_| push(&mut x.chunks(ch).map(|f| f.iter().sum::<f32>() / ch as f32)),
            err,
            None,
        ),
        cpal::SampleFormat::I16 => d.build_input_stream(
            &conf.clone().into(),
            move |x: &[i16], _: &_| push(&mut x.chunks(ch).map(|f| f.iter().map(|&v| v as f32 / 32768.0).sum::<f32>() / ch as f32)),
            err,
            None,
        ),
        _ => return Err("format du micro non géré".into()),
    }
    .map_err(|e| format!("micro : {e}"))?;
    stream.play().map_err(|e| format!("micro : {e}"))?;
    Ok(Rec { slot, buf, rate, _stream: stream, started: Instant::now() })
}

fn load_slot(i: usize) -> Option<(Vec<f32>, u32)> {
    std::fs::read(slot_path(i)).ok().and_then(|b| read_wav(&b).ok())
}

impl App {
    fn voice_play(&mut self, slot: usize, tx: bool) {
        if self.voice.busy.lock().unwrap().what.is_some() {
            return;
        }
        let Some((x, rate)) = load_slot(slot) else {
            self.toast(format!("Message {} vide : enregistrez-le d'abord", slot + 1));
            return;
        };
        let s = self.shared.settings();
        let dev = if tx { s.dig_out.clone() } else { String::new() };
        let level = if tx { s.voice_level } else { 0.8 };
        let out_rate = match crate::txaudio::output_rate(&dev) {
            Ok(r) => r,
            Err(e) => {
                self.toast(e);
                return;
            }
        };
        let wave = resample(&x, rate, out_rate);
        self.voice.stop.store(false, Ordering::SeqCst);
        {
            let mut b = self.voice.busy.lock().unwrap();
            b.what = Some((slot, tx));
            b.started = Some(Instant::now());
            b.secs = x.len() as f32 / rate as f32;
            b.msg.clear();
        }
        let (sh, busy, stop) = (self.shared.clone(), self.voice.busy.clone(), self.voice.stop.clone());
        std::thread::spawn(move || {
            let r = crate::txaudio::play_ex(&sh, wave, &dev, level, &stop, None, tx);
            let mut b = busy.lock().unwrap();
            b.what = None;
            if let Err(e) = r {
                b.msg = e;
            }
            sh.ctx.request_repaint();
        });
    }

    fn voice_stop(&mut self) {
        self.voice.stop.store(true, Ordering::SeqCst);
        self.voice.cq = None;
    }

    pub(crate) fn voice_window(&mut self, ctx: &egui::Context) {
        if !self.voice.open {
            if self.voice.rec.is_some() || self.voice.cq.is_some() {
                self.voice.rec = None;
                self.voice_stop();
            }
            return;
        }
        let s = self.shared.settings();
        let mut names = s.voice_names.clone();
        names.resize(SLOTS, String::new());
        for (i, n) in names.iter_mut().enumerate() {
            if n.is_empty() {
                *n = ["CQ", "Indicatif", "Report", "Merci 73", "QRZ ?", "Libre"][i].to_string();
            }
        }
        // durée des messages enregistrés (relue de temps en temps)
        if self.voice.lens_at.map(|t| t.elapsed() > Duration::from_secs(3)).unwrap_or(true) {
            for i in 0..SLOTS {
                self.voice.lens[i] = load_slot(i).map(|(x, r)| x.len() as f32 / r as f32);
            }
            self.voice.lens_at = Some(Instant::now());
        }
        let busy_now = self.voice.busy.lock().unwrap().what;
        // appel automatique
        if let Some((slot, next, n)) = self.voice.cq {
            if busy_now.is_none() {
                match next {
                    None => {
                        // un envoi vient de finir (ou c'est le début)
                        if n >= s.voice_cq_max.max(1) {
                            self.voice.cq = None;
                            self.toast("Appel automatique terminé");
                        } else if n == 0 {
                            self.voice.cq = Some((slot, None, 1));
                            self.voice_play(slot, true);
                        } else {
                            self.voice.cq = Some((slot, Some(Instant::now() + Duration::from_secs(s.voice_cq_wait as u64)), n));
                        }
                    }
                    Some(t) if Instant::now() >= t => {
                        self.voice.cq = Some((slot, None, n + 1));
                        self.voice_play(slot, true);
                    }
                    _ => {}
                }
            }
        }
        let rec_active = self.voice.rec.as_ref().map(|r| r.slot);
        let busy = self.voice.busy.lock().unwrap();
        let (what, started, secs, msg) = (busy.what, busy.started, busy.secs, busy.msg.clone());
        drop(busy);
        if what.is_some() || rec_active.is_some() || self.voice.cq.is_some() {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        let model = crate::cat::model(&s.cat_model);
        let rig_mem = s.rig_backend == "cat" && matches!(model.proto, crate::cat::Proto::YaesuNew | crate::cat::Proto::Icom);
        let mut open = true;
        let mut ns = s.clone();
        let mut act: Option<(usize, u8)> = None; // 0 rec, 1 stop rec, 2 écouter, 3 émettre, 4 cq, 5 importer
        let mut stop_all = false;
        egui::Window::new(crate::i18n::tr("🔊 Messages vocaux")).open(&mut open).default_size([720.0, 440.0]).resizable(true).default_rect(crate::theme::full_rect()).show(ctx, |ui| {
            ui.set_min_height(crate::theme::full_rect().height() - 70.0);
            ui.label(RichText::new(crate::i18n::tr("Enregistrez vos appels au micro du PC, puis émettez-les sur le poste : le PTT passe par le CAT et le son par la sortie audio du poste (comme pour le FT8).")).color(theme::MUTED()));
            ui.add_space(4.0);
            egui::Grid::new("voix").num_columns(5).spacing([8.0, 6.0]).show(ui, |ui| {
                for i in 0..SLOTS {
                    ui.label(RichText::new(crate::i18n::tr(format!("{}", i + 1))).strong().color(theme::CYAN()));
                    ui.add_sized([150.0, 22.0], egui::TextEdit::singleline(&mut names[i]));
                    let len = self.voice.lens[i];
                    if rec_active == Some(i) {
                        let t = self.voice.rec.as_ref().map(|r| r.started.elapsed().as_secs()).unwrap_or(0);
                        if ui.add(egui::Button::new(RichText::new(crate::i18n::tr(format!("■ Arrêter ({t} s)"))).color(theme::RED()))).clicked() {
                            act = Some((i, 1));
                        }
                    } else if ui.add_enabled(rec_active.is_none() && what.is_none(), egui::Button::new(crate::i18n::tr("● Enregistrer"))).on_hover_text(crate::i18n::tr("Parlez dans le micro du PC, puis Arrêter. 90 s au plus.")).clicked() {
                        act = Some((i, 0));
                    }
                    let can = len.is_some() && rec_active.is_none() && what.is_none();
                    ui.horizontal(|ui| {
                        if ui.add_enabled(can, egui::Button::new(crate::i18n::tr("▶ Écouter"))).on_hover_text(crate::i18n::tr("Sur les haut-parleurs du PC, sans émettre")).clicked() {
                            act = Some((i, 2));
                        }
                        let tx = ui.add_enabled(can, egui::Button::new(RichText::new(crate::i18n::tr("Émettre")).strong()));
                        if tx.clicked() {
                            act = Some((i, 3));
                        }
                        if ui.add_enabled(can && self.voice.cq.is_none(), egui::Button::new(crate::i18n::tr("⟳ Appel auto"))).on_hover_text(crate::i18n::tr("Émet, écoute, réémet… (réglages en bas)")).clicked() {
                            act = Some((i, 4));
                        }
                        if ui.add_enabled(rec_active.is_none() && what.is_none(), egui::Button::new(crate::i18n::tr("WAV…"))).on_hover_text(crate::i18n::tr("Importer un fichier WAV")).clicked() {
                            act = Some((i, 5));
                        }
                    });
                    let txt = match (what, len) {
                        (Some((k, tx)), _) if k == i => {
                            let el = started.map(|t| t.elapsed().as_secs_f32()).unwrap_or(0.0).min(secs);
                            RichText::new(crate::i18n::tr(format!("{} {:.0}/{:.0} s", if tx { "● émission" } else { "écoute" }, el, secs))).color(if tx { theme::RED() } else { theme::GREEN() })
                        }
                        (_, Some(l)) => RichText::new(crate::i18n::tr(format!("{l:.1} s"))).color(theme::MUTED()),
                        _ => RichText::new(crate::i18n::tr("vide")).color(theme::MUTED()),
                    };
                    ui.label(txt);
                    ui.end_row();
                }
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let stop_btn = egui::Button::new(RichText::new(crate::i18n::tr("■ Stop")).strong().color(theme::tint(egui::Color32::WHITE))).fill(theme::RED());
                if ui.add_enabled(what.is_some() || self.voice.cq.is_some(), stop_btn).clicked() {
                    stop_all = true;
                }
                if let Some((slot, next, n)) = self.voice.cq {
                    let wait = next.map(|t| t.saturating_duration_since(Instant::now()).as_secs()).unwrap_or(0);
                    ui.label(RichText::new(crate::i18n::tr(format!("Appel auto « {} » : envoi {n}/{}{}", names[slot], s.voice_cq_max.max(1), if next.is_some() { format!(", écoute encore {wait} s") } else { String::new() }))).color(theme::AMBER()));
                }
                if !msg.is_empty() {
                    ui.label(RichText::new(crate::i18n::tr(&msg)).color(theme::AMBER()));
                }
            });
            ui.separator();
            egui::Grid::new("voixr").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                ui.label(crate::i18n::tr("Micro du PC"));
                egui::ComboBox::from_id_salt("vmic").width(300.0).selected_text(crate::i18n::tr(if ns.voice_mic.is_empty() { "micro par défaut" } else { ns.voice_mic.as_str() })).show_ui(ui, |ui| {
                    ui.selectable_value(&mut ns.voice_mic, String::new(), crate::i18n::tr("micro par défaut"));
                    for d in &self.voice.ins {
                        ui.selectable_value(&mut ns.voice_mic, d.clone(), crate::i18n::tr(d));
                    }
                });
                ui.end_row();
                ui.label(crate::i18n::tr("Sortie vers le poste"));
                egui::ComboBox::from_id_salt("vout").width(300.0).selected_text(crate::i18n::tr(if ns.dig_out.is_empty() { "sortie par défaut" } else { ns.dig_out.as_str() })).show_ui(ui, |ui| {
                    ui.selectable_value(&mut ns.dig_out, String::new(), crate::i18n::tr("sortie par défaut"));
                    for o in &self.voice.outs {
                        ui.selectable_value(&mut ns.dig_out, o.clone(), crate::i18n::tr(o));
                    }
                });
                ui.end_row();
                ui.label(crate::i18n::tr("Niveau d'émission"));
                ui.add(egui::Slider::new(&mut ns.voice_level, 0.05..=1.0).show_value(false));
                ui.end_row();
                ui.label(crate::i18n::tr("Appel auto"));
                ui.horizontal(|ui| {
                    ui.label(crate::i18n::tr("écoute"));
                    ui.add(egui::DragValue::new(&mut ns.voice_cq_wait).range(2..=120).suffix(" s"));
                    ui.label(crate::i18n::tr("entre deux appels,"));
                    ui.add(egui::DragValue::new(&mut ns.voice_cq_max).range(1..=50));
                    ui.label(crate::i18n::tr("appels au plus"));
                });
                ui.end_row();
            });
            ui.label(RichText::new(crate::i18n::tr("Sortie vers le poste : le codec USB du poste (« USB Audio CODEC »). Réglez le niveau pour que l'ALC bouge à peine, et le poste en mode BLU ou FM avec l'entrée audio USB (DATA / USB MOD).")).small().color(theme::MUTED()));
            if rig_mem {
                ui.separator();
                ui.horizontal(|ui| {
                    ui.label(RichText::new(crate::i18n::tr("Mémoires vocales du poste")).strong());
                    let n = if model.proto == crate::cat::Proto::Icom { 8 } else { 5 };
                    for k in 1..=n {
                        if ui.button(crate::i18n::tr(format!("{k}"))).on_hover_text(crate::i18n::tr("Le poste émet sa mémoire vocale (enregistrée dans le poste)")).clicked() {
                            self.shared.rig_cmd(RigCmd::VoiceMem(k));
                        }
                    }
                    if ui.button(crate::i18n::tr("Stop")).clicked() {
                        self.shared.rig_cmd(RigCmd::VoiceMem(0));
                    }
                });
            }
        });
        if names != s.voice_names {
            ns.voice_names = names.clone();
        }
        if ns != s {
            ns.save();
            *self.shared.settings.write().unwrap() = ns.clone();
        }
        if stop_all {
            self.voice_stop();
        }
        match act {
            Some((i, 0)) => match start_rec(&ns.voice_mic, i) {
                Ok(r) => self.voice.rec = Some(r),
                Err(e) => self.toast(e),
            },
            Some((i, 1)) => {
                if let Some(r) = self.voice.rec.take() {
                    let x = tidy(&r.buf.lock().unwrap(), r.rate);
                    if x.is_empty() {
                        self.toast("Rien entendu : vérifiez le micro choisi");
                    } else if let Err(e) = write_wav(&slot_path(i), &x, r.rate) {
                        self.toast(format!("Enregistrement impossible : {e}"));
                    } else {
                        self.toast(format!("Message {} enregistré ({:.1} s)", i + 1, x.len() as f32 / r.rate as f32));
                    }
                    self.voice.lens_at = None;
                }
            }
            Some((i, 2)) => self.voice_play(i, false),
            Some((i, 3)) => self.voice_play(i, true),
            Some((i, 4)) => self.voice.cq = Some((i, None, 0)),
            Some((i, 5)) => {
                if let Some(p) = rfd::FileDialog::new().add_filter("WAV", &["wav", "WAV"]).pick_file() {
                    match std::fs::read(&p).map_err(|e| e.to_string()).and_then(|b| read_wav(&b)) {
                        Ok((x, r)) => {
                            let x = tidy(&x, r);
                            match write_wav(&slot_path(i), &x, r) {
                                Ok(_) => self.toast(format!("Message {} importé ({:.1} s)", i + 1, x.len() as f32 / r as f32)),
                                Err(e) => self.toast(format!("Import impossible : {e}")),
                            }
                        }
                        Err(e) => self.toast(format!("Import : {e}")),
                    }
                    self.voice.lens_at = None;
                }
            }
            _ => {}
        }
        if !open {
            self.voice.open = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wav_et_mise_en_forme() {
        let rate = 16000;
        let mut x = vec![0.0f32; 8000];
        x.extend((0..16000).map(|i| (i as f32 * 0.05).sin() * 0.3));
        x.extend(vec![0.0f32; 8000]);
        let y = tidy(&x, rate);
        // silences retirés (il reste 0,1 s de marge de chaque côté), crête ramenée à 0,9
        assert!((y.len() as i64 - 16000 - 3200).abs() < 50, "{}", y.len());
        let peak = y.iter().fold(0f32, |m, v| m.max(v.abs()));
        assert!((peak - 0.9).abs() < 0.01);
        let p = std::env::temp_dir().join("ondelog_test_voix.wav");
        write_wav(&p, &y, rate).unwrap();
        let (z, r) = read_wav(&std::fs::read(&p).unwrap()).unwrap();
        assert_eq!((r, z.len()), (rate, y.len()));
        assert!(z.iter().zip(&y).all(|(a, b)| (a - b).abs() < 1e-3));
        assert_eq!(resample(&z, 16000, 48000).len(), z.len() * 3);
        assert!(tidy(&[0.0; 100], rate).is_empty());
        assert!(read_wav(b"pas un wav").is_err());
    }
}

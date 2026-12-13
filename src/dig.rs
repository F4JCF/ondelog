//! Moteur FT8 / FT4 : créneaux UTC, réception (audio du poste ramené à 12 000 Hz, décodage à la fin
//! de chaque créneau), émission (PTT par le CAT et audio vers la carte son du poste) et séquence de QSO.
use crate::ft8::{self, Decode};
use crate::shared::Shared;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Fréquences de trafic usuelles (MHz, bande) : FT8 puis FT4
pub const FT8_FREQS: &[(&str, f64)] = &[
    ("160m", 1.840), ("80m", 3.573), ("60m", 5.357), ("40m", 7.074), ("30m", 10.136), ("20m", 14.074), ("17m", 18.100),
    ("15m", 21.074), ("12m", 24.915), ("10m", 28.074), ("6m", 50.313), ("2m", 144.174),
];
pub const FT4_FREQS: &[(&str, f64)] = &[
    ("80m", 3.575), ("40m", 7.0475), ("30m", 10.140), ("20m", 14.080), ("17m", 18.104), ("15m", 21.140), ("12m", 24.919),
    ("10m", 28.180), ("6m", 50.318), ("2m", 144.170),
];

pub fn period(ft4: bool) -> f64 {
    if ft4 {
        7.5
    } else {
        15.0
    }
}

pub fn now_secs() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0)
}

/// Début du créneau en cours (secondes Unix) et numéro de créneau dans la minute
pub fn slot_of(t: f64, ft4: bool) -> (f64, u64) {
    let p = period(ft4);
    let start = (t / p).floor() * p;
    (start, (start / p).round() as u64)
}

#[derive(Clone, Debug)]
pub struct Line {
    /// heure UTC du créneau (HHMMSS)
    pub utc: String,
    pub d: Decode,
    /// créneau pair (1er) ou impair (2e)
    pub odd: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Log {
    Rx(String),
    Tx(String),
    Info(String),
}

#[derive(Default)]
pub struct State {
    /// nombre d'émissions faites (pour compter les répétitions sans réponse)
    pub tx_seq: u64,
    pub ft4: bool,
    pub lines: Vec<Line>,
    /// nouvelles lignes depuis la dernière lecture par l'interface
    pub fresh: Vec<Line>,
    pub decoding: bool,
    pub last_decode: String,
    /// émission préparée : message et créneau impair
    pub tx_msg: String,
    pub tx_odd: bool,
    pub tx_enabled: bool,
    pub tx_freq: f32,
    pub transmitting: bool,
    pub level: f32,
    pub out_device: String,
    pub msg: String,
    pub log: Vec<Log>,
    /// échantillons reçus (fréquence de la carte), avec l'heure Unix de fin du dernier bloc
    pub rx: VecDeque<f32>,
    pub rx_rate: u32,
    pub rx_end: f64,
}

pub struct Engine {
    pub st: Arc<Mutex<State>>,
    pub run: Arc<AtomicBool>,
    stop_tx: Arc<AtomicBool>,
}

impl Engine {
    pub fn start(sh: Arc<Shared>, ft4: bool) -> Engine {
        let st = Arc::new(Mutex::new(State { ft4, tx_freq: 1500.0, level: 0.3, ..Default::default() }));
        let run = Arc::new(AtomicBool::new(true));
        let stop_tx = Arc::new(AtomicBool::new(false));
        // réception : abonnement à l'audio du poste
        {
            let (st, run, sh) = (st.clone(), run.clone(), sh.clone());
            std::thread::spawn(move || {
                let rx = crate::audio::subscribe();
                // essai sans poste : ONDELOG_DIGFILE = fichier brut 48 kHz s16 d'un créneau, rejoué en boucle à l'heure
                if let Some(file) = std::env::var("ONDELOG_DIGFILE").ok().and_then(|p| std::fs::read(p).ok()) {
                    let pcm: Vec<f32> = file.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]]) as f32 / 32768.0).collect();
                    let sr = 48000u32;
                    let mut pos = (now_secs() * sr as f64) as u64;
                    while run.load(Ordering::SeqCst) {
                        std::thread::sleep(Duration::from_millis(100));
                        let end = (now_secs() * sr as f64) as u64;
                        let p = period(st.lock().unwrap().ft4);
                        let slot = (p * sr as f64) as u64;
                        let mut g = st.lock().unwrap();
                        g.rx_rate = sr;
                        while pos < end {
                            let i = (pos % slot) as usize;
                            g.rx.push_back(pcm.get(i).copied().unwrap_or(0.0));
                            pos += 1;
                        }
                        while g.rx.len() > sr as usize * 20 {
                            g.rx.pop_front();
                        }
                        g.rx_end = end as f64 / sr as f64;
                    }
                    return;
                }
                while run.load(Ordering::SeqCst) {
                    match rx.recv_timeout(Duration::from_millis(500)) {
                        Ok((b, sr)) => {
                            let mut g = st.lock().unwrap();
                            if g.rx_rate != sr {
                                g.rx.clear();
                                g.rx_rate = sr;
                            }
                            g.rx.extend(b.iter());
                            let max = sr as usize * 20;
                            while g.rx.len() > max {
                                g.rx.pop_front();
                            }
                            g.rx_end = now_secs();
                        }
                        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                        Err(_) => break,
                    }
                }
                drop(sh);
            });
        }
        // horloge des créneaux : décodage à la fin, émission au début
        {
            let (st, run, stop_tx) = (st.clone(), run.clone(), stop_tx.clone());
            std::thread::spawn(move || {
                let mut last_slot = 0u64;
                let mut decoded_slot = 0u64;
                while run.load(Ordering::SeqCst) {
                    std::thread::sleep(Duration::from_millis(50));
                    let ft4 = st.lock().unwrap().ft4;
                    let t = now_secs();
                    let (start, n) = slot_of(t, ft4);
                    let p = period(ft4);
                    let into = t - start;
                    // début de créneau : émission éventuelle
                    if n != last_slot && into < 0.8 {
                        last_slot = n;
                        let (go, msg, f0, lvl, dev) = {
                            let g = st.lock().unwrap();
                            (g.tx_enabled && !g.tx_msg.is_empty() && (n % 2 == 1) == g.tx_odd, g.tx_msg.clone(), g.tx_freq, g.level, g.out_device.clone())
                        };
                        if go {
                            let (st2, sh2, stop2) = (st.clone(), sh.clone(), stop_tx.clone());
                            stop2.store(false, Ordering::SeqCst);
                            std::thread::spawn(move || transmit(&sh2, &st2, &stop2, &msg, ft4, f0, lvl, &dev, start));
                        }
                    }
                    // fin du créneau précédent : décodage (FT8 : 13,5 s de signal suffisent)
                    let ready = if ft4 { 6.3 } else { 13.9 };
                    if into >= ready && decoded_slot != n {
                        decoded_slot = n;
                        let (samples, rate, transmitting) = {
                            let g = st.lock().unwrap();
                            if g.rx_rate == 0 || g.rx.is_empty() {
                                (vec![], 0, g.transmitting)
                            } else {
                                // échantillons depuis le début du créneau
                                let back = ((g.rx_end - start) * g.rx_rate as f64) as usize;
                                let len = g.rx.len();
                                let from = len.saturating_sub(back);
                                (g.rx.range(from..).copied().collect::<Vec<f32>>(), g.rx_rate, g.transmitting)
                            }
                        };
                        if samples.is_empty() || rate == 0 || transmitting {
                            continue;
                        }
                        let st2 = st.clone();
                        let utc = chrono::DateTime::from_timestamp(start as i64, 0).map(|d| d.format("%H%M%S").to_string()).unwrap_or_default();
                        st2.lock().unwrap().decoding = true;
                        std::thread::spawn(move || {
                            let mut buf = resample(&samples, rate, ft8::SR);
                            buf.resize((p * ft8::SR as f64) as usize, 0.0);
                            let mut d = ft8::decode(&buf, ft4, 100.0, 3200.0);
                            d.sort_by(|a, b| a.freq.total_cmp(&b.freq));
                            let mut g = st2.lock().unwrap();
                            g.decoding = false;
                            g.last_decode = format!("{}:{}:{} : {} décodage{}", &utc[0..2], &utc[2..4], &utc[4..6], d.len(), if d.len() > 1 { "s" } else { "" });
                            for x in d {
                                let l = Line { utc: utc.clone(), d: x, odd: n % 2 == 1 };
                                g.fresh.push(l.clone());
                                g.lines.push(l);
                            }
                            let over = g.lines.len().saturating_sub(2000);
                            g.lines.drain(..over);
                        });
                    }
                }
            });
        }
        Engine { st, run, stop_tx }
    }

    pub fn halt_tx(&self) {
        self.stop_tx.store(true, Ordering::SeqCst);
        let mut g = self.st.lock().unwrap();
        g.tx_enabled = false;
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.run.store(false, Ordering::SeqCst);
        self.stop_tx.store(true, Ordering::SeqCst);
    }
}

/// Rééchantillonnage : passe-bas (sinc fenêtré) puis interpolation linéaire
pub fn resample(x: &[f32], from: u32, to: u32) -> Vec<f32> {
    if from == to {
        return x.to_vec();
    }
    let ratio = from as f64 / to as f64;
    let y: Vec<f32> = if ratio > 1.0 {
        let fc = 0.45 / ratio as f32; // coupure relative à la fréquence d'entrée
        let half = 24i32;
        let taps: Vec<f32> = (-half..=half)
            .map(|k| {
                let k = k as f32;
                let s = if k == 0.0 { 2.0 * fc } else { (2.0 * std::f32::consts::PI * fc * k).sin() / (std::f32::consts::PI * k) };
                let w = 0.42 + 0.5 * (std::f32::consts::PI * k / half as f32).cos() + 0.08 * (2.0 * std::f32::consts::PI * k / half as f32).cos();
                s * w
            })
            .collect();
        let n = x.len();
        let out_n = (n as f64 / ratio) as usize;
        (0..out_n)
            .map(|i| {
                let c = (i as f64 * ratio) as i64;
                let mut acc = 0.0f32;
                for (j, t) in taps.iter().enumerate() {
                    let idx = c + j as i64 - half as i64;
                    if idx >= 0 && (idx as usize) < n {
                        acc += t * x[idx as usize];
                    }
                }
                acc
            })
            .collect()
    } else {
        let out_n = (x.len() as f64 / ratio) as usize;
        (0..out_n)
            .map(|i| {
                let p = i as f64 * ratio;
                let k = p as usize;
                let f = (p - k as f64) as f32;
                let a = x.get(k).copied().unwrap_or(0.0);
                let b = x.get(k + 1).copied().unwrap_or(a);
                a + (b - a) * f
            })
            .collect()
    };
    y
}

pub fn output_devices() -> Vec<String> {
    cpal::default_host().output_devices().map(|it| it.filter_map(|d| d.name().ok()).collect()).unwrap_or_default()
}

#[allow(clippy::too_many_arguments)]
fn transmit(sh: &Arc<Shared>, st: &Arc<Mutex<State>>, stop: &AtomicBool, msg: &str, ft4: bool, f0: f32, level: f32, dev: &str, slot_start: f64) {
    let Some(tones) = ft8::encode(msg, ft4) else {
        st.lock().unwrap().msg = format!("Message impossible à coder : {msg}");
        return;
    };
    let host = cpal::default_host();
    let device = if dev.is_empty() {
        host.default_output_device()
    } else {
        host.output_devices().ok().and_then(|mut it| it.find(|d| d.name().map(|n| n == dev).unwrap_or(false)))
    };
    let Some(device) = device else {
        st.lock().unwrap().msg = "Sortie audio introuvable".into();
        return;
    };
    let Ok(conf) = device.default_output_config() else {
        st.lock().unwrap().msg = "Sortie audio : configuration impossible".into();
        return;
    };
    let rate = conf.sample_rate().0;
    let ch = conf.channels() as usize;
    let wave = ft8::synth(&tones, f0, ft4, rate);
    // départ à 0,5 s dans le créneau (FT8) / 0,5 s (FT4), comme WSJT-X
    // le PTT part au début du créneau ; le son à 0,45 s (la carte son ajoute ~50 ms) pour un DT proche de 0 chez les autres
    let start_at = slot_start + 0.45;
    sh.rig_cmd(crate::cat::RigCmd::Ptt(true));
    {
        let mut g = st.lock().unwrap();
        g.transmitting = true;
        g.tx_seq += 1;
        g.log.push(Log::Tx(msg.to_string()));
    }
    sh.ctx.request_repaint();
    while now_secs() < start_at && !stop.load(Ordering::SeqCst) {
        std::thread::sleep(Duration::from_millis(5));
    }
    let pos = Arc::new(Mutex::new(0usize));
    let wave = Arc::new(wave);
    let (w2, p2) = (wave.clone(), pos.clone());
    let lvl = level.clamp(0.0, 1.0);
    let err = |e: cpal::StreamError| eprintln!("audio sortie : {e}");
    let stream = match conf.sample_format() {
        cpal::SampleFormat::F32 => device.build_output_stream(
            &conf.clone().into(),
            move |d: &mut [f32], _: &_| {
                let mut p = p2.lock().unwrap();
                for fr in d.chunks_mut(ch) {
                    let v = w2.get(*p).copied().unwrap_or(0.0) * lvl;
                    *p += 1;
                    for s in fr.iter_mut() {
                        *s = v;
                    }
                }
            },
            err,
            None,
        ),
        cpal::SampleFormat::I16 => device.build_output_stream(
            &conf.clone().into(),
            move |d: &mut [i16], _: &_| {
                let mut p = p2.lock().unwrap();
                for fr in d.chunks_mut(ch) {
                    let v = (w2.get(*p).copied().unwrap_or(0.0) * lvl * 32767.0) as i16;
                    *p += 1;
                    for s in fr.iter_mut() {
                        *s = v;
                    }
                }
            },
            err,
            None,
        ),
        _ => {
            st.lock().unwrap().msg = "Format de sortie audio non géré".into();
            sh.rig_cmd(crate::cat::RigCmd::Ptt(false));
            st.lock().unwrap().transmitting = false;
            return;
        }
    };
    match stream {
        Ok(s) => {
            let _ = s.play();
            // garde-fou : jamais plus que la durée du message + 1,5 s (le PTT ne doit pas rester collé)
            let t0 = now_secs();
            let dur = wave.len() as f64 / rate as f64;
            let deadline = t0 + dur + 1.5;
            // la carte son remplit son tampon d'avance : on garde le PTT jusqu'à la fin réelle du message
            while !stop.load(Ordering::SeqCst) && now_secs() < deadline && (*pos.lock().unwrap() < wave.len() || now_secs() < t0 + dur + 0.1) {
                std::thread::sleep(Duration::from_millis(20));
            }
            drop(s);
        }
        Err(e) => st.lock().unwrap().msg = format!("Sortie audio : {e}"),
    }
    sh.rig_cmd(crate::cat::RigCmd::Ptt(false));
    st.lock().unwrap().transmitting = false;
    sh.ctx.request_repaint();
}

// --- messages et séquence de QSO --------------------------------------------------------------

/// Les six messages types pour un correspondant
pub fn standard_msgs(dx: &str, my: &str, grid: &str, rpt: i32, rrpt: bool) -> [String; 6] {
    let g4: String = grid.chars().take(4).collect::<String>().to_uppercase();
    let r = format!("{rpt:+03}");
    let _ = rrpt;
    [
        format!("{dx} {my} {g4}"),
        format!("{dx} {my} {r}"),
        format!("{dx} {my} R{r}"),
        format!("{dx} {my} RR73"),
        format!("{dx} {my} 73"),
        format!("CQ {my} {g4}"),
    ]
}

/// Lecture d'un message : (destinataire, émetteur, reste)
pub fn parts(text: &str) -> (String, String, String) {
    let w: Vec<&str> = text.split_whitespace().collect();
    match w.as_slice() {
        ["CQ", a, b, rest @ ..] if a.len() <= 4 && !a.chars().any(|c| c.is_ascii_digit()) => ("CQ".into(), b.to_string(), rest.join(" ")),
        ["CQ", b, rest @ ..] => ("CQ".into(), b.to_string(), rest.join(" ")),
        [a, b, rest @ ..] => (a.to_string(), b.to_string(), rest.join(" ")),
        _ => (String::new(), String::new(), text.to_string()),
    }
}

pub fn is_grid(s: &str) -> bool {
    let c: Vec<char> = s.chars().collect();
    c.len() == 4 && ('A'..='R').contains(&c[0]) && ('A'..='R').contains(&c[1]) && c[2].is_ascii_digit() && c[3].is_ascii_digit() && s != "RR73"
}

pub fn report_of(s: &str) -> Option<i32> {
    let t = s.trim_start_matches('R');
    if (t.starts_with('+') || t.starts_with('-')) && t.len() >= 2 {
        t.parse().ok()
    } else {
        None
    }
}

/// Réponse automatique à un message reçu qui nous est adressé.
/// Renvoie (index du message à émettre, QSO terminé à noter)
pub fn next_step(rest: &str) -> (Option<usize>, bool) {
    let r = rest.trim();
    if r == "RR73" || r == "RRR" {
        (Some(4), true) // 73
    } else if r == "73" {
        (None, true)
    } else if r.starts_with('R') && report_of(r).is_some() {
        (Some(3), true) // RR73
    } else if report_of(r).is_some() {
        (Some(2), false) // R-xx
    } else if is_grid(r) || r.is_empty() {
        (Some(1), false) // report
    } else {
        (None, false)
    }
}

/// Distance (km) entre deux locators
pub fn distance_km(a: &str, b: &str) -> Option<f64> {
    let (la1, lo1) = crate::solar::grid_to_latlon(a)?;
    let (la2, lo2) = crate::solar::grid_to_latlon(b)?;
    let (p1, p2) = (la1.to_radians(), la2.to_radians());
    let dl = (lo2 - lo1).to_radians();
    let c = (p1.sin() * p2.sin() + p1.cos() * p2.cos() * dl.cos()).clamp(-1.0, 1.0).acos();
    Some(c * 6371.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sequence() {
        assert_eq!(parts("CQ DX F4JCF JN33"), ("CQ".into(), "F4JCF".into(), "JN33".into()));
        assert_eq!(parts("CQ F4JCF JN33"), ("CQ".into(), "F4JCF".into(), "JN33".into()));
        assert_eq!(parts("F4JCF EA3XYZ -12"), ("F4JCF".into(), "EA3XYZ".into(), "-12".into()));
        assert_eq!(next_step("JN11"), (Some(1), false));
        assert_eq!(next_step("-12"), (Some(2), false));
        assert_eq!(next_step("R-08"), (Some(3), true));
        assert_eq!(next_step("RR73"), (Some(4), true));
        let m = standard_msgs("EA3XYZ", "F4JCF", "JN33MO", -7, false);
        assert_eq!(m[1], "EA3XYZ F4JCF -07");
        assert_eq!(m[2], "EA3XYZ F4JCF R-07");
        assert_eq!(m[5], "CQ F4JCF JN33");
        assert!((distance_km("JN33", "JN11").unwrap() - 450.0).abs() < 120.0);
        let x: Vec<f32> = (0..48000).map(|i| (i as f32 * 0.1).sin()).collect();
        assert_eq!(resample(&x, 48000, 12000).len(), 12000);
    }
}

//! CW au clavier et décodeur CW.
//!
//! Émission de deux façons :
//! - par le keyer du poste, en CAT (Icom 17h, Kenwood/Elecraft KY, Yaesu KM/KY, rigctld « b ») ;
//! - par une ligne DTR ou RTS d'un port série (manipulation comme Fldigi ou N1MM), sur le port
//!   du CAT lui-même ou sur un second port (port « Standard » des Yaesu).
//!
//! Le décodeur suit la note CW la plus forte de l'audio reçu, mesure son enveloppe, sépare
//! signal et bruit avec des niveaux suivis en continu (tient le QSB) et apprend la vitesse.
use crate::shared::Shared;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub const MORSE: &[(&str, &str)] = &[
    ("A", ".-"),
    ("B", "-..."),
    ("C", "-.-."),
    ("D", "-.."),
    ("E", "."),
    ("F", "..-."),
    ("G", "--."),
    ("H", "...."),
    ("I", ".."),
    ("J", ".---"),
    ("K", "-.-"),
    ("L", ".-.."),
    ("M", "--"),
    ("N", "-."),
    ("O", "---"),
    ("P", ".--."),
    ("Q", "--.-"),
    ("R", ".-."),
    ("S", "..."),
    ("T", "-"),
    ("U", "..-"),
    ("V", "...-"),
    ("W", ".--"),
    ("X", "-..-"),
    ("Y", "-.--"),
    ("Z", "--.."),
    ("0", "-----"),
    ("1", ".----"),
    ("2", "..---"),
    ("3", "...--"),
    ("4", "....-"),
    ("5", "....."),
    ("6", "-...."),
    ("7", "--..."),
    ("8", "---.."),
    ("9", "----."),
    (".", ".-.-.-"),
    (",", "--..--"),
    ("?", "..--.."),
    ("/", "-..-."),
    ("=", "-...-"),
    ("+", ".-.-."),
    ("-", "-....-"),
    ("(", "-.--."),
    (")", "-.--.-"),
    ("'", ".----."),
    (":", "---..."),
    ("@", ".--.-."),
    ("<AR>", ".-.-."),
    ("<SK>", "...-.-"),
    ("<BT>", "-...-"),
    ("<KN>", "-.--."),
    ("<AS>", ".-..."),
    ("<HH>", "........"),
];

fn code(tok: &str) -> Option<&'static str> {
    MORSE.iter().find(|(t, _)| *t == tok).map(|(_, c)| *c)
}

/// Découpe un texte en signes Morse : lettres, chiffres, ponctuation et prosignes <AR> <SK> <BT> <KN>…
/// Les accents sont retirés, les caractères inconnus ignorés ; " " sépare les mots.
pub fn tokens(text: &str) -> Vec<String> {
    let t: String = text
        .to_uppercase()
        .chars()
        .map(|c| match c {
            'À' | 'Â' | 'Ä' => 'A',
            'É' | 'È' | 'Ê' | 'Ë' => 'E',
            'Î' | 'Ï' => 'I',
            'Ô' | 'Ö' => 'O',
            'Ù' | 'Û' | 'Ü' => 'U',
            'Ç' => 'C',
            '\n' | '\t' => ' ',
            c => c,
        })
        .collect();
    let chars: Vec<char> = t.chars().collect();
    let mut out: Vec<String> = vec![];
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '<' && i + 3 < chars.len() && chars[i + 3] == '>' {
            let p: String = chars[i..i + 4].iter().collect();
            if code(&p).is_some() {
                out.push(p);
                i += 4;
                continue;
            }
        }
        if c == ' ' {
            if out.last().map(|l| l != " ").unwrap_or(false) {
                out.push(" ".into());
            }
        } else if code(&c.to_string()).is_some() {
            out.push(c.to_string());
        }
        i += 1;
    }
    while out.last().map(|l| l == " ").unwrap_or(false) {
        out.pop();
    }
    out
}

/// Texte normalisé (majuscules, signes connus seulement)
pub fn normalize(text: &str) -> String {
    tokens(text).concat()
}

/// Suite (appuyé, durée en points) de la manipulation d'un texte
pub fn elements(text: &str) -> Vec<(bool, u32)> {
    let mut out = vec![];
    let toks = tokens(text);
    for (i, tok) in toks.iter().enumerate() {
        if tok == " " {
            continue;
        }
        let c = code(tok).unwrap_or("");
        for (j, e) in c.chars().enumerate() {
            if j > 0 {
                out.push((false, 1));
            }
            out.push((true, if e == '.' { 1 } else { 3 }));
        }
        let next_space = toks.get(i + 1).map(|t| t == " ").unwrap_or(false);
        if i + 1 < toks.len() {
            out.push((false, if next_space { 7 } else { 3 }));
        }
    }
    out
}

/// Durée d'émission (méthode PARIS : un point dure 1,2 / wpm seconde)
pub fn duration(text: &str, wpm: u32) -> Duration {
    let dot = 1.2 / wpm.max(5) as f64;
    let units: u32 = elements(text).iter().map(|e| e.1).sum();
    Duration::from_secs_f64(units as f64 * dot)
}

#[derive(Clone, Copy, PartialEq)]
pub enum CwDialect {
    Plain,
    Icom,
    Kenwood,
    Elecraft,
    Yaesu,
}

/// Texte pour le keyer du poste : prosignes traduits dans la notation du constructeur
pub fn for_cat(text: &str, d: CwDialect) -> String {
    tokens(text)
        .iter()
        .map(|t| match (d, t.as_str()) {
            (CwDialect::Icom, p) if p.starts_with('<') => format!("^{}", p.get(1..3).unwrap_or("")),
            (CwDialect::Elecraft, "<KN>") => "(".into(),
            (CwDialect::Elecraft, "<AR>") => "+".into(),
            (CwDialect::Elecraft, "<BT>") => "=".into(),
            (CwDialect::Elecraft, "<AS>") => "%".into(),
            (CwDialect::Elecraft, "<SK>") => "*".into(),
            (_, "<AR>") => "+".into(),
            (_, "<BT>") => "=".into(),
            (_, "<KN>") => "(".into(),
            (_, p) if p.starts_with('<') => p.get(1..3).unwrap_or("").to_string(),
            (_, p) => p.to_string(),
        })
        .collect()
}

/// Valeurs des champs des messages programmables
#[derive(Default, Clone)]
pub struct MacroCtx {
    pub mycall: String,
    pub call: String,
    pub nr: String,
    pub rst: String,
    pub name: String,
    pub op: String,
}

pub fn expand(text: &str, c: &MacroCtx) -> String {
    text.replace("{MYCALL}", &c.mycall)
        .replace("{CALL}", &c.call)
        .replace("{NR}", &c.nr)
        .replace("{RST}", &c.rst)
        .replace("{NAME}", &c.name)
        .replace("{OP}", &c.op)
}

pub const DEFAULT_MACROS: [&str; 5] = [
    "CQ CQ CQ DE {MYCALL} {MYCALL} K",
    "{CALL} DE {MYCALL} TNX FER CALL UR RST {RST} {RST} <BT> OP {OP} <BT> HW? {CALL} DE {MYCALL} K",
    "{CALL} DE {MYCALL} TNX FER QSO 73 <SK>",
    "QRZ? DE {MYCALL} K",
    "TU 73 DE {MYCALL} <SK>",
];

/// Manière d'émettre
#[derive(Clone, PartialEq, Debug)]
pub enum Method {
    Cat,
    Line { port: String, rts: bool },
}

/// Manipulateur : un fil d'émission à la fois
#[derive(Default)]
pub struct Keyer {
    stop: Arc<AtomicBool>,
    busy: Arc<AtomicBool>,
    pub sending: Arc<std::sync::Mutex<String>>,
}

impl Keyer {
    pub fn busy(&self) -> bool {
        self.busy.load(Ordering::SeqCst)
    }

    pub fn stop(&self, sh: &Shared) {
        self.stop.store(true, Ordering::SeqCst);
        if self.busy() {
            sh.rig_cmd(crate::cat::RigCmd::CwStop);
        }
    }

    /// Lance l'émission ; renvoie une erreur si la ligne série ne s'ouvre pas
    pub fn send(
        &mut self,
        sh: Arc<Shared>,
        text: &str,
        wpm: u32,
        method: Method,
    ) -> Result<(), String> {
        let text = normalize(text);
        if text.is_empty() {
            return Ok(());
        }
        // on attend la fin d'un éventuel envoi précédent
        self.stop.store(true, Ordering::SeqCst);
        let t0 = Instant::now();
        while self.busy() && t0.elapsed() < Duration::from_millis(500) {
            std::thread::sleep(Duration::from_millis(5));
        }
        let stop = Arc::new(AtomicBool::new(false));
        self.stop = stop.clone();
        let busy = self.busy.clone();
        let sending = self.sending.clone();
        *sending.lock().unwrap() = text.clone();
        match method {
            Method::Cat => {
                busy.store(true, Ordering::SeqCst);
                std::thread::spawn(move || {
                    // morceaux d'au plus 24 caractères coupés entre les mots
                    let mut chunks: Vec<String> = vec![];
                    let mut cur = String::new();
                    for w in text.split(' ') {
                        if !cur.is_empty() && cur.len() + 1 + w.len() > 24 {
                            chunks.push(std::mem::take(&mut cur));
                        }
                        if !cur.is_empty() {
                            cur.push(' ');
                        }
                        cur.push_str(w);
                    }
                    if !cur.is_empty() {
                        chunks.push(cur);
                    }
                    for (i, c) in chunks.iter().enumerate() {
                        if stop.load(Ordering::SeqCst) {
                            break;
                        }
                        let piece = if i + 1 < chunks.len() {
                            format!("{c} ")
                        } else {
                            c.clone()
                        };
                        sh.rig_cmd(crate::cat::RigCmd::Cw(piece.clone()));
                        let end =
                            Instant::now() + duration(&piece, wpm) + Duration::from_millis(150);
                        while Instant::now() < end && !stop.load(Ordering::SeqCst) {
                            std::thread::sleep(Duration::from_millis(20));
                        }
                    }
                    sending.lock().unwrap().clear();
                    busy.store(false, Ordering::SeqCst);
                    sh.ctx.request_repaint();
                });
                Ok(())
            }
            Method::Line { port, rts } => {
                let mut dev = open_line(&sh, &port)?;
                busy.store(true, Ordering::SeqCst);
                std::thread::spawn(move || {
                    let dot = 1.2 / wpm.max(5) as f64;
                    let mut key = |down: bool| {
                        let _ = if rts {
                            dev.write_request_to_send(down)
                        } else {
                            dev.write_data_terminal_ready(down)
                        };
                    };
                    let mut t = Instant::now();
                    for (down, units) in elements(&text) {
                        if stop.load(Ordering::SeqCst) {
                            break;
                        }
                        key(down);
                        t += Duration::from_secs_f64(units as f64 * dot);
                        wait_until(t, &stop);
                    }
                    key(false);
                    sending.lock().unwrap().clear();
                    busy.store(false, Ordering::SeqCst);
                    sh.ctx.request_repaint();
                });
                Ok(())
            }
        }
    }
}

/// Ouvre la ligne de manipulation : le port du CAT déjà ouvert (partagé) ou un autre port série
fn open_line(sh: &Shared, port: &str) -> Result<Box<dyn serialport::SerialPort>, String> {
    if port.trim().is_empty() {
        return Err("choisissez le port série de la manipulation".into());
    }
    let same = sh.settings().rig_backend == "cat" && sh.settings().cat_port.trim().eq_ignore_ascii_case(port.trim());
    if same {
        return sh
            .cat_port
            .lock()
            .unwrap()
            .as_ref()
            .and_then(|p| p.try_clone().ok())
            .ok_or_else(|| "le port du CAT n'est pas ouvert".to_string());
    }
    let mut p = serialport::new(port.trim(), 9600)
        .timeout(Duration::from_millis(100))
        .open()
        .map_err(|e| format!("{port} : {e} (port déjà utilisé par un autre logiciel ?)"))?;
    let _ = p.write_data_terminal_ready(false);
    let _ = p.write_request_to_send(false);
    Ok(p)
}

impl Keyer {
    /// Essai de la ligne : clé baissée pendant 2 secondes (le poste doit passer en émission)
    pub fn test_line(&mut self, sh: Arc<Shared>, port: &str, rts: bool) -> Result<(), String> {
        if self.busy() {
            return Err("émission en cours".into());
        }
        let mut dev = open_line(&sh, port)?;
        let stop = Arc::new(AtomicBool::new(false));
        self.stop = stop.clone();
        let busy = self.busy.clone();
        busy.store(true, Ordering::SeqCst);
        *self.sending.lock().unwrap() = "(essai : clé baissée 2 s)".into();
        let sending = self.sending.clone();
        std::thread::spawn(move || {
            let mut key = |down: bool| {
                let _ = if rts { dev.write_request_to_send(down) } else { dev.write_data_terminal_ready(down) };
            };
            key(true);
            wait_until(Instant::now() + Duration::from_secs(2), &stop);
            key(false);
            sending.lock().unwrap().clear();
            busy.store(false, Ordering::SeqCst);
            sh.ctx.request_repaint();
        });
        Ok(())
    }
}

/// Attente précise : sommeil puis boucle active sur les 2 dernières millisecondes
fn wait_until(t: Instant, stop: &AtomicBool) {
    loop {
        let now = Instant::now();
        if now >= t || stop.load(Ordering::SeqCst) {
            return;
        }
        let left = t - now;
        if left > Duration::from_millis(3) {
            std::thread::sleep(left - Duration::from_millis(2));
        } else {
            std::hint::spin_loop();
        }
    }
}

// ------------------------------------------------------------------------------------------
// Décodeur

const STEP: f32 = 0.004; // pas d'analyse de l'enveloppe : 250 points par seconde

pub struct Decoder {
    pub auto: bool,
    /// note suivie (Hz)
    pub freq: f32,
    /// tonalité CW du poste, utilisée quand auto est faux
    pub pitch: f32,
    sr: u32,
    phase: f64,
    acc: (f32, f32, usize),
    spec_buf: Vec<f32>,
    psd: Vec<f32>,
    since_fft: usize,
    env: VecDeque<f32>,
    hist: VecDeque<f32>,
    hist_tick: u32,
    noise: f32,
    sig: f32,
    key: bool,
    run: f32,
    dit: f32,
    sym: String,
    char_done: bool,
    word_done: bool,
    pub level: f32,
    pub snr_db: f32,
}

impl Default for Decoder {
    fn default() -> Self {
        Decoder {
            auto: true,
            freq: 700.0,
            pitch: 700.0,
            sr: 0,
            phase: 0.0,
            acc: (0.0, 0.0, 0),
            spec_buf: vec![],
            psd: vec![],
            since_fft: 0,
            env: VecDeque::new(),
            hist: VecDeque::new(),
            hist_tick: 0,
            noise: 0.0,
            sig: 0.0,
            key: false,
            run: 0.0,
            dit: 0.06,
            sym: String::new(),
            char_done: true,
            word_done: true,
            level: 0.0,
            snr_db: 0.0,
        }
    }
}

const FFT_N: usize = 4096;

impl Decoder {
    pub fn wpm(&self) -> u32 {
        (1.2 / self.dit).round() as u32
    }

    pub fn reset(&mut self) {
        let (auto, pitch) = (self.auto, self.pitch);
        *self = Decoder {
            auto,
            pitch,
            ..Default::default()
        };
    }

    fn track_freq(&mut self, x: &[f32]) {
        self.spec_buf.extend_from_slice(x);
        self.since_fft += x.len();
        if self.spec_buf.len() > FFT_N {
            let cut = self.spec_buf.len() - FFT_N;
            self.spec_buf.drain(..cut);
        }
        if self.spec_buf.len() < FFT_N || self.since_fft < self.sr as usize / 4 {
            return;
        }
        self.since_fft = 0;
        use rustfft::{num_complex::Complex, FftPlanner};
        let fft = FftPlanner::<f32>::new().plan_fft_forward(FFT_N);
        let mut c: Vec<Complex<f32>> = self
            .spec_buf
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let w = 0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / FFT_N as f32).cos();
                Complex::new(s * w, 0.0)
            })
            .collect();
        fft.process(&mut c);
        let p: Vec<f32> = c[..FFT_N / 2].iter().map(|v| v.norm_sqr()).collect();
        if self.psd.len() != p.len() {
            self.psd = p;
        } else {
            for (a, b) in self.psd.iter_mut().zip(&p) {
                *a = *a * 0.85 + b * 0.15;
            }
        }
        if !self.auto {
            self.freq = self.pitch;
            return;
        }
        let bin_hz = self.sr as f32 / FFT_N as f32;
        let lo = (250.0 / bin_hz) as usize;
        let hi = ((1500.0 / bin_hz) as usize).min(self.psd.len() - 1);
        let (mut best, mut bv) = (lo, 0.0f32);
        for i in lo..hi {
            if self.psd[i] > bv {
                bv = self.psd[i];
                best = i;
            }
        }
        let mut sorted: Vec<f32> = self.psd[lo..hi].to_vec();
        sorted.sort_by(|a, b| a.total_cmp(b));
        let med = sorted[sorted.len() / 2].max(1e-12);
        // une note nettement au-dessus du bruit, et nettement plus forte que l'actuelle pour en changer
        let cur = self.psd[((self.freq / bin_hz) as usize).min(self.psd.len() - 1)];
        if bv > med * 8.0 && (bv > cur * 2.0 || (best as f32 * bin_hz - self.freq).abs() < 30.0) {
            // interpolation parabolique du pic
            let (a, b, c) = (
                self.psd[best - 1].max(1e-12),
                bv,
                self.psd[best + 1].max(1e-12),
            );
            let d = 0.5 * (a - c) / (a - 2.0 * b + c);
            let f = (best as f32 + if d.is_finite() { d } else { 0.0 }) * bin_hz;
            if (f - self.freq).abs() > 15.0 {
                self.freq = f;
            }
        }
    }

    /// Reçoit des échantillons mono ; renvoie le texte nouvellement décodé
    pub fn feed(&mut self, x: &[f32], sr: u32) -> String {
        if sr != self.sr {
            self.reset();
            self.sr = sr;
        }
        self.track_freq(x);
        let step = ((sr as f32 * STEP) as usize).max(1);
        let w = 2.0 * std::f64::consts::PI * self.freq as f64 / sr as f64;
        let mut out = String::new();
        for &s in x {
            self.phase = (self.phase + w) % (2.0 * std::f64::consts::PI);
            let (c, si) = (self.phase.cos() as f32, self.phase.sin() as f32);
            self.acc.0 += s * c;
            self.acc.1 += s * si;
            self.acc.2 += 1;
            if self.acc.2 >= step {
                let m = (self.acc.0 * self.acc.0 + self.acc.1 * self.acc.1).sqrt() / step as f32;
                self.acc = (0.0, 0.0, 0);
                if let Some(t) = self.env_point(m) {
                    out.push_str(&t);
                }
            }
        }
        out
    }

    fn env_point(&mut self, m: f32) -> Option<String> {
        // filtre adapté à la vitesse : moyenne glissante sur ~ 0,5 point
        let n = ((self.dit * 0.5 / STEP).round() as usize).clamp(2, 40);
        self.env.push_back(m);
        while self.env.len() > n {
            self.env.pop_front();
        }
        let v = self.env.iter().sum::<f32>() / self.env.len() as f32;
        // niveaux du bruit et du signal : centiles de l'enveloppe sur les 2 dernières secondes (tient le QSB)
        self.hist.push_back(v);
        while self.hist.len() > (2.0 / STEP) as usize {
            self.hist.pop_front();
        }
        self.hist_tick += 1;
        if self.hist_tick >= 25 || self.noise == 0.0 {
            self.hist_tick = 0;
            let mut h: Vec<f32> = self.hist.iter().copied().collect();
            h.sort_by(|a, b| a.total_cmp(b));
            let pct = |q: f32| h[((h.len() - 1) as f32 * q) as usize];
            self.noise = pct(0.25).max(1e-9);
            self.sig = pct(0.97).max(self.noise * 1.01);
        }
        self.snr_db = 20.0 * (self.sig / self.noise).log10();
        let gate = self.snr_db > 10.0 && self.hist.len() > 100;
        let rel = ((v - self.noise) / (self.sig - self.noise).max(1e-9)).clamp(0.0, 1.0);
        self.level = if gate { rel } else { rel * 0.3 };
        let new_key = gate && if self.key { rel > 0.35 } else { rel > 0.6 };
        self.run += STEP;
        let mut out = String::new();
        if new_key != self.key {
            let d = self.run;
            if self.key {
                self.mark(d);
            } else {
                self.space(d, &mut out);
            }
            self.key = new_key;
            self.run = 0.0;
        } else if !self.key {
            // silence prolongé : on termine la lettre puis le mot
            if !self.char_done && self.run > 2.5 * self.dit {
                self.flush_char(&mut out);
            }
            if !self.word_done && self.run > 6.0 * self.dit {
                out.push(' ');
                self.word_done = true;
            }
        }
        (!out.is_empty()).then_some(out)
    }

    fn mark(&mut self, d: f32) {
        if d < self.dit * 0.3 {
            return; // parasite
        }
        if d < 2.0 * self.dit {
            self.sym.push('.');
            self.dit += (d - self.dit) * 0.25;
        } else {
            self.sym.push('-');
            self.dit += (d / 3.0 - self.dit) * 0.25;
        }
        self.dit = self.dit.clamp(0.024, 0.24); // 5 à 50 mots/min
        self.char_done = false;
        self.word_done = false;
    }

    fn space(&mut self, d: f32, out: &mut String) {
        if d > 2.0 * self.dit && !self.char_done {
            self.flush_char(out);
        }
        if d > 5.0 * self.dit && !self.word_done {
            out.push(' ');
            self.word_done = true;
        }
    }

    fn flush_char(&mut self, out: &mut String) {
        if self.sym.is_empty() {
            self.char_done = true;
            return;
        }
        let ch = MORSE
            .iter()
            .find(|(_, c)| *c == self.sym)
            .map(|(t, _)| *t)
            .unwrap_or("*");
        // <KN> et ( ont le même code : on affiche la forme radio
        out.push_str(if ch == "(" {
            "<KN>"
        } else if ch == "=" {
            "<BT>"
        } else if ch == "+" {
            "<AR>"
        } else {
            ch
        });
        self.sym.clear();
        self.char_done = true;
    }
}

/// Est-ce un indicatif plausible ? (pour le double-clic sur le texte décodé)
pub fn looks_like_call(w: &str) -> bool {
    let w = w.trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '/');
    let has_digit = w.chars().any(|c| c.is_ascii_digit());
    let has_alpha = w.chars().any(|c| c.is_ascii_alphabetic());
    (3..=12).contains(&w.len())
        && has_digit
        && has_alpha
        && w.chars().all(|c| c.is_ascii_alphanumeric() || c == '/')
}

#[cfg(test)]
mod tests {
    use super::*;

    /// fabrique l'audio d'un texte CW, avec du bruit
    fn synth(text: &str, wpm: u32, sr: u32, f: f32, noise: f32) -> Vec<f32> {
        let dot = 1.2 / wpm as f32;
        let mut out = vec![0.0f32; (sr as f32 * 0.8) as usize];
        let mut seed = 12345u32;
        let mut rnd = || {
            seed = seed.wrapping_mul(1103515245).wrapping_add(12345);
            (seed >> 16) as f32 / 32768.0 - 1.0
        };
        for (down, u) in elements(text) {
            let n = (u as f32 * dot * sr as f32) as usize;
            for _ in 0..n {
                let t = out.len() as f32 / sr as f32;
                out.push(if down {
                    0.5 * (2.0 * std::f32::consts::PI * f * t).sin()
                } else {
                    0.0
                });
            }
        }
        out.extend(std::iter::repeat_n(0.0, sr as usize));
        for s in out.iter_mut() {
            *s += noise * rnd();
        }
        out
    }

    #[test]
    fn text_and_timing() {
        assert_eq!(normalize("cq de f4jcf <bt> é"), "CQ DE F4JCF <BT> E");
        // PARIS = 50 points
        assert_eq!(elements("PARIS").iter().map(|e| e.1).sum::<u32>() + 7, 50);
        assert_eq!(for_cat("73 <SK>", CwDialect::Icom), "73 ^SK");
        assert_eq!(for_cat("599 <BT>", CwDialect::Kenwood), "599 =");
        let c = MacroCtx {
            mycall: "F4JCF".into(),
            call: "F4JCD".into(),
            ..Default::default()
        };
        assert_eq!(expand("{CALL} DE {MYCALL}", &c), "F4JCD DE F4JCF");
        assert!(
            looks_like_call("EA/F4JCF")
                && looks_like_call("F4JCD,")
                && !looks_like_call("599")
                && !looks_like_call("TNX")
        );
    }

    #[test]
    fn decode() {
        for (wpm, f, noise) in [(20, 700.0, 0.05), (28, 550.0, 0.15), (14, 820.0, 0.1)] {
            let sr = 12000;
            let txt = "CQ CQ DE F4JCF F4JCF K";
            let audio = synth(txt, wpm, sr, f, noise);
            let mut d = Decoder::default();
            let mut got = String::new();
            for ch in audio.chunks(480) {
                got.push_str(&d.feed(ch, sr));
            }
            let got = got.trim().to_string();
            assert!(got.ends_with("DE F4JCF F4JCF K"), "{wpm} wpm : {got:?}");
            assert!(
                (d.wpm() as i32 - wpm as i32).abs() <= 3,
                "vitesse {} pour {wpm}",
                d.wpm()
            );
        }
        // bruit seul : rien (ou presque) ne doit sortir
        let noise = synth("", 20, 12000, 700.0, 0.3);
        let noise: Vec<f32> = noise.iter().cycle().take(12000 * 20).copied().collect();
        let mut d = Decoder::default();
        let mut got = String::new();
        for ch in noise.chunks(480) {
            got.push_str(&d.feed(ch, 12000));
        }
        assert!(got.trim().len() <= 3, "bruit décodé : {got:?}");
    }
}

#[cfg(test)]
mod file_test {
    #[test]
    #[ignore]
    fn decode_file() {
        let b = std::fs::read(std::env::var("CWFILE").unwrap()).unwrap();
        let x: Vec<f32> = b
            .chunks(2)
            .map(|c| i16::from_le_bytes([c[0], c[1]]) as f32 / 32768.0)
            .collect();
        let mut d = super::Decoder::default();
        let mut got = String::new();
        for ch in x.chunks(1024).take(48000 * 30 / 1024) {
            got.push_str(&d.feed(ch, 48000));
        }
        println!("{} Hz {} wpm : {got}", d.freq, d.wpm());
    }
}

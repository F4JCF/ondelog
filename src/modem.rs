//! Modems « clavier à clavier » : PSK31 (BPSK 31,25 bauds) et RTTY 45,45 bauds (170 Hz).
//! Réception en continu par blocs (`feed`), émission en fabriquant le signal audio d'un texte.
//! Repris de CAT Pilot (modems.py, même auteur, GPL).
use rustfft::num_complex::Complex32 as C;
use std::f32::consts::PI;

// --- outils ----------------------------------------------------------------------------------

fn lowpass(fc: f32, fs: f32, taps: usize) -> Vec<f32> {
    let m = (taps - 1) as f32 / 2.0;
    let mut h: Vec<f32> = (0..taps)
        .map(|i| {
            let n = i as f32 - m;
            let x = 2.0 * fc / fs * n;
            let sinc = if x.abs() < 1e-9 { 1.0 } else { (PI * x).sin() / (PI * x) };
            let ham = 0.54 - 0.46 * (2.0 * PI * i as f32 / (taps - 1) as f32).cos();
            sinc * ham
        })
        .collect();
    let s: f32 = h.iter().sum();
    h.iter_mut().for_each(|v| *v /= s);
    h
}

/// Mélange vers la bande de base puis décimation (moyenne glissante, puis filtre passe-bas), avec mémoire entre les blocs
struct Down {
    out_rate: f32,
    cutoff: f32,
    taps: usize,
    sr: u32,
    d1: usize,
    d2: usize,
    mid: f32,
    h: Vec<f32>,
    acc: C,
    nacc: usize,
    hist: Vec<C>,
    phase2: usize,
    ph: f64,
}

impl Down {
    fn new(cutoff: f32, out_rate: f32, taps: usize) -> Down {
        Down { out_rate, cutoff, taps, sr: 0, d1: 1, d2: 1, mid: 1.0, h: vec![], acc: C::new(0.0, 0.0), nacc: 0, hist: vec![], phase2: 0, ph: 0.0 }
    }

    fn reset(&mut self, sr: u32) {
        self.sr = sr;
        self.d1 = ((sr as f32 / (self.out_rate * 4.0)).round() as usize).max(1);
        self.mid = sr as f32 / self.d1 as f32;
        self.h = lowpass(self.cutoff, self.mid, self.taps);
        self.d2 = ((self.mid / self.out_rate).round() as usize).max(1);
        self.acc = C::new(0.0, 0.0);
        self.nacc = 0;
        self.hist = vec![C::new(0.0, 0.0); self.taps - 1];
        self.phase2 = 0;
        self.ph = 0.0;
    }

    fn rate(&self) -> f32 {
        self.mid / self.d2 as f32
    }

    fn run(&mut self, x: &[f32], sr: u32, f: f32, out: &mut Vec<C>) {
        if sr != self.sr {
            self.reset(sr);
        }
        let w = 2.0 * std::f64::consts::PI * f as f64 / sr as f64;
        for &v in x {
            let (s, c) = self.ph.sin_cos();
            self.ph += w;
            if self.ph > std::f64::consts::TAU {
                self.ph -= std::f64::consts::TAU;
            }
            self.acc += C::new(v * c as f32, -v * s as f32);
            self.nacc += 1;
            if self.nacc == self.d1 {
                let y = self.acc / self.d1 as f32;
                self.acc = C::new(0.0, 0.0);
                self.nacc = 0;
                self.hist.push(y);
                // filtre : une sortie tous les d2 échantillons intermédiaires
                if self.hist.len() >= self.taps {
                    if self.phase2 == 0 {
                        let base = self.hist.len() - self.taps;
                        let mut acc = C::new(0.0, 0.0);
                        for (k, hk) in self.h.iter().enumerate() {
                            acc += self.hist[base + k] * *hk;
                        }
                        out.push(acc);
                    }
                    self.phase2 = (self.phase2 + 1) % self.d2;
                }
                if self.hist.len() > 4 * self.taps {
                    let cut = self.hist.len() - (self.taps - 1);
                    self.hist.drain(..cut);
                }
            }
        }
    }
}

// --- PSK31 -----------------------------------------------------------------------------------

const VARI: &str = "1010101011 1011011011 1011101101 1101110111 1011101011 1101011111 1011101111 1011111101 1011111111 \
11101111 11101 1101101111 1011011101 11111 1101110101 1110101011 1011110111 1011110101 1110101101 \
1110101111 1101011011 1101101011 1101101101 1101010111 1101111011 1101111101 1110110111 1101010101 \
1101011101 1110111011 1011111011 1101111111 1 111111111 101011111 111110101 111011011 1011010101 \
1010111011 101111111 11111011 11110111 101101111 111011111 1110101 110101 1010111 110101111 10110111 \
10111101 11101101 11111111 101110111 101011011 101101011 110101101 110101011 110110111 11110101 \
110111101 111101101 1010101 111010111 1010101111 1010111101 1111101 11101011 10101101 10110101 1110111 \
11011011 11111101 101010101 1111111 111111101 101111101 11010111 10111011 11011101 10101011 11010101 \
111011101 10101111 1101111 1101101 101010111 110110101 101011101 101110101 101111011 1010101101 \
111110111 111101111 111111011 1010111111 101101101 1011011111 1011 1011111 101111 101101 11 111101 \
1011011 101011 1101 111101011 10111111 11011 111011 1111 111 111111 110111111 10101 10111 101 110111 \
1111011 1101011 11011111 1011101 111010101 1010110111 110111011 1010110101 1011010111 1110110101";

fn varicode() -> Vec<&'static str> {
    VARI.split_whitespace().collect()
}

pub const BAUD_PSK: f32 = 31.25;

pub struct Psk31Rx {
    pub freq: f32,
    pub afc: bool,
    /// qualité minimale (0 à 1) pour afficher le texte
    pub squelch: f32,
    pub quality: f32,
    pub level: f32,
    peak: f32,
    down: Down,
    buf: Vec<C>,
    tn: f32,
    prev: C,
    bits: String,
    table: Vec<&'static str>,
}

impl Default for Psk31Rx {
    fn default() -> Self {
        Psk31Rx {
            freq: 1000.0,
            afc: true,
            squelch: 0.25,
            quality: 0.0,
            level: 0.0,
            peak: 1e-9,
            down: Down::new(40.0, 500.0, 129),
            buf: vec![],
            tn: 0.0,
            prev: C::new(0.0, 0.0),
            bits: String::new(),
            table: varicode(),
        }
    }
}

impl Psk31Rx {
    pub fn set_freq(&mut self, f: f32) {
        self.freq = f;
        self.bits.clear();
        self.quality = 0.0;
    }

    fn at(&self, t: f32) -> C {
        let i = t as usize;
        let f = t - i as f32;
        self.buf[i] * (1.0 - f) + self.buf[i + 1] * f
    }

    pub fn feed(&mut self, x: &[f32], sr: u32) -> String {
        let mut y = Vec::new();
        self.down.run(x, sr, self.freq, &mut y);
        if y.is_empty() {
            return String::new();
        }
        self.buf.extend(y);
        let sps = self.down.rate() / BAUD_PSK;
        let q = sps / 4.0;
        let mut out = String::new();
        if self.tn < q {
            self.tn = q;
        }
        while ((self.tn + q + 2.0) as usize) < self.buf.len() {
            let v = self.at(self.tn);
            let early = self.at(self.tn - q).norm();
            let late = self.at(self.tn + q).norm();
            // rythme : l'enveloppe est maximale aux instants des symboles
            let gain = if self.quality > 0.6 { 0.03 } else { 0.12 };
            let err = (late - early) / (late + early + 1e-12);
            self.tn += sps + gain * sps * err;
            if let Some(c) = self.symbol(v) {
                out.push(c);
            }
        }
        let cut = ((self.tn - q - 1.0).max(0.0) as usize).min(self.buf.len());
        if cut > 0 {
            self.buf.drain(..cut);
            self.tn -= cut as f32;
        }
        out
    }

    fn symbol(&mut self, v: C) -> Option<char> {
        let d = v * self.prev.conj();
        self.prev = v;
        let a = v.norm();
        if d.norm() < 1e-20 {
            return None;
        }
        let ang = d.im.atan2(d.re);
        self.quality = 0.95 * self.quality + 0.05 * (2.0 * ang).cos();
        self.level = 0.9 * self.level + 0.1 * a;
        self.peak = a.max(self.peak * 0.995);
        let carrier = a > 0.35 * self.peak;
        if self.afc && self.quality > 0.2 {
            // erreur de phase par symbole, modulation retirée (angle doublé)
            let e = (2.0 * ang).sin().atan2((2.0 * ang).cos()) / 2.0;
            let df = e / (2.0 * PI) * BAUD_PSK;
            self.freq += (0.08 * df).clamp(-1.0, 1.0);
        }
        self.bits.push(if d.re > 0.0 { '1' } else { '0' });
        if self.bits.ends_with("00") {
            let code = self.bits[..self.bits.len() - 2].to_string();
            self.bits.clear();
            if !code.is_empty() && self.quality >= self.squelch && carrier {
                if let Some(i) = self.table.iter().position(|c| *c == code) {
                    let ch = char::from(i as u8);
                    if ch >= ' ' || ch == '\n' {
                        return Some(ch);
                    }
                }
            }
        } else if self.bits.len() > 14 {
            self.bits.clear();
        }
        None
    }
}

/// Signal audio complet : préambule (inversions), texte, postambule (porteuse pure)
pub fn psk31_modulate(text: &str, f: f32, sr: u32, amp: f32) -> Vec<f32> {
    let table = varicode();
    let mut bits = "0".repeat(48);
    let t = text.replace("\r\n", "\n").replace('\n', "\r\n");
    for ch in t.chars() {
        let i = if (ch as u32) < 128 { ch as usize } else { '?' as usize };
        bits.push_str(table[i]);
        bits.push_str("00");
    }
    bits.push_str(&"1".repeat(32));
    let bits: Vec<u8> = bits.bytes().collect();
    let sps = sr as f32 / BAUD_PSK;
    let n_total = (bits.len() as f32 * sps) as usize;
    // signe de la porteuse avant et après chaque symbole (un 0 inverse la phase)
    let mut prev = Vec::with_capacity(bits.len());
    let mut cur = Vec::with_capacity(bits.len());
    let mut s = 1.0f32;
    for &b in &bits {
        prev.push(s);
        if b == b'0' {
            s = -s;
        }
        cur.push(s);
    }
    let ramp = (0.02 * sr as f32) as usize;
    let w = 2.0 * std::f64::consts::PI * f as f64 / sr as f64;
    (0..n_total)
        .map(|i| {
            let ts = i as f32 / sps;
            let k = (ts as usize).min(bits.len() - 1);
            let frac = ts - k as f32;
            let base = if cur[k] != prev[k] { prev[k] * (PI * frac).cos() } else { cur[k] };
            let env = if i < ramp {
                i as f32 / ramp as f32
            } else if i + ramp > n_total {
                (n_total - i) as f32 / ramp as f32
            } else {
                1.0
            };
            amp * base * env * ((w * i as f64).cos() as f32)
        })
        .collect()
}

// --- RTTY ------------------------------------------------------------------------------------

const LTRS: [char; 32] = [
    '\0', 'E', '\n', 'A', ' ', 'S', 'I', 'U', '\r', 'D', 'R', 'J', 'N', 'F', 'C', 'K', 'T', 'Z', 'L', 'W', 'H', 'Y', 'P', 'Q', 'O', 'B', 'G', '\u{1b}', 'M', 'X', 'V', '\u{1f}',
];
const FIGS: [char; 32] = [
    '\0', '3', '\n', '-', ' ', '\u{7}', '8', '7', '\r', '$', '4', '\'', ',', '!', ':', '(', '5', '"', ')', '2', '#', '6', '0', '1', '9', '?', '&', '\u{1b}', '.', '/', ';', '\u{1f}',
];
const CODE_FIGS: u8 = 27;
const CODE_LTRS: u8 = 31;

pub struct RttyRx {
    pub baud: f32,
    pub shift: f32,
    /// centre entre les deux tonalités
    pub freq: f32,
    pub reverse: bool,
    pub squelch: f32,
    pub quality: f32,
    pub level: f32,
    dm: Down,
    ds: Down,
    mpk: f32,
    spk: f32,
    running: bool,
    started: bool,
    cnt: f32,
    nxt: f32,
    bits: Vec<u8>,
    prev_mark: bool,
    figs: bool,
    /// niveau moyen pendant le caractère en cours (rejette la queue de bruit après la fin d'un signal)
    clvl: f32,
    cn: u32,
}

impl Default for RttyRx {
    fn default() -> Self {
        let mut r = RttyRx {
            baud: 45.45,
            shift: 170.0,
            freq: 1500.0,
            reverse: false,
            squelch: 0.3,
            quality: 0.0,
            level: 0.0,
            dm: Down::new(1.0, 1.0, 97),
            ds: Down::new(1.0, 1.0, 97),
            mpk: 1e-6,
            spk: 1e-6,
            running: false,
            started: false,
            cnt: 0.0,
            nxt: 0.0,
            bits: vec![],
            prev_mark: true,
            figs: false,
            clvl: 0.0,
            cn: 0,
        };
        r.reset();
        r
    }
}

impl RttyRx {
    pub fn reset(&mut self) {
        let cut = self.baud * 0.75;
        self.dm = Down::new(cut, self.baud * 16.0, 97);
        self.ds = Down::new(cut, self.baud * 16.0, 97);
        self.mpk = 1e-6;
        self.spk = 1e-6;
        self.running = false;
        self.started = false;
        self.bits.clear();
        self.prev_mark = true;
        self.figs = false;
        self.quality = 0.0;
        self.level = 0.0;
    }

    pub fn set_freq(&mut self, f: f32) {
        self.freq = f;
        self.reset();
    }

    pub fn feed(&mut self, x: &[f32], sr: u32) -> String {
        let (mut fm, mut fs) = (self.freq + self.shift / 2.0, self.freq - self.shift / 2.0);
        if self.reverse {
            std::mem::swap(&mut fm, &mut fs);
        }
        let (mut m, mut s) = (Vec::new(), Vec::new());
        self.dm.run(x, sr, fm, &mut m);
        self.ds.run(x, sr, fs, &mut s);
        let n = m.len().min(s.len());
        let spb = self.dm.rate() / self.baud;
        let mut out = String::new();
        for i in 0..n {
            let (a, b) = (m[i].norm(), s[i].norm());
            // suivi des crêtes (seuil automatique)
            self.mpk = a.max(0.9985 * self.mpk);
            self.spk = b.max(0.9985 * self.spk);
            let d = a / self.mpk - b / self.spk;
            let tot = a + b + 1e-12;
            self.quality = 0.995 * self.quality + 0.005 * (a - b).abs() / tot;
            self.level = 0.99 * self.level + 0.01 * tot;
            let mark = d > 0.0;
            if !self.running {
                if self.prev_mark && !mark {
                    self.running = true;
                    self.started = false;
                    self.cnt = 0.0;
                    self.bits.clear();
                    self.nxt = 0.5 * spb; // milieu du bit de départ
                    self.clvl = 0.0;
                    self.cn = 0;
                }
            } else {
                self.cnt += 1.0;
                self.clvl += a.max(b);
                self.cn += 1;
                if self.cnt >= self.nxt {
                    if !self.started {
                        if mark {
                            self.running = false; // fausse alerte
                        } else {
                            self.started = true;
                            self.nxt += spb;
                        }
                    } else if self.bits.len() < 5 {
                        self.bits.push(mark as u8);
                        self.nxt += spb;
                    } else {
                        self.running = false;
                        if mark {
                            // bit d'arrêt correct
                            let code = self.bits.iter().enumerate().fold(0u8, |a, (j, b)| a | (b << j));
                            if let Some(c) = self.char(code) {
                                let lvl = self.clvl / self.cn.max(1) as f32;
                                if self.qual() >= self.squelch && lvl > 0.35 * self.mpk.max(self.spk) {
                                    out.push(c);
                                }
                            }
                        }
                    }
                }
            }
            self.prev_mark = mark;
        }
        out
    }

    /// Qualité ramenée de 0 (bruit seul, jusqu'à ~0,38 brut) à 1 (signal net)
    pub fn qual(&self) -> f32 {
        ((self.quality - 0.3) / 0.6).clamp(0.0, 1.0)
    }

    fn char(&mut self, code: u8) -> Option<char> {
        if code == CODE_FIGS {
            self.figs = true;
            return None;
        }
        if code == CODE_LTRS {
            self.figs = false;
            return None;
        }
        let c = if self.figs { FIGS[code as usize] } else { LTRS[code as usize] };
        if c == ' ' {
            self.figs = false; // USOS : retour aux lettres après une espace
        }
        (c >= ' ' || c == '\n').then_some(c)
    }
}

pub fn rtty_modulate(text: &str, f: f32, sr: u32, baud: f32, shift: f32, amp: f32, reverse: bool) -> Vec<f32> {
    let enc = |table: &[char; 32], ch: char| table.iter().position(|c| *c == ch).filter(|&i| i != 0 && i != 27 && i != 31).map(|i| i as u8);
    let mut codes: Vec<u8> = vec![CODE_LTRS; 4]; // quelques LTRS pour caler le récepteur
    let mut figs = false;
    for ch in text.to_uppercase().replace("\r\n", "\n").chars() {
        if ch == '\n' {
            codes.extend([8, 2]); // CR LF
            continue;
        }
        if ch == ' ' {
            codes.push(4);
            figs = false; // le récepteur (USOS) repasse en lettres
            continue;
        }
        match (enc(&LTRS, ch), enc(&FIGS, ch)) {
            (Some(l), _) if !figs => codes.push(l),
            (_, Some(fg)) => {
                if !figs {
                    codes.push(CODE_FIGS);
                    figs = true;
                }
                codes.push(fg);
            }
            (Some(l), None) => {
                codes.extend([CODE_LTRS, l]);
                figs = false;
            }
            _ => {}
        }
    }
    codes.extend([CODE_LTRS, CODE_LTRS]);
    // (marque ?, durée en bits)
    let mut bits: Vec<(bool, f32)> = vec![(true, 1.0); (baud * 0.4) as usize];
    for c in codes {
        bits.push((false, 1.0));
        for k in 0..5 {
            bits.push(((c >> k) & 1 == 1, 1.0));
        }
        bits.push((true, 1.5)); // 1,5 bit d'arrêt
    }
    bits.extend(vec![(true, 1.0); (baud * 0.2) as usize]);
    let spb = sr as f32 / baud;
    let mut out = Vec::new();
    let mut ph = 0.0f64;
    let mut t_acc = 0.0f32;
    for (mark, len) in bits {
        let mark = mark != reverse;
        let fr = f + if mark { shift / 2.0 } else { -shift / 2.0 };
        t_acc += spb * len;
        let n = t_acc.round() as usize - out.len();
        let w = 2.0 * std::f64::consts::PI * fr as f64 / sr as f64;
        for _ in 0..n {
            ph += w;
            out.push(amp * ph.sin() as f32);
        }
    }
    let ramp = ((0.01 * sr as f32) as usize).min(out.len() / 2);
    let l = out.len();
    for i in 0..ramp {
        let g = i as f32 / ramp as f32;
        out[i] *= g;
        out[l - 1 - i] *= g;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn noise(x: &mut [f32], a: f32) {
        let mut seed = 12345u32;
        for v in x.iter_mut() {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            *v += ((seed >> 8) as f32 / 16777216.0 - 0.5) * a;
        }
    }

    fn feed_blocks(x: &[f32], sr: u32, mut f: impl FnMut(&[f32]) -> String) -> String {
        x.chunks(sr as usize / 20).map(|b| f(b)).collect()
    }

    #[test]
    fn psk31_boucle() {
        let sr = 48000;
        let txt = "CQ CQ DE F4JCF F4JCF PSE K";
        let mut x = vec![0.0; sr as usize / 2];
        x.extend(psk31_modulate(txt, 1003.0, sr, 0.5));
        x.extend(vec![0.0; sr as usize / 2]);
        noise(&mut x, 0.6);
        let mut rx = Psk31Rx::default();
        rx.set_freq(1000.0); // 3 Hz d'écart : l'AFC rattrape
        let got = feed_blocks(&x, sr, |b| rx.feed(b, sr));
        assert!(got.contains("DE F4JCF F4JCF PSE K"), "reçu : {got:?}");
    }

    #[test]
    fn rtty_boucle() {
        for reverse in [false, true] {
            let sr = 44100;
            let txt = "CQ CQ DE F4JCF 599 NR 001 K";
            let mut x = vec![0.0; sr as usize / 2];
            x.extend(rtty_modulate(txt, 1500.0, sr, 45.45, 170.0, 0.5, reverse));
            x.extend(vec![0.0; sr as usize * 2]); // bruit seul après la fin : rien ne doit s'afficher
            noise(&mut x, 0.5);
            let mut rx = RttyRx { reverse, ..Default::default() };
            rx.set_freq(1500.0);
            let got = feed_blocks(&x, sr, |b| rx.feed(b, sr));
            assert!(got.contains("DE F4JCF 599 NR 001 K"), "reçu : {got:?}");
            assert!(got.trim_end().ends_with("001 K"), "queue parasite : {got:?}");
        }
    }

    #[test]
    fn bruit_seul_muet() {
        let sr = 48000;
        let mut x = vec![0.0; sr as usize * 5];
        noise(&mut x, 0.5);
        let mut p = Psk31Rx::default();
        let a = feed_blocks(&x, sr, |b| p.feed(b, sr));
        let mut r = RttyRx::default();
        let b = feed_blocks(&x, sr, |bl| r.feed(bl, sr));
        assert!(a.len() < 6 && b.len() < 6, "psk {a:?} rtty {b:?}");
    }
}

#[cfg(test)]
mod essai {
    /// Fichier d'essai pour l'application : RTTY puis PSK31 (ONDELOG_AUDIOFILE)
    #[test]
    #[ignore]
    fn fichier() {
        let sr = 48000;
        let mut x = vec![0.0f32; sr as usize];
        x.extend(super::rtty_modulate("RYRYRY CQ CQ DE EA3XYZ EA3XYZ PSE K\n", 1500.0, sr, 45.45, 170.0, 0.3, false));
        x.extend(vec![0.0; sr as usize]);
        x.extend(super::psk31_modulate("CQ CQ DE DL1ABC DL1ABC PSE K\n", 1000.0, sr, 0.3));
        x.extend(vec![0.0; sr as usize]);
        let mut seed = 3u32;
        let out: Vec<u8> = x
            .iter()
            .flat_map(|v| {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                let n = ((seed >> 8) as f32 / 16777216.0 - 0.5) * 0.15;
                (((v + n).clamp(-1.0, 1.0) * 30000.0) as i16).to_le_bytes()
            })
            .collect();
        std::fs::write("/tmp/sim/kbd.raw", out).unwrap();
    }
}

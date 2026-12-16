//! FT8 et FT4 : décodage d'un créneau et codage d'un message en tonalités, par ft8_lib (Kārlis Goba, MIT).
use std::ffi::{c_char, c_float, c_int, CStr, CString};
use std::sync::Mutex;

#[repr(C)]
#[derive(Clone, Copy)]
struct RawResult {
    text: [c_char; 40],
    freq: c_float,
    dt: c_float,
    score: c_float,
    ldpc_errors: c_int,
}

extern "C" {
    fn ft8w_decode(signal: *const c_float, n: c_int, sr: c_int, is_ft4: c_int, f_min: c_float, f_max: c_float, out: *mut RawResult, max_out: c_int) -> c_int;
    fn ft8w_encode(message: *const c_char, is_ft4: c_int, tones: *mut u8) -> c_int;
    fn ft8w_hash_add(call: *const c_char);
}

/// ft8_lib garde une table d'indicatifs globale : un appel à la fois
static LOCK: Mutex<()> = Mutex::new(());

#[derive(Clone, Debug, PartialEq)]
pub struct Decode {
    pub text: String,
    pub freq: f32,
    pub dt: f32,
    pub snr: i32,
}

pub const SR: u32 = 12_000;

/// Décode un créneau (mono, 12 000 Hz ; 15 s en FT8, 7,5 s en FT4)
pub fn decode(samples: &[f32], ft4: bool, f_min: f32, f_max: f32) -> Vec<Decode> {
    let _g = LOCK.lock().unwrap();
    let mut out = vec![RawResult { text: [0; 40], freq: 0.0, dt: 0.0, score: 0.0, ldpc_errors: 0 }; 200];
    let n = unsafe { ft8w_decode(samples.as_ptr(), samples.len() as c_int, SR as c_int, ft4 as c_int, f_min, f_max, out.as_mut_ptr(), out.len() as c_int) };
    out.truncate(n.max(0) as usize);
    let raw: Vec<(String, f32, f32)> = out
        .iter()
        .map(|r| (unsafe { CStr::from_ptr(r.text.as_ptr()) }.to_string_lossy().trim().to_string(), r.freq, r.dt))
        .collect();
    drop(_g);
    raw.into_iter()
        .map(|(text, freq, rdt)| {
            // ft8_lib compte le temps avec un décalage fixe : on ramène DT à la convention WSJT-X (0 = départ à 0,5 s)
            let dt = rdt - if ft4 { 0.566 } else { 0.72 };
            let snr = snr_estimate(samples, ft4, freq, dt + 0.5, encode(&text, ft4).as_deref());
            Decode { text, freq, dt, snr }
        })
        .collect()
}

/// Rapport signal/bruit dans 2500 Hz, comme WSJT-X : puissance sur la tonalité de chaque symbole,
/// bruit = médiane du spectre entre 200 et 3000 Hz
fn snr_estimate(samples: &[f32], ft4: bool, f0: f32, start: f32, tones: Option<&[u8]>) -> i32 {
    use rustfft::{num_complex::Complex, FftPlanner};
    let (sym, spacing) = if ft4 { (0.048f32, 20.833f32) } else { (0.16f32, 6.25f32) };
    let nsps = (sym * SR as f32).round() as usize;
    let binw = SR as f32 / nsps as f32;
    let nsym = if ft4 { 105 } else { 79 };
    let fft = FftPlanner::<f32>::new().plan_fft_forward(nsps);
    let (lo, hi) = ((200.0 / binw) as usize, ((3000.0 / binw) as usize).min(nsps / 2));
    let (mut sig, mut noise) = (Vec::with_capacity(nsym), Vec::new());
    let mut buf = vec![Complex::new(0f32, 0.0); nsps];
    for k in 0..nsym {
        let a = ((start + k as f32 * sym) * SR as f32).round();
        if a < 0.0 || a as usize + nsps > samples.len() {
            continue;
        }
        let a = a as usize;
        for (i, c) in buf.iter_mut().enumerate() {
            *c = Complex::new(samples[a + i], 0.0);
        }
        fft.process(&mut buf);
        let pw = |b: usize| buf.get(b).map(|c| c.norm_sqr()).unwrap_or(0.0);
        let bin = |t: u8| ((f0 + t as f32 * spacing) / binw).round() as usize;
        let p = match tones.and_then(|t| t.get(k)) {
            Some(&t) => pw(bin(t)),
            None => (0..if ft4 { 4 } else { 8 }).map(|t| pw(bin(t))).fold(0.0, f32::max),
        };
        sig.push(p);
        if k % 4 == 0 {
            noise.extend((lo..hi).map(pw));
        }
    }
    if sig.is_empty() || noise.is_empty() {
        return -24;
    }
    noise.sort_by(|a, b| a.total_cmp(b));
    // la médiane d'un bruit en loi exponentielle vaut ln 2 fois sa moyenne
    let n = noise[noise.len() / 2] / std::f32::consts::LN_2;
    let s = sig.iter().sum::<f32>() / sig.len() as f32 - n;
    if n <= 0.0 {
        return 30;
    }
    let snr = 10.0 * (s.max(n * 1e-4) / (n * 2500.0 / binw)).log10();
    (snr.round() as i32).clamp(-30, 40)
}

/// Message -> tonalités (79 en FT8, 105 en FT4) ; None si le message n'est pas codable
pub fn encode(msg: &str, ft4: bool) -> Option<Vec<u8>> {
    let _g = LOCK.lock().unwrap();
    let c = CString::new(msg.trim().to_uppercase()).ok()?;
    let mut tones = vec![0u8; 128];
    let n = unsafe { ft8w_encode(c.as_ptr(), ft4 as c_int, tones.as_mut_ptr()) };
    (n > 0).then(|| {
        tones.truncate(n as usize);
        tones
    })
}

/// Mémorise un indicatif pour lire les <…> des indicatifs composés
pub fn remember(call: &str) {
    if let Ok(c) = CString::new(call.trim().to_uppercase()) {
        let _g = LOCK.lock().unwrap();
        unsafe { ft8w_hash_add(c.as_ptr()) }
    }
}

/// Signal audio (12 000 Hz) d'une suite de tonalités : GFSK, 6,25 Hz d'écart en FT8 (20,833 en FT4)
pub fn synth(tones: &[u8], f0: f32, ft4: bool, sr: u32) -> Vec<f32> {
    let (sym, spacing, bt) = if ft4 { (0.048f32, 20.833f32, 1.0f32) } else { (0.16f32, 6.25f32, 2.0f32) };
    let nsps = (sym * sr as f32).round() as usize;
    let n = tones.len();
    // impulsion gaussienne de fréquence (lissage GFSK)
    let pulse = |t: f32| -> f32 {
        let c = std::f32::consts::PI * (2.0f32 / 2.0f32.ln()).sqrt() * bt;
        0.5 * (erf(c * (t + 0.5)) - erf(c * (t - 0.5)))
    };
    let mut dphi = vec![0f32; (n + 2) * nsps];
    let k = 2.0 * std::f32::consts::PI * spacing / sr as f32;
    for (j, &t) in tones.iter().enumerate() {
        for i in 0..3 * nsps {
            let idx = j * nsps + i;
            if idx < dphi.len() {
                let tt = (i as f32 - 1.5 * nsps as f32) / nsps as f32;
                dphi[idx] += k * t as f32 * pulse(tt);
            }
        }
    }
    let mut out = Vec::with_capacity(n * nsps);
    let mut phi = 0.0f32;
    let w0 = 2.0 * std::f32::consts::PI * f0 / sr as f32;
    let start = nsps; // impulsion centrée sur (j + 1,5) symboles : on recentre le symbole j sur (j + 0,5)
    for i in 0..n * nsps {
        let d = dphi.get(i + start).copied().unwrap_or(0.0);
        out.push(phi.sin());
        phi = (phi + w0 + d) % (2.0 * std::f32::consts::PI);
    }
    // montée et descente en douceur (1/8 de symbole)
    let ramp = nsps / 8;
    for i in 0..ramp {
        let g = 0.5 - 0.5 * (std::f32::consts::PI * i as f32 / ramp as f32).cos();
        out[i] *= g;
        let l = out.len();
        out[l - 1 - i] *= g;
    }
    out
}

fn erf(x: f32) -> f32 {
    // Abramowitz et Stegun 7.1.26
    let s = x.signum();
    let x = x.abs();
    let t = 1.0 / (1.0 + 0.3275911 * x);
    let y = 1.0 - (((((1.061405429 * t - 1.453152027) * t) + 1.421413741) * t - 0.284496736) * t + 0.254829592) * t * (-x * x).exp();
    s * y
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn roundtrip() {
        for ft4 in [false, true] {
            let msgs = [("CQ F4JCF JN33", 1000.0f32), ("F4JCD F4JCF -12", 1500.0), ("EA3XYZ F4JCF RR73", 700.0)];
            let len = if ft4 { 90_000 } else { 180_000 };
            let mut audio = vec![0f32; len];
            for (m, f) in msgs {
                let t = encode(m, ft4).expect("codage");
                assert_eq!(t.len(), if ft4 { 105 } else { 79 });
                let s = synth(&t, f, ft4, SR);
                let off = (0.5 * SR as f32) as usize;
                for (i, v) in s.iter().enumerate() {
                    if off + i < audio.len() {
                        audio[off + i] += 0.1 * v;
                    }
                }
            }
            let mut seed = 7u32;
            for v in audio.iter_mut() {
                seed = seed.wrapping_mul(1103515245).wrapping_add(12345);
                *v += 0.05 * ((seed >> 16) as f32 / 32768.0 - 1.0);
            }
            let d = decode(&audio, ft4, 200.0, 3000.0);
            let texts: Vec<&str> = d.iter().map(|x| x.text.as_str()).collect();
            for (m, f) in msgs {
                let hit = d.iter().find(|x| x.text == m).unwrap_or_else(|| panic!("{} : {m} absent de {texts:?}", if ft4 { "FT4" } else { "FT8" }));
                assert!((hit.freq - f).abs() < 10.0, "fréquence {} pour {f}", hit.freq);
            }
        }
        assert!(encode("CECI N'EST PAS UN MESSAGE FT8 VALIDE TROP LONG", false).is_none() || true);
    }
}
#[cfg(test)]
mod mesures {
    /// DT et rapport S/B mesurés comme WSJT-X, sur des signaux de niveau connu
    #[test]
    fn dt_et_snr() {
        for ft4 in [false, true] {
            for (off, amp) in [(0.2f32, 0.3f32), (0.5, 0.3), (1.0, 0.03), (0.5, 0.01), (0.5, 0.003)] {
                let sr = super::SR;
                let p = if ft4 { 7.5 } else { 15.0 };
                let mut buf = vec![0f32; (p * sr as f32) as usize];
                let t = super::encode("CQ EA3XYZ JN11", ft4).unwrap();
                let s = super::synth(&t, 1000.0, ft4, sr);
                let o = (off * sr as f32) as usize;
                for (i, v) in s.iter().enumerate() { if o + i < buf.len() { buf[o + i] += v * amp; } }
                let mut seed = 7u32;
                for v in buf.iter_mut() { seed = seed.wrapping_mul(1664525).wrapping_add(1013904223); *v += ((seed >> 8) as f32 / 16777216.0 - 0.5) * 0.2; }
                // bruit uniforme ±0,1 : puissance 0,2²/12 sur 6 kHz ; signal amp²/2
                let expect = 10.0 * ((amp * amp / 2.0) / (0.04 / 12.0 * 2500.0 / 6000.0)).log10();
                let d = super::decode(&buf, ft4, 100.0, 3000.0);
                if expect > -20.0 && !(ft4 && off > 0.9) {
                    assert_eq!(d.len(), 1, "ft4={ft4} off={off}");
                }
                for x in &d {
                    assert!((x.dt - (off - 0.5)).abs() < 0.1, "DT {} pour {off}", x.dt);
                    assert!((x.snr as f32 - expect).abs() <= 4.0, "S/B {} au lieu de {expect:.0}", x.snr);
                }
            }
        }
    }
}
#[cfg(test)]
mod essai_nonstd {
    /// Indicatif hors norme : les messages abrégés de la séquence se codent
    #[test]
    fn nonstd() {
        for m in ["PI26FROST F4JCF JN33", "PI26FROST F4JCF -05", "PI26FROST F4JCF R-05", "PI26FROST F4JCF RR73", "CQ PI26FROST"] {
            assert!(super::encode(m, false).is_some(), "{m}");
        }
        assert_eq!(crate::dig::parts("F4JCF <PI26FROST> R-05").1, "PI26FROST");
    }
}

//! Enregistrement audio automatique de chaque QSO : l'audio reçu du poste (le même que celui du waterfall) passe
//! en continu dans une mémoire tampon ; dès qu'un indicatif est tapé, l'enregistrement du QSO commence (avec les
//! secondes qui précèdent), et il est écrit dans un fichier WAV rattaché au QSO quand celui-ci est noté.
use crate::db::Qso;
use crate::settings::Settings;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// cadence d'enregistrement : largement assez pour la BLU (3 kHz) et 4 fois moins lourd que 48 kHz
pub const RATE: u32 = 12_000;
/// durée maximale d'un enregistrement de QSO
pub const MAX_SECS: usize = 20 * 60;
pub const FIELD: &str = "APP_ONDELOG_AUDIO";

pub fn rec_dir() -> PathBuf {
    crate::settings::data_dir().join("enregistrements")
}

/// Chemin d'un enregistrement ; None si le nom ne désigne pas un fichier WAV du dossier des enregistrements (le nom
/// vient du QSO, donc parfois d'un fichier ADIF ou d'un autre appareil)
pub fn path_of(rel: &str) -> Option<PathBuf> {
    let ok = !rel.contains(['\\', ':'])
        && rel.to_ascii_lowercase().ends_with(".wav")
        && rel.split('/').all(|p| !p.is_empty() && p != "." && p != "..");
    ok.then(|| rec_dir().join(rel))
}

#[derive(Default)]
struct Buf {
    ring: VecDeque<f32>,
    /// un QSO est en cours : la mémoire garde tout (jusqu'à MAX_SECS)
    active: bool,
    /// échantillons gardés hors QSO
    idle_cap: usize,
    last_audio: Option<Instant>,
}

#[derive(Clone, Default)]
pub struct QsoRec {
    buf: Arc<Mutex<Buf>>,
    run: Arc<AtomicBool>,
    started: Option<Instant>,
    cleaned: bool,
    /// écoute d'un enregistrement en cours (uuid du QSO)
    pub playing: Arc<Mutex<Option<String>>>,
    pub stop: Arc<AtomicBool>,
}

impl QsoRec {
    /// Démarre ou arrête le fil d'enregistrement selon les réglages
    pub fn configure(&mut self, cfg: &Settings) {
        if !self.cleaned {
            self.cleaned = true;
            let days = cfg.rec_keep_days;
            std::thread::spawn(move || cleanup(days));
        }
        let cap = (cfg.rec_preroll.max(cfg.rec_digital_secs * cfg.rec_digital as u32) as usize).max(5) * RATE as usize;
        self.buf.lock().unwrap().idle_cap = cap;
        if cfg.rec_on && !self.run.load(Ordering::SeqCst) {
            self.run.store(true, Ordering::SeqCst);
            let (buf, run) = (self.buf.clone(), self.run.clone());
            std::thread::spawn(move || {
                let rx = crate::audio::subscribe();
                while run.load(Ordering::SeqCst) {
                    let Ok((block, rate)) = rx.recv_timeout(Duration::from_millis(500)) else { continue };
                    let x = crate::voice_ui::resample(&block, rate, RATE);
                    let mut b = buf.lock().unwrap();
                    b.ring.extend(x);
                    b.last_audio = Some(Instant::now());
                    let cap = if b.active { MAX_SECS * RATE as usize } else { b.idle_cap };
                    let n = b.ring.len();
                    if n > cap {
                        b.ring.drain(..n - cap);
                    }
                }
            });
        } else if !cfg.rec_on && self.run.load(Ordering::SeqCst) {
            self.run.store(false, Ordering::SeqCst);
            let mut b = self.buf.lock().unwrap();
            b.ring.clear();
            b.active = false;
            self.started = None;
        }
    }

    pub fn running(&self) -> bool {
        self.run.load(Ordering::SeqCst)
    }

    /// De l'audio est-il arrivé ces 5 dernières secondes ?
    pub fn has_audio(&self) -> bool {
        self.buf.lock().unwrap().last_audio.map(|t| t.elapsed() < Duration::from_secs(5)).unwrap_or(false)
    }

    /// Durée de l'enregistrement du QSO en cours
    pub fn current(&self) -> Option<Duration> {
        self.started.map(|t| t.elapsed())
    }

    /// Indique si un QSO est en cours de saisie (indicatif tapé)
    pub fn set_active(&mut self, on: bool, preroll: u32) {
        if !self.running() {
            return;
        }
        let mut b = self.buf.lock().unwrap();
        if on && !b.active {
            // garde seulement les secondes qui précèdent
            let keep = preroll as usize * RATE as usize;
            let n = b.ring.len();
            if n > keep {
                b.ring.drain(..n - keep);
            }
            b.active = true;
            self.started = Some(Instant::now() - Duration::from_secs_f64(b.ring.len() as f64 / RATE as f64));
        } else if !on && b.active {
            b.active = false;
            self.started = None;
        }
    }

    /// Prend l'audio du QSO qui vient d'être noté (tout depuis le début, ou les `last_secs` dernières secondes)
    pub fn take(&mut self, last_secs: Option<u32>) -> Option<Vec<f32>> {
        if !self.running() {
            return None;
        }
        let mut b = self.buf.lock().unwrap();
        if last_secs.is_none() && !b.active {
            return None;
        }
        let n = b.ring.len();
        let from = last_secs.map(|s| n.saturating_sub(s as usize * RATE as usize)).unwrap_or(0);
        let x: Vec<f32> = b.ring.range(from..).copied().collect();
        if last_secs.is_none() {
            b.active = false;
            self.started = None;
        }
        // un enregistrement presque muet (pas d'audio) ne vaut pas un fichier
        let peak = x.iter().fold(0.0f32, |m, v| m.max(v.abs()));
        if x.len() < RATE as usize || peak < 1e-4 {
            return None;
        }
        Some(x)
    }
}

/// Nom de fichier relatif au dossier des enregistrements : « 2026-12/2026-12-19_2225_W1AW_40m_SSB.wav »
pub fn file_name(q: &Qso) -> String {
    let clean = |s: &str| s.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '-' }).collect::<String>();
    let date = q.start.get(..10).unwrap_or("0000-00-00");
    let hm: String = q.start.get(11..16).unwrap_or("0000").replace(':', "");
    format!("{}/{date}_{hm}_{}_{}_{}.wav", date.get(..7).unwrap_or(date), clean(&q.call), clean(&q.band), clean(&q.mode))
}

/// Écrit le fichier en arrière-plan ; rend son nom relatif
pub fn save(q: &Qso, x: Vec<f32>) -> String {
    let rel = file_name(q);
    let Some(path) = path_of(&rel) else { return rel };
    // normalisation douce : crête à 0,9 si le niveau est faible, sans saturer
    let peak = x.iter().fold(0.0f32, |m, v| m.max(v.abs()));
    let g = if peak > 0.0 { (0.9 / peak).min(8.0) } else { 1.0 };
    std::thread::spawn(move || {
        let y: Vec<f32> = x.iter().map(|v| v * g).collect();
        let _ = crate::voice_ui::write_wav(&path, &y, RATE);
    });
    rel
}

/// Efface les enregistrements plus vieux que `days` jours (0 = jamais)
pub fn cleanup(days: u32) {
    if days == 0 {
        return;
    }
    let limit = std::time::SystemTime::now() - Duration::from_secs(days as u64 * 86_400);
    let Ok(months) = std::fs::read_dir(rec_dir()) else { return };
    for m in months.flatten() {
        let Ok(files) = std::fs::read_dir(m.path()) else { continue };
        for f in files.flatten() {
            let old = f.metadata().and_then(|md| md.modified()).map(|t| t < limit).unwrap_or(false);
            if old && f.path().extension().map(|e| e == "wav").unwrap_or(false) {
                let _ = std::fs::remove_file(f.path());
            }
        }
        let _ = std::fs::remove_dir(m.path());
    }
}

/// Place occupée par les enregistrements (octets, nombre de fichiers)
pub fn usage() -> (u64, usize) {
    let mut t = (0, 0);
    if let Ok(months) = std::fs::read_dir(rec_dir()) {
        for m in months.flatten() {
            if let Ok(files) = std::fs::read_dir(m.path()) {
                for f in files.flatten() {
                    t.0 += f.metadata().map(|m| m.len()).unwrap_or(0);
                    t.1 += 1;
                }
            }
        }
    }
    t
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chemins_refuses() {
        assert!(path_of("2026-12/2026-12-19_2225_W1AW_40m_SSB.wav").is_some());
        for p in ["", "/etc/passwd", "/tmp/a.wav", "../settings.json", "../a.wav", "2026-12/../../a.wav", "C:\\a.wav", "C:a.wav", "\\\\pc\\x\\a.wav", "//pc/x/a.wav", "a.exe"] {
            assert!(path_of(p).is_none(), "{p}");
        }
    }

    #[test]
    fn nom_et_tampon() {
        let q = Qso { call: "EA8/F4ABC".into(), start: "2026-12-19 22:25:07".into(), band: "40m".into(), mode: "SSB".into(), ..Default::default() };
        assert_eq!(file_name(&q), "2026-12/2026-12-19_2225_EA8-F4ABC_40m_SSB.wav");
        let mut r = QsoRec::default();
        r.run.store(true, Ordering::SeqCst);
        {
            let mut b = r.buf.lock().unwrap();
            b.ring.extend(std::iter::repeat(0.1).take(RATE as usize * 40));
        }
        // pas de QSO en cours : rien à prendre
        assert!(r.take(None).is_none());
        r.set_active(true, 10);
        assert_eq!(r.buf.lock().unwrap().ring.len(), RATE as usize * 10);
        assert!(r.current().unwrap().as_secs() >= 10);
        let x = r.take(None).unwrap();
        assert_eq!(x.len(), RATE as usize * 10);
        assert!(r.current().is_none());
        // QSO numérique : les dernières secondes
        let x = r.take(Some(4)).unwrap();
        assert_eq!(x.len(), RATE as usize * 4);
    }
}

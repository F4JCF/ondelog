//! Waterfall : spectre de l'audio reçu (entrée carte son ou codec USB du poste).
use crate::shared::Shared;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use rustfft::{num_complex::Complex, FftPlanner};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub const WF_COLS: usize = 640;
pub const WF_ROWS: usize = 220;
const FFT: usize = 4096;

#[derive(Default)]
pub struct Waterfall {
    /// lignes de spectre normalisées 0..1, la plus récente en dernier
    pub rows: VecDeque<Vec<f32>>,
    pub max_hz: f32,
    pub sample_rate: u32,
    pub msg: String,
    pub generation: u64,
}

/// Abonnés à l'audio reçu (décodeurs CW, modes numériques) : blocs mono et fréquence d'échantillonnage
static TAPS: Mutex<Vec<std::sync::mpsc::SyncSender<(Arc<Vec<f32>>, u32)>>> = Mutex::new(Vec::new());

/// S'abonne à l'audio reçu ; l'abonnement cesse quand le récepteur est abandonné
pub fn subscribe() -> std::sync::mpsc::Receiver<(Arc<Vec<f32>>, u32)> {
    let (tx, rx) = std::sync::mpsc::sync_channel(4096);
    TAPS.lock().unwrap().push(tx);
    rx
}

fn publish(block: Vec<f32>, rate: u32) {
    let mut taps = TAPS.lock().unwrap();
    if taps.is_empty() {
        return;
    }
    let b = Arc::new(block);
    taps.retain(|t| {
        !matches!(
            t.try_send((b.clone(), rate)),
            Err(std::sync::mpsc::TrySendError::Disconnected(_))
        )
    });
}

pub fn input_devices() -> Vec<String> {
    cpal::default_host()
        .input_devices()
        .map(|it| it.filter_map(|d| d.name().ok()).collect())
        .unwrap_or_default()
}

pub fn start(sh: Arc<Shared>, wf: Arc<Mutex<Waterfall>>) {
    // essai sans carte son : ONDELOG_AUDIOFILE = fichier brut s16 48 kHz mono, rejoué en boucle en temps réel
    if let Some(pcm) = std::env::var("ONDELOG_AUDIOFILE").ok().and_then(|p| std::fs::read(p).ok()) {
        let pcm: Vec<f32> = pcm.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]]) as f32 / 32768.0).collect();
        std::thread::spawn(move || {
            let t0 = std::time::Instant::now();
            let mut pos = 0usize;
            loop {
                let due = (t0.elapsed().as_secs_f64() * 48000.0) as usize;
                while pos + 1024 <= due {
                    let blk: Vec<f32> = (pos..pos + 1024).map(|i| pcm[i % pcm.len()]).collect();
                    publish(blk, 48000);
                    pos += 1024;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
        });
        wf.lock().unwrap().msg = "Audio : fichier d'essai".into();
        return;
    }
    std::thread::spawn(move || loop {
        let cfg = sh.settings();
        if !cfg.wf_enabled {
            std::thread::sleep(Duration::from_millis(500));
            continue;
        }
        let sig = (cfg.wf_device.clone(), cfg.wf_max_hz as u32);
        match run(&sh, &wf, &cfg.wf_device, cfg.wf_max_hz) {
            Ok(stream) => {
                let _ = stream.play();
                loop {
                    std::thread::sleep(Duration::from_millis(300));
                    let c = sh.settings();
                    if !c.wf_enabled || (c.wf_device.clone(), c.wf_max_hz as u32) != sig {
                        break;
                    }
                }
                drop(stream);
            }
            Err(e) => {
                wf.lock().unwrap().msg = format!("Audio : {e}");
                sh.ctx.request_repaint();
                std::thread::sleep(Duration::from_secs(3));
            }
        }
    });
}

fn color_scale(v: f32) -> [u8; 3] {
    // noir-bleu -> bleu -> cyan -> jaune -> rouge -> blanc
    let stops: [(f32, [f32; 3]); 6] = [
        (0.0, [8.0, 12.0, 28.0]),
        (0.25, [20.0, 50.0, 160.0]),
        (0.5, [0.0, 180.0, 220.0]),
        (0.7, [250.0, 220.0, 40.0]),
        (0.88, [240.0, 60.0, 30.0]),
        (1.0, [255.0, 255.0, 255.0]),
    ];
    let v = v.clamp(0.0, 1.0);
    for w in stops.windows(2) {
        let ((a, ca), (b, cb)) = (w[0], w[1]);
        if v <= b {
            let t = (v - a) / (b - a);
            return [0, 1, 2].map(|i| (ca[i] + (cb[i] - ca[i]) * t) as u8);
        }
    }
    [255, 255, 255]
}

pub fn colorize(v: f32) -> eframe::egui::Color32 {
    let [r, g, b] = color_scale(v);
    eframe::egui::Color32::from_rgb(r, g, b)
}

fn run(
    sh: &Arc<Shared>,
    wf: &Arc<Mutex<Waterfall>>,
    name: &str,
    max_hz: f32,
) -> Result<cpal::Stream, String> {
    let host = cpal::default_host();
    let dev = if name.is_empty() {
        host.default_input_device()
    } else {
        host.input_devices()
            .map_err(|e| e.to_string())?
            .find(|d| d.name().map(|n| n == name).unwrap_or(false))
    }
    .ok_or("périphérique d'entrée introuvable")?;
    let conf = dev.default_input_config().map_err(|e| e.to_string())?;
    let channels = conf.channels() as usize;
    let rate = conf.sample_rate().0;
    {
        let mut w = wf.lock().unwrap();
        w.sample_rate = rate;
        w.max_hz = max_hz.min(rate as f32 / 2.0);
        w.msg = format!("{} — {} Hz", dev.name().unwrap_or_default(), rate);
        w.rows.clear();
    }
    let fft = FftPlanner::<f32>::new().plan_fft_forward(FFT);
    let window: Vec<f32> = (0..FFT)
        .map(|i| 0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / FFT as f32).cos())
        .collect();
    let hop = (rate as usize / 25).max(256); // ~25 lignes par seconde
    let mut buf: Vec<f32> = Vec::with_capacity(FFT * 2);
    let mut since = 0usize;
    let mut floor = -100.0f32;
    let wf2 = wf.clone();
    let sh2 = sh.clone();
    let max_bin = ((max_hz.min(rate as f32 / 2.0)) / rate as f32 * FFT as f32) as usize;
    let mut process = move |mono: &mut dyn Iterator<Item = f32>| {
        let start_len = buf.len();
        for s in mono {
            buf.push(s);
            since += 1;
        }
        publish(buf[start_len..].to_vec(), rate);
        if buf.len() > FFT * 2 {
            let cut = buf.len() - FFT;
            buf.drain(..cut);
        }
        while since >= hop && buf.len() >= FFT {
            since -= hop;
            let start = buf.len() - FFT;
            let mut c: Vec<Complex<f32>> = buf[start..]
                .iter()
                .zip(&window)
                .map(|(s, w)| Complex::new(s * w, 0.0))
                .collect();
            fft.process(&mut c);
            let mut row = Vec::with_capacity(WF_COLS);
            for x in 0..WF_COLS {
                let b0 = x * max_bin / WF_COLS;
                let b1 = ((x + 1) * max_bin / WF_COLS).max(b0 + 1);
                let p = c[b0..b1]
                    .iter()
                    .map(|v| v.norm_sqr())
                    .fold(0.0f32, f32::max);
                let db = 10.0 * (p + 1e-12).log10();
                row.push(if db.is_finite() { db } else { -120.0 });
            }
            // niveau de bruit suivi lentement -> réglage automatique du contraste
            let mut sorted = row.clone();
            sorted.sort_by(|a, b| a.total_cmp(b));
            let med = sorted[sorted.len() / 3];
            floor = floor * 0.95 + med * 0.05;
            let norm: Vec<f32> = row
                .iter()
                .map(|v| ((v - floor - 2.0) / 40.0).clamp(0.0, 1.0))
                .collect();
            let mut w = wf2.lock().unwrap();
            w.rows.push_back(norm);
            while w.rows.len() > WF_ROWS {
                w.rows.pop_front();
            }
            w.generation += 1;
            drop(w);
            sh2.ctx.request_repaint();
        }
    };
    let err = |e: cpal::StreamError| eprintln!("audio : {e}");
    let stream = match conf.sample_format() {
        cpal::SampleFormat::F32 => dev.build_input_stream(
            &conf.clone().into(),
            move |d: &[f32], _: &_| process(&mut d.chunks(channels).map(|f| f[0])),
            err,
            None,
        ),
        cpal::SampleFormat::I16 => dev.build_input_stream(
            &conf.clone().into(),
            move |d: &[i16], _: &_| process(&mut d.chunks(channels).map(|f| f[0] as f32 / 32768.0)),
            err,
            None,
        ),
        cpal::SampleFormat::I32 => dev.build_input_stream(
            &conf.clone().into(),
            move |d: &[i32], _: &_| {
                process(&mut d.chunks(channels).map(|f| f[0] as f32 / 2147483648.0))
            },
            err,
            None,
        ),
        f => return Err(format!("format audio non géré : {f:?}")),
    }
    .map_err(|e| e.to_string())?;
    Ok(stream)
}

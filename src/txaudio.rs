//! Émission audio commune aux modes numériques : PTT par le CAT puis lecture sur la sortie audio du poste.
use crate::shared::Shared;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Niveau réglé en direct pendant la tonalité d'accord (bits d'un f32 ; 0 = niveau fixé à l'appel)
pub static LIVE_LEVEL: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

fn live(lvl: f32) -> f32 {
    match LIVE_LEVEL.load(Ordering::Relaxed) {
        0 => lvl,
        b => f32::from_bits(b).clamp(0.0, 1.0),
    }
}

pub fn now_secs() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0)
}

pub fn output_devices() -> Vec<String> {
    cpal::default_host().output_devices().map(|it| it.filter_map(|d| d.name().ok()).collect()).unwrap_or_default()
}

fn device(dev: &str) -> Result<(cpal::Device, cpal::SupportedStreamConfig), String> {
    let host = cpal::default_host();
    let d = if dev.is_empty() {
        host.default_output_device()
    } else {
        host.output_devices().ok().and_then(|mut it| it.find(|d| d.name().map(|n| n == dev).unwrap_or(false)))
    }
    .ok_or("Sortie audio introuvable")?;
    let c = d.default_output_config().map_err(|_| "Sortie audio : configuration impossible")?;
    Ok((d, c))
}

/// Fréquence d'échantillonnage de la sortie (pour fabriquer le signal à la bonne cadence)
pub fn output_rate(dev: &str) -> Result<u32, String> {
    device(dev).map(|(_, c)| c.sample_rate().0)
}

/// PTT, attente éventuelle de `start_at`, lecture de `wave` (échantillonné à output_rate), fin du PTT.
/// `stop` interrompt tout de suite. Le PTT ne reste jamais plus longtemps que le signal + 1,5 s.
pub fn play(sh: &Arc<Shared>, wave: Vec<f32>, dev: &str, level: f32, stop: &AtomicBool, start_at: Option<f64>) -> Result<(), String> {
    play_ex(sh, wave, dev, level, stop, start_at, true)
}

/// Comme `play`, avec ou sans PTT (sans : simple écoute sur les haut-parleurs du PC)
pub fn play_ex(sh: &Arc<Shared>, wave: Vec<f32>, dev: &str, level: f32, stop: &AtomicBool, start_at: Option<f64>, ptt: bool) -> Result<(), String> {
    let (device, conf) = device(dev)?;
    let rate = conf.sample_rate().0;
    let ch = conf.channels() as usize;
    if ptt {
        sh.rig_cmd(crate::cat::RigCmd::Ptt(true));
    }
    sh.ctx.request_repaint();
    // le son part à t_go : le flux audio est ouvert dès maintenant et joue du silence jusque-là
    // (l'ouverture d'une sortie prend parfois plusieurs centaines de ms sous Windows)
    let t_go = start_at.unwrap_or(now_secs() + 0.12); // 0,12 s : le temps que le poste passe en émission
    let pos = Arc::new(Mutex::new(0usize));
    let len = wave.len();
    let wave = Arc::new(wave);
    let (w2, p2) = (wave.clone(), pos.clone());
    let lvl = level.clamp(0.0, 1.0);
    let err = |e: cpal::StreamError| eprintln!("audio sortie : {e}");
    let stream = match conf.sample_format() {
        cpal::SampleFormat::F32 => device.build_output_stream(
            &conf.clone().into(),
            move |d: &mut [f32], _: &_| {
                if now_secs() < t_go {
                    d.iter_mut().for_each(|s| *s = 0.0);
                    return;
                }
                let mut p = p2.lock().unwrap();
                let lvl = live(lvl);
                for fr in d.chunks_mut(ch) {
                    let v = w2.get(*p).copied().unwrap_or(0.0) * lvl;
                    *p += 1;
                    fr.iter_mut().for_each(|s| *s = v);
                }
            },
            err,
            None,
        ),
        cpal::SampleFormat::I16 => device.build_output_stream(
            &conf.clone().into(),
            move |d: &mut [i16], _: &_| {
                if now_secs() < t_go {
                    d.iter_mut().for_each(|s| *s = 0);
                    return;
                }
                let mut p = p2.lock().unwrap();
                let lvl = live(lvl);
                for fr in d.chunks_mut(ch) {
                    let v = (w2.get(*p).copied().unwrap_or(0.0) * lvl * 32767.0) as i16;
                    *p += 1;
                    fr.iter_mut().for_each(|s| *s = v);
                }
            },
            err,
            None,
        ),
        _ => {
            if ptt {
                sh.rig_cmd(crate::cat::RigCmd::Ptt(false));
            }
            return Err("Format de sortie audio non géré".into());
        }
    };
    let res = match stream {
        Ok(s) => {
            let _ = s.play();
            while now_secs() < t_go && !stop.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(5));
            }
            let t0 = now_secs();
            let dur = len as f64 / rate as f64;
            let deadline = t0 + dur + 1.5;
            // la carte son remplit son tampon d'avance : on garde le PTT jusqu'à la fin réelle du signal
            while !stop.load(Ordering::SeqCst) && now_secs() < deadline && (*pos.lock().unwrap() < len || now_secs() < t0 + dur + 0.1) {
                std::thread::sleep(Duration::from_millis(20));
            }
            drop(s);
            Ok(())
        }
        Err(e) => Err(format!("Sortie audio : {e}")),
    };
    if ptt {
        sh.rig_cmd(crate::cat::RigCmd::Ptt(false));
    }
    sh.ctx.request_repaint();
    res
}

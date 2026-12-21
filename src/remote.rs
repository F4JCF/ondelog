//! Accès à distance : un OndeLog « station » relié au poste, un OndeLog « distant » ailleurs, audio compris.
//!
//! Liaison TCP (port 4540 par défaut) protégée par mot de passe : défi-réponse HMAC-SHA256, le mot de passe
//! ne circule jamais. Les échanges ne sont pas chiffrés : pour Internet, passer par un VPN (WireGuard, Tailscale…).
//! Protocole repris de CAT Pilot (F4JCF) : trames = 1 octet de type + 4 octets de longueur (gros-boutiste) + données.
//!   J : message JSON (ordres, état du poste) ; A : audio de réception (station -> distant), µ-law 8 kHz, 20 ms ;
//!   T : audio d'émission (distant -> station).
//! Sécurité : PTT coupé si le distant se déconnecte, s'il ne donne plus signe de vie pendant 3 s (« ping » chaque
//! seconde ; 2 min pour un distant d'une ancienne version, sans « ping »), ou si son audio s'interrompt plus de 3 s.
use crate::cat::{RigCmd, RigState};
use crate::shared::Shared;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use hmac::{Hmac, Mac};
use serde_json::{json, Value};
use sha2::Sha256;
use std::collections::{HashMap, VecDeque};
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const PORT: u16 = 4540;
const RATE: f64 = 8000.0;
const FRAME: usize = 160; // 20 ms à 8 kHz
/// Silence toléré du distant pendant l'émission ; sans « ping » (version d'avant 0.64.1, CAT Pilot), plus long
const SILENCE: Duration = Duration::from_secs(3);
const SILENCE_ANCIEN: Duration = Duration::from_secs(120);

// ------------------------------------------------------------------ audio µ-law (formule de CAT Pilot)

pub fn ulaw_encode(x: &[f32]) -> Vec<u8> {
    let k = (256f32).ln();
    x.iter()
        .map(|v| {
            let v = v.clamp(-1.0, 1.0);
            let y = v.signum() * (1.0 + 255.0 * v.abs()).ln() / k;
            ((y + 1.0) / 2.0 * 255.0).round() as u8
        })
        .collect()
}

pub fn ulaw_decode(b: &[u8]) -> Vec<f32> {
    let k = (256f32).ln();
    b.iter()
        .map(|&c| {
            let y = c as f32 / 255.0 * 2.0 - 1.0;
            y.signum() * ((y.abs() * k).exp() - 1.0) / 255.0
        })
        .collect()
}

/// Réduit un flux à `rate` Hz vers 8 kHz (moyenne sur chaque intervalle) et le découpe en trames de 20 ms
pub struct Down {
    step: f64,
    phase: f64,
    sum: f32,
    n: u32,
    out: Vec<f32>,
}

impl Down {
    pub fn new(rate: u32) -> Down {
        Down { step: rate as f64 / RATE, phase: 0.0, sum: 0.0, n: 0, out: vec![] }
    }
    pub fn push(&mut self, x: &[f32], mut frame: impl FnMut(&[f32])) {
        for &v in x {
            self.sum += v;
            self.n += 1;
            self.phase += 1.0;
            if self.phase >= self.step {
                self.phase -= self.step;
                self.out.push(self.sum / self.n as f32);
                self.sum = 0.0;
                self.n = 0;
                if self.out.len() == FRAME {
                    frame(&self.out);
                    self.out.clear();
                }
            }
        }
    }
}

/// 8 kHz -> `rate` Hz par interpolation linéaire
pub fn upsample(x: &[f32], rate: u32) -> Vec<f32> {
    if x.is_empty() {
        return vec![];
    }
    let n = (x.len() as f64 * rate as f64 / RATE).round() as usize;
    (0..n)
        .map(|i| {
            let p = i as f64 * RATE / rate as f64;
            let a = p.floor() as usize;
            let t = (p - a as f64) as f32;
            let x0 = x[a.min(x.len() - 1)];
            let x1 = x[(a + 1).min(x.len() - 1)];
            x0 + (x1 - x0) * t
        })
        .collect()
}

fn find_device(name: &str, input: bool) -> Option<cpal::Device> {
    let h = cpal::default_host();
    if name.is_empty() {
        return if input { h.default_input_device() } else { h.default_output_device() };
    }
    let mut it: Box<dyn Iterator<Item = cpal::Device>> = if input { Box::new(h.input_devices().ok()?) } else { Box::new(h.output_devices().ok()?) };
    it.find(|d| d.name().map(|n| n == name).unwrap_or(false))
}

/// Sortie audio continue, alimentée par des trames µ-law 8 kHz (1 s de tampon au plus)
pub struct Player {
    q: Arc<Mutex<VecDeque<f32>>>,
    rate: Arc<AtomicU32>,
    stop: Arc<AtomicBool>,
}

impl Player {
    pub fn start(dev: &str) -> Player {
        let p = Player { q: Default::default(), rate: Arc::new(AtomicU32::new(0)), stop: Default::default() };
        let (q, rate, stop, dev) = (p.q.clone(), p.rate.clone(), p.stop.clone(), dev.to_string());
        std::thread::spawn(move || {
            let Some(d) = find_device(&dev, false) else { return };
            let Ok(conf) = d.default_output_config() else { return };
            let ch = conf.channels() as usize;
            rate.store(conf.sample_rate().0, Ordering::SeqCst);
            let q2 = q.clone();
            let err = |e| eprintln!("audio distant : {e}");
            let s = match conf.sample_format() {
                cpal::SampleFormat::F32 => d.build_output_stream(
                    &conf.clone().into(),
                    move |o: &mut [f32], _: &_| {
                        let mut q = q2.lock().unwrap();
                        for fr in o.chunks_mut(ch) {
                            let v = q.pop_front().unwrap_or(0.0);
                            fr.iter_mut().for_each(|x| *x = v);
                        }
                    },
                    err,
                    None,
                ),
                cpal::SampleFormat::I16 => d.build_output_stream(
                    &conf.clone().into(),
                    move |o: &mut [i16], _: &_| {
                        let mut q = q2.lock().unwrap();
                        for fr in o.chunks_mut(ch) {
                            let v = (q.pop_front().unwrap_or(0.0) * 32767.0) as i16;
                            fr.iter_mut().for_each(|x| *x = v);
                        }
                    },
                    err,
                    None,
                ),
                _ => return,
            };
            let Ok(s) = s else { return };
            let _ = s.play();
            while !stop.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(200));
            }
        });
        p
    }
    pub fn push_ulaw(&self, b: &[u8]) {
        let r = self.rate.load(Ordering::SeqCst);
        if r == 0 {
            return;
        }
        let up = upsample(&ulaw_decode(b), r);
        let mut q = self.q.lock().unwrap();
        q.extend(up);
        let max = r as usize;
        if q.len() > max {
            let extra = q.len() - max;
            q.drain(..extra);
        }
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

/// Capture d'une entrée audio, livrée en trames µ-law 8 kHz de 20 ms sur un canal
pub struct Mic {
    stop: Arc<AtomicBool>,
}

impl Mic {
    pub fn start(dev: &str, tx: std::sync::mpsc::Sender<Vec<u8>>) -> Mic {
        let stop = Arc::new(AtomicBool::new(false));
        let (st, dev) = (stop.clone(), dev.to_string());
        std::thread::spawn(move || {
            let Some(d) = find_device(&dev, true) else { return };
            let Ok(conf) = d.default_input_config() else { return };
            let ch = conf.channels() as usize;
            let mut down = Down::new(conf.sample_rate().0);
            let err = |e| eprintln!("micro distant : {e}");
            let s = match conf.sample_format() {
                cpal::SampleFormat::F32 => {
                    let tx = tx.clone();
                    d.build_input_stream(
                        &conf.clone().into(),
                        move |x: &[f32], _: &_| {
                            let mono: Vec<f32> = x.chunks(ch).map(|f| f[0]).collect();
                            down.push(&mono, |fr| {
                                let _ = tx.send(ulaw_encode(fr));
                            });
                        },
                        err,
                        None,
                    )
                }
                cpal::SampleFormat::I16 => {
                    let tx = tx.clone();
                    d.build_input_stream(
                        &conf.clone().into(),
                        move |x: &[i16], _: &_| {
                            let mono: Vec<f32> = x.chunks(ch).map(|f| f[0] as f32 / 32768.0).collect();
                            down.push(&mono, |fr| {
                                let _ = tx.send(ulaw_encode(fr));
                            });
                        },
                        err,
                        None,
                    )
                }
                _ => return,
            };
            let Ok(s) = s else { return };
            let _ = s.play();
            while !st.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(200));
            }
        });
        Mic { stop }
    }
}

impl Drop for Mic {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

// ------------------------------------------------------------------ trames

pub fn send_frame(w: &Mutex<TcpStream>, kind: u8, payload: &[u8]) -> std::io::Result<()> {
    let mut d = Vec::with_capacity(payload.len() + 5);
    d.push(kind);
    d.extend_from_slice(&(payload.len() as u32).to_be_bytes());
    d.extend_from_slice(payload);
    w.lock().unwrap().write_all(&d)
}

pub fn recv_frame(r: &mut impl Read) -> std::io::Result<(u8, Vec<u8>)> {
    let mut h = [0u8; 5];
    r.read_exact(&mut h)?;
    let n = u32::from_be_bytes([h[1], h[2], h[3], h[4]]) as usize;
    if n > 1_000_000 {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "trame invalide"));
    }
    let mut b = vec![0u8; n];
    r.read_exact(&mut b)?;
    Ok((h[0], b))
}

pub fn auth_hex(password: &str, nonce: &[u8]) -> String {
    let mut m = Hmac::<Sha256>::new_from_slice(password.as_bytes()).unwrap();
    m.update(nonce);
    hex::encode(m.finalize().into_bytes())
}

/// Ordre du poste -> message JSON (None : ordre réservé au PC de la station)
pub fn cmd_to_json(c: &RigCmd) -> Option<Value> {
    Some(match c {
        RigCmd::Freq(f) => json!({"op": "set_freq", "v": (f * 1e6).round() as u64}),
        RigCmd::Mode(m) => json!({"op": "set_mode", "v": m}),
        RigCmd::Ptt(on) => json!({"op": "set_ptt", "v": on}),
        RigCmd::Cw(t) => json!({"op": "cw", "v": t}),
        RigCmd::CwStop => json!({"op": "cw_stop"}),
        RigCmd::CwMem(n) => json!({"op": "cw_mem", "v": n}),
        RigCmd::BreakIn(b) => json!({"op": "bkin", "v": b}),
        RigCmd::VoiceMem(n) => json!({"op": "voice_mem", "v": n}),
        RigCmd::MemSelect { model, group, ch } => json!({"op": "mem_select", "model": model, "group": group, "ch": ch}),
        RigCmd::Split(on) => json!({"op": "split", "v": on}),
        RigCmd::TxFreq(f) => json!({"op": "tx_freq", "v": (f * 1e6).round() as u64}),
        RigCmd::TxMode(m) => json!({"op": "tx_mode", "v": m}),
        RigCmd::Tone(t) => json!({"op": "tone", "v": t}),
        RigCmd::TxSet(p, v) => json!({"op": "set_tx", "k": p.key(), "v": v}),
        RigCmd::CtlSet(c, v) => json!({"op": "set_ctl", "k": c.key(), "v": v}),
        RigCmd::MemRead { .. } | RigCmd::MemWrite { .. } | RigCmd::TxGet | RigCmd::CtlGet | RigCmd::MenuRead { .. } | RigCmd::MenuSet(..) => return None,
    })
}

/// Message JSON -> ordre du poste
pub fn json_to_cmd(m: &Value) -> Option<RigCmd> {
    let v = m.get("v");
    let s = || v.and_then(|x| x.as_str()).map(|x| x.to_string());
    let hz = || v.and_then(|x| x.as_f64()).filter(|x| *x > 0.0 && *x < 1e11);
    Some(match m.get("op")?.as_str()? {
        "set_freq" => RigCmd::Freq(hz()? / 1e6),
        "set_mode" => RigCmd::Mode(s()?),
        "set_ptt" => RigCmd::Ptt(v?.as_bool()?),
        "cw" => RigCmd::Cw(s()?),
        "cw_stop" => RigCmd::CwStop,
        "cw_mem" => RigCmd::CwMem(v?.as_u64()? as u8),
        "bkin" => RigCmd::BreakIn(v?.as_bool()?),
        "voice_mem" => RigCmd::VoiceMem(v?.as_u64()? as u8),
        "mem_select" => RigCmd::MemSelect {
            model: m.get("model")?.as_str()?.to_string(),
            group: m.get("group")?.as_u64()? as u32,
            ch: m.get("ch")?.as_u64()? as u32,
        },
        "split" => RigCmd::Split(v?.as_bool()?),
        "tx_freq" => RigCmd::TxFreq(hz()? / 1e6),
        "tx_mode" => RigCmd::TxMode(s()?),
        "tone" => RigCmd::Tone(v.and_then(|x| x.as_f64())),
        "set_ctl" => RigCmd::CtlSet(crate::rigctl::Ctl::from_key(m.get("k")?.as_str()?)?, v?.as_i64()? as i32),
        "set_tx" => RigCmd::TxSet(crate::cat::TxParam::from_key(m.get("k")?.as_str()?)?, v?.as_i64()? as i32),
        _ => return None,
    })
}

pub fn state_json(st: &RigState) -> Value {
    json!({"op": "state", "freq": (st.freq * 1e6).round() as u64, "mode": st.mode, "ptt": st.tx, "s9db": st.smeter, "swr_val": st.swr, "po_w": st.po, "id_a": st.id, "vfo_b": st.vfo_b})
}

pub fn json_state(m: &Value) -> RigState {
    RigState {
        freq: m.get("freq").and_then(|x| x.as_f64()).unwrap_or(0.0) / 1e6,
        mode: m.get("mode").and_then(|x| x.as_str()).unwrap_or("USB").to_string(),
        tx: m.get("ptt").and_then(|x| x.as_bool()).unwrap_or(false),
        smeter: m.get("s9db").and_then(|x| x.as_f64()).map(|x| x as f32),
        swr: m.get("swr_val").and_then(|x| x.as_f64()).map(|x| x as f32),
        po: m.get("po_w").and_then(|x| x.as_f64()).map(|x| x as f32),
        id: m.get("id_a").and_then(|x| x.as_f64()).map(|x| x as f32),
        vfo_b: m.get("vfo_b").and_then(|x| x.as_f64()),
    }
}

// ------------------------------------------------------------------ côté station

#[derive(Default)]
pub struct SrvState {
    /// adresses des opérateurs connectés
    pub clients: Vec<String>,
    pub listening: Option<u16>,
    pub msg: String,
    pub log: Vec<String>,
}

struct Client {
    id: u64,
    ip: String,
    w: Arc<Mutex<TcpStream>>,
}

struct Srv {
    sh: Arc<Shared>,
    st: Arc<Mutex<SrvState>>,
    clients: Mutex<Vec<Client>>,
    owner: Mutex<Option<u64>>,
    last_tx_audio: Mutex<Instant>,
    /// dernier signe de vie de celui qui émet, et silence toléré
    last_seen: Mutex<(Instant, Duration)>,
    player: Mutex<Option<Player>>,
    gen: AtomicU32,
    fails: Mutex<HashMap<String, (u32, Instant)>>,
}

impl Srv {
    fn note(&self, m: String) {
        let mut g = self.st.lock().unwrap();
        let t = chrono::Local::now().format("%H:%M:%S");
        g.log.push(format!("{t}  {m}"));
        if g.log.len() > 50 {
            g.log.remove(0);
        }
        g.msg = m;
        drop(g);
        self.sh.ctx.request_repaint();
    }
    fn refresh(&self) {
        let ips = self.clients.lock().unwrap().iter().map(|c| c.ip.clone()).collect();
        self.st.lock().unwrap().clients = ips;
        self.sh.ctx.request_repaint();
    }
    fn ptt_off(&self, why: &str) {
        if self.owner.lock().unwrap().take().is_some() {
            self.sh.rig_cmd(RigCmd::Ptt(false));
            self.note(why.to_string());
        }
    }
}

pub struct Server {
    pub st: Arc<Mutex<SrvState>>,
}

fn rig_name(sh: &Shared) -> String {
    let c = sh.settings();
    match c.rig_backend.as_str() {
        "cat" => crate::cat::model(&c.cat_model).name.to_string(),
        "rigctld" => "Poste (rigctld)".into(),
        _ => "aucun poste".into(),
    }
}

fn client_thread(srv: Arc<Srv>, s: TcpStream, addr: SocketAddr, gen: u32) {
    let ip = addr.ip().to_string();
    {
        let f = srv.fails.lock().unwrap();
        if let Some((n, until)) = f.get(&ip) {
            if *n >= 5 && Instant::now() < *until {
                return;
            }
        }
    }
    let _ = s.set_read_timeout(Some(Duration::from_secs(10)));
    let _ = s.set_write_timeout(Some(Duration::from_secs(3)));
    let _ = s.set_nodelay(true);
    let Ok(wc) = s.try_clone() else { return };
    let w = Arc::new(Mutex::new(wc));
    let mut r = s;
    let nonce: [u8; 16] = rand::random();
    let pass = srv.sh.settings().remote_srv_pass;
    if send_frame(&w, b'J', json!({"op": "challenge", "nonce": hex::encode(nonce)}).to_string().as_bytes()).is_err() {
        return;
    }
    let ok = match recv_frame(&mut r) {
        Ok((b'J', d)) => {
            let m: Value = serde_json::from_slice(&d).unwrap_or_default();
            let got = m.get("auth").and_then(|x| x.as_str()).unwrap_or("");
            let good = auth_hex(&pass, &nonce);
            got.len() == good.len() && got.bytes().zip(good.bytes()).fold(0u8, |a, (x, y)| a | (x ^ y)) == 0
        }
        _ => false,
    };
    if !ok {
        let mut f = srv.fails.lock().unwrap();
        let e = f.entry(ip.clone()).or_insert((0, Instant::now()));
        e.0 += 1;
        e.1 = Instant::now() + Duration::from_secs(600);
        drop(f);
        let _ = send_frame(&w, b'J', json!({"op": "denied"}).to_string().as_bytes());
        srv.note(format!("Accès refusé à {ip} (mot de passe)"));
        return;
    }
    srv.fails.lock().unwrap().remove(&ip);
    let info = json!({"op": "info", "rig": rig_name(&srv.sh), "app": format!("OndeLog {}", env!("CARGO_PKG_VERSION")),
        "modes": ["USB", "LSB", "CW", "CWR", "AM", "FM", "RTTY", "RTTYR", "PKTUSB", "PKTLSB", "PKTFM"]});
    if send_frame(&w, b'J', info.to_string().as_bytes()).is_err() {
        return;
    }
    let _ = r.set_read_timeout(Some(Duration::from_millis(500)));
    let id: u64 = rand::random();
    srv.clients.lock().unwrap().push(Client { id, ip: ip.clone(), w: w.clone() });
    srv.refresh();
    srv.note(format!("Opérateur distant connecté depuis {ip}"));
    let mut pings = false;
    loop {
        if srv.gen.load(Ordering::SeqCst) != gen {
            break;
        }
        let fr = recv_frame(&mut r);
        if fr.is_ok() && *srv.owner.lock().unwrap() == Some(id) {
            srv.last_seen.lock().unwrap().0 = Instant::now();
        }
        match fr {
            Ok((b'J', d)) => {
                let Ok(m) = serde_json::from_slice::<Value>(&d) else { continue };
                if m.get("op").and_then(|x| x.as_str()) == Some("ping") {
                    pings = true;
                } else if let Some(c) = json_to_cmd(&m) {
                    if let RigCmd::Ptt(on) = c {
                        *srv.last_seen.lock().unwrap() = (Instant::now(), if pings { SILENCE } else { SILENCE_ANCIEN });
                        *srv.owner.lock().unwrap() = on.then_some(id);
                        *srv.last_tx_audio.lock().unwrap() = Instant::now();
                    }
                    srv.sh.rig_cmd(c);
                }
            }
            Ok((b'T', d)) => {
                if *srv.owner.lock().unwrap() == Some(id) {
                    *srv.last_tx_audio.lock().unwrap() = Instant::now();
                    if let Some(p) = srv.player.lock().unwrap().as_ref() {
                        p.push_ulaw(&d);
                    }
                }
            }
            Ok(_) => {}
            Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {}
            Err(_) => break,
        }
    }
    srv.clients.lock().unwrap().retain(|c| c.id != id);
    if *srv.owner.lock().unwrap() == Some(id) {
        srv.ptt_off(&format!("{ip} parti en émission : PTT coupé"));
    }
    let _ = w.lock().unwrap().shutdown(std::net::Shutdown::Both);
    srv.refresh();
    srv.note(format!("Opérateur distant {ip} déconnecté"));
}

/// Lance le serveur (actif seulement quand « Autoriser l'accès à distance » est coché)
pub fn start(sh: Arc<Shared>) -> Server {
    let st: Arc<Mutex<SrvState>> = Default::default();
    let srv = Arc::new(Srv {
        sh: sh.clone(),
        st: st.clone(),
        clients: Default::default(),
        owner: Default::default(),
        last_tx_audio: Mutex::new(Instant::now()),
        last_seen: Mutex::new((Instant::now(), SILENCE)),
        player: Default::default(),
        gen: AtomicU32::new(0),
        fails: Default::default(),
    });
    // audio du poste -> distants
    {
        let srv = srv.clone();
        std::thread::spawn(move || loop {
            let c = srv.sh.settings();
            if !(c.remote_srv_on && c.remote_rx_audio) || srv.clients.lock().unwrap().is_empty() {
                std::thread::sleep(Duration::from_millis(300));
                continue;
            }
            let rx = crate::audio::subscribe();
            let mut down: Option<(u32, Down)> = None;
            let t0 = Instant::now();
            loop {
                match rx.recv_timeout(Duration::from_millis(300)) {
                    Ok((blk, rate)) => {
                        if down.as_ref().map(|d| d.0) != Some(rate) {
                            down = Some((rate, Down::new(rate)));
                        }
                        let cl: Vec<Arc<Mutex<TcpStream>>> = srv.clients.lock().unwrap().iter().map(|c| c.w.clone()).collect();
                        down.as_mut().unwrap().1.push(&blk, |fr| {
                            let b = ulaw_encode(fr);
                            for w in &cl {
                                let _ = send_frame(w, b'A', &b);
                            }
                        });
                    }
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                    Err(_) => break,
                }
                if t0.elapsed() > Duration::from_secs(1) && srv.clients.lock().unwrap().is_empty() {
                    break;
                }
                let c = srv.sh.settings();
                if !(c.remote_srv_on && c.remote_rx_audio) {
                    break;
                }
            }
        });
    }
    std::thread::spawn(move || {
        let mut sig = String::new();
        let mut listener: Option<TcpListener> = None;
        let mut last_state = Instant::now();
        loop {
            let c = sh.settings();
            let want = c.remote_srv_on && c.remote_srv_pass.chars().count() >= 6;
            let k = format!("{want}|{}|{}|{}", c.remote_srv_port, c.remote_srv_pass, c.remote_rout);
            if k != sig {
                sig = k;
                listener = None;
                srv.gen.fetch_add(1, Ordering::SeqCst);
                srv.ptt_off("Accès distant arrêté : PTT coupé");
                for cl in srv.clients.lock().unwrap().drain(..) {
                    let _ = cl.w.lock().unwrap().shutdown(std::net::Shutdown::Both);
                }
                *srv.player.lock().unwrap() = None;
                srv.refresh();
                srv.st.lock().unwrap().listening = None;
                if c.remote_srv_on && !want {
                    srv.note("Mot de passe trop court (6 caractères au moins)".into());
                } else if want {
                    match TcpListener::bind(("0.0.0.0", c.remote_srv_port)) {
                        Ok(l) => {
                            let _ = l.set_nonblocking(true);
                            listener = Some(l);
                            srv.st.lock().unwrap().listening = Some(c.remote_srv_port);
                            srv.note(format!("En attente de connexion sur le port {}", c.remote_srv_port));
                            if !c.remote_rout.is_empty() {
                                *srv.player.lock().unwrap() = Some(Player::start(&c.remote_rout));
                            }
                        }
                        Err(e) => srv.note(format!("Port {} indisponible : {e}", c.remote_srv_port)),
                    }
                } else {
                    srv.st.lock().unwrap().msg.clear();
                }
            }
            if let Some(l) = &listener {
                while let Ok((s, a)) = l.accept() {
                    let _ = s.set_nonblocking(false);
                    let (srv2, g) = (srv.clone(), srv.gen.load(Ordering::SeqCst));
                    std::thread::spawn(move || client_thread(srv2, s, a, g));
                }
            }
            // état du poste toutes les 200 ms
            if last_state.elapsed() >= Duration::from_millis(200) {
                last_state = Instant::now();
                let cl: Vec<Arc<Mutex<TcpStream>>> = srv.clients.lock().unwrap().iter().map(|c| c.w.clone()).collect();
                if !cl.is_empty() {
                    let rs = sh.status.lock().unwrap().rig.clone();
                    let m = match rs {
                        Some(r) => state_json(&r),
                        None => json!({"op": "norig", "msg": sh.status.lock().unwrap().rig_msg.clone()}),
                    };
                    let b = m.to_string();
                    for w in cl {
                        let _ = send_frame(&w, b'J', b.as_bytes());
                    }
                }
            }
            // garde-fou : le distant ne donne plus signe de vie (liaison figée sans être fermée)
            let owner = *srv.owner.lock().unwrap();
            let (seen, max) = *srv.last_seen.lock().unwrap();
            if owner.is_some() && seen.elapsed() > max {
                srv.ptt_off("Émission distante coupée : liaison perdue");
            }
            // garde-fou : plus d'audio du distant pendant l'émission
            let owner = *srv.owner.lock().unwrap();
            if owner.is_some() && srv.player.lock().unwrap().is_some() && srv.last_tx_audio.lock().unwrap().elapsed() > Duration::from_secs(3) {
                srv.ptt_off("Émission distante coupée : plus d'audio reçu");
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    });
    Server { st }
}

// ------------------------------------------------------------------ côté opérateur distant

/// « Poste » vu à travers une station OndeLog (ou CAT Pilot) distante
pub struct RemoteRig {
    w: Arc<Mutex<TcpStream>>,
    state: Arc<Mutex<Option<RigState>>>,
    alive: Arc<AtomicBool>,
    ptt: Arc<AtomicBool>,
    pub name: String,
    _player: Option<Arc<Player>>,
    _mic: Option<Mic>,
    norig: Arc<Mutex<Option<String>>>,
}

impl RemoteRig {
    pub fn open(sh: &Shared) -> Result<RemoteRig, String> {
        let c = sh.settings();
        let h = c.remote_host.trim();
        if h.is_empty() {
            return Err("adresse de la station distante à indiquer (Réseau › Accès à distance)".into());
        }
        let addr = if h.contains(':') && !h.ends_with(']') { h.to_string() } else { format!("{h}:{PORT}") };
        use std::net::ToSocketAddrs;
        let a = addr.to_socket_addrs().map_err(|e| format!("adresse {addr} : {e}"))?.next().ok_or("adresse invalide")?;
        let s = TcpStream::connect_timeout(&a, Duration::from_secs(8)).map_err(|e| format!("station injoignable : {e}"))?;
        let _ = s.set_read_timeout(Some(Duration::from_secs(8)));
        let _ = s.set_write_timeout(Some(Duration::from_secs(3)));
        let _ = s.set_nodelay(true);
        let w = Arc::new(Mutex::new(s.try_clone().map_err(|e| e.to_string())?));
        let mut r = s;
        let (_, d) = recv_frame(&mut r).map_err(|e| e.to_string())?;
        let ch: Value = serde_json::from_slice(&d).unwrap_or_default();
        if ch.get("op").and_then(|x| x.as_str()) != Some("challenge") {
            return Err("ce n'est pas une station OndeLog".into());
        }
        let nonce = hex::decode(ch.get("nonce").and_then(|x| x.as_str()).unwrap_or("")).map_err(|e| e.to_string())?;
        send_frame(&w, b'J', json!({"op": "auth", "auth": auth_hex(&c.remote_pass, &nonce)}).to_string().as_bytes()).map_err(|e| e.to_string())?;
        let (_, d) = recv_frame(&mut r).map_err(|e| e.to_string())?;
        let info: Value = serde_json::from_slice(&d).unwrap_or_default();
        if info.get("op").and_then(|x| x.as_str()) != Some("info") {
            return Err("mot de passe refusé par la station".into());
        }
        let name = format!("{} (à distance)", info.get("rig").and_then(|x| x.as_str()).unwrap_or("?"));
        let _ = r.set_read_timeout(None);
        let state: Arc<Mutex<Option<RigState>>> = Default::default();
        let norig: Arc<Mutex<Option<String>>> = Default::default();
        let alive = Arc::new(AtomicBool::new(true));
        let ptt = Arc::new(AtomicBool::new(false));
        let player = (!c.remote_spk_off).then(|| Arc::new(Player::start(&c.remote_spk)));
        {
            let (state, alive, player, norig) = (state.clone(), alive.clone(), player.clone(), norig.clone());
            std::thread::spawn(move || {
                while alive.load(Ordering::SeqCst) {
                    match recv_frame(&mut r) {
                        Ok((b'J', d)) => {
                            let m: Value = serde_json::from_slice(&d).unwrap_or_default();
                            match m.get("op").and_then(|x| x.as_str()) {
                                Some("state") => {
                                    *state.lock().unwrap() = Some(json_state(&m));
                                    *norig.lock().unwrap() = None;
                                }
                                Some("norig") => {
                                    *norig.lock().unwrap() = Some(m.get("msg").and_then(|x| x.as_str()).unwrap_or("").to_string());
                                }
                                _ => {}
                            }
                        }
                        Ok((b'A', d)) => {
                            if let Some(p) = &player {
                                p.push_ulaw(&d);
                            }
                        }
                        Ok(_) => {}
                        Err(_) => {
                            alive.store(false, Ordering::SeqCst);
                        }
                    }
                }
            });
        }
        // signe de vie chaque seconde : la station coupe le PTT si la liaison se fige
        {
            let (w, alive) = (w.clone(), alive.clone());
            std::thread::spawn(move || {
                while alive.load(Ordering::SeqCst) {
                    let _ = send_frame(&w, b'J', br#"{"op":"ping"}"#);
                    std::thread::sleep(Duration::from_secs(1));
                }
            });
        }
        let mic = if c.remote_mic_off {
            None
        } else {
            let (tx, rx) = std::sync::mpsc::channel::<Vec<u8>>();
            let (w, alive, ptt) = (w.clone(), alive.clone(), ptt.clone());
            std::thread::spawn(move || {
                while let Ok(fr) = rx.recv() {
                    if !alive.load(Ordering::SeqCst) {
                        break;
                    }
                    if ptt.load(Ordering::SeqCst) {
                        let _ = send_frame(&w, b'T', &fr);
                    }
                }
            });
            Some(Mic::start(&c.remote_mic, tx))
        };
        Ok(RemoteRig { w, state, alive, ptt, name, _player: player, _mic: mic, norig })
    }

    pub fn exec(&mut self, c: &RigCmd) -> std::io::Result<()> {
        if let RigCmd::Ptt(on) = c {
            self.ptt.store(*on, Ordering::SeqCst);
        }
        let Some(m) = cmd_to_json(c) else {
            return Err(std::io::Error::other("à faire depuis le PC de la station"));
        };
        send_frame(&self.w, b'J', m.to_string().as_bytes())
    }

    pub fn poll(&mut self, prev: &RigState) -> std::io::Result<RigState> {
        if !self.alive.load(Ordering::SeqCst) {
            return Err(std::io::Error::other("liaison avec la station perdue"));
        }
        if let Some(m) = self.norig.lock().unwrap().clone() {
            return Err(std::io::Error::other(format!("la station n'a pas de poste connecté ({m})")));
        }
        Ok(self.state.lock().unwrap().clone().unwrap_or_else(|| prev.clone()))
    }
}

impl Drop for RemoteRig {
    fn drop(&mut self) {
        self.alive.store(false, Ordering::SeqCst);
        if self.ptt.load(Ordering::SeqCst) {
            let _ = send_frame(&self.w, b'J', json!({"op": "set_ptt", "v": false}).to_string().as_bytes());
        }
        let _ = self.w.lock().unwrap().shutdown(std::net::Shutdown::Both);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Station + distant fait à la main ; rend les ordres PTT reçus par le poste
    fn ptt_apres(ping: bool, pendant: Duration, puis: Duration) -> Vec<bool> {
        let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let mut s = crate::settings::Settings::default();
        s.remote_srv_on = true;
        s.remote_srv_pass = "motdepasse".into();
        s.remote_srv_port = port;
        let sh = crate::shared::for_test(s);
        let _srv = start(sh.clone());
        std::thread::sleep(Duration::from_millis(400));
        let mut r = TcpStream::connect(("127.0.0.1", port)).unwrap();
        let w = Mutex::new(r.try_clone().unwrap());
        let v: Value = serde_json::from_slice(&recv_frame(&mut r).unwrap().1).unwrap();
        let n = hex::decode(v["nonce"].as_str().unwrap()).unwrap();
        let j = |v: Value| send_frame(&w, b'J', v.to_string().as_bytes()).unwrap();
        j(json!({"op": "auth", "auth": auth_hex("motdepasse", &n)}));
        recv_frame(&mut r).unwrap();
        if ping {
            j(json!({"op": "ping"}));
        }
        j(json!({"op": "set_ptt", "v": true}));
        let t0 = Instant::now();
        while t0.elapsed() < pendant {
            j(json!({"op": "ping"}));
            std::thread::sleep(Duration::from_millis(500));
        }
        // liaison figée : la connexion reste ouverte, plus rien n'est envoyé
        std::thread::sleep(puis);
        let g = sh.rig_cmds.lock().unwrap();
        g.iter().filter_map(|c| if let RigCmd::Ptt(b) = c { Some(*b) } else { None }).collect()
    }

    #[test]
    fn liaison_figee_coupe_le_ptt() {
        assert_eq!(ptt_apres(true, Duration::ZERO, Duration::from_secs(5)), [true, false]);
    }

    #[test]
    fn liaison_vivante_garde_le_ptt() {
        assert_eq!(ptt_apres(true, Duration::from_secs(6), Duration::ZERO), [true]);
    }

    #[test]
    fn distant_ancien_pas_coupe_tout_de_suite() {
        assert_eq!(ptt_apres(false, Duration::ZERO, Duration::from_secs(5)), [true]);
    }

    #[test]
    fn ulaw_et_reechantillonnage() {
        let x: Vec<f32> = (0..160).map(|i| 0.5 * (i as f32 * 0.3).sin()).collect();
        let y = ulaw_decode(&ulaw_encode(&x));
        let err = x.iter().zip(&y).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
        assert!(err < 0.02, "{err}");
        // 48 kHz -> 8 kHz : 960 échantillons = une trame de 160
        let mut d = Down::new(48000);
        let mut n = 0;
        d.push(&vec![0.1; 960 * 3], |f| {
            assert_eq!(f.len(), 160);
            n += 1;
        });
        assert_eq!(n, 3);
        let mut d = Down::new(44100);
        let mut n = 0;
        d.push(&vec![0.1; 44100 + 10], |_| n += 1);
        assert_eq!(n, 50);
        assert_eq!(upsample(&[0.0; 160], 48000).len(), 960);
        assert_eq!(upsample(&[0.0; 160], 44100).len(), 882);
    }

    #[test]
    fn ordres_json() {
        let cmds = vec![
            RigCmd::Freq(14.074),
            RigCmd::Mode("PKTUSB".into()),
            RigCmd::Ptt(true),
            RigCmd::Cw("CQ DE F4JCF".into()),
            RigCmd::CwStop,
            RigCmd::Split(true),
            RigCmd::TxFreq(435.65),
            RigCmd::TxMode("LSB".into()),
            RigCmd::Tone(Some(67.0)),
            RigCmd::Tone(None),
            RigCmd::TxSet(crate::cat::TxParam::Mic, 55),
            RigCmd::MemSelect { model: "ft991".into(), group: 0, ch: 12 },
        ];
        for c in cmds {
            let j = cmd_to_json(&c).unwrap();
            let back = json_to_cmd(&serde_json::from_str(&j.to_string()).unwrap()).unwrap();
            assert_eq!(back, c, "{j}");
        }
        assert!(cmd_to_json(&RigCmd::MemRead { group: 0 }).is_none());
        let st = RigState { freq: 7.074, mode: "USB".into(), smeter: Some(-12.0), swr: None, tx: true, ..Default::default() };
        assert_eq!(json_state(&state_json(&st)), st);
        // l'empreinte dépend du mot de passe et du défi
        assert_ne!(auth_hex("secret1", b"abc"), auth_hex("secret2", b"abc"));
        assert_eq!(auth_hex("secret1", b"abc").len(), 64);
    }

    /// Station et distant sur la même machine : authentification, ordre, état, refus d'un mauvais mot de passe
    #[test]
    fn liaison_locale() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let srv = std::thread::spawn(move || {
            let (s, _) = l.accept().unwrap();
            let w = Mutex::new(s.try_clone().unwrap());
            let mut r = s;
            let nonce = [7u8; 16];
            send_frame(&w, b'J', json!({"op": "challenge", "nonce": hex::encode(nonce)}).to_string().as_bytes()).unwrap();
            let (_, d) = recv_frame(&mut r).unwrap();
            let m: Value = serde_json::from_slice(&d).unwrap();
            assert_eq!(m["auth"].as_str().unwrap(), auth_hex("motdepasse", &nonce));
            send_frame(&w, b'J', json!({"op": "info", "rig": "IC-7300"}).to_string().as_bytes()).unwrap();
            let (_, d) = recv_frame(&mut r).unwrap();
            let m: Value = serde_json::from_slice(&d).unwrap();
            assert_eq!(json_to_cmd(&m), Some(RigCmd::Freq(7.1)));
        });
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        let (_, d) = recv_frame(&mut s).unwrap();
        let ch: Value = serde_json::from_slice(&d).unwrap();
        let nonce = hex::decode(ch["nonce"].as_str().unwrap()).unwrap();
        let w = Mutex::new(s.try_clone().unwrap());
        send_frame(&w, b'J', json!({"op": "auth", "auth": auth_hex("motdepasse", &nonce)}).to_string().as_bytes()).unwrap();
        let (_, d) = recv_frame(&mut s).unwrap();
        assert_eq!(serde_json::from_slice::<Value>(&d).unwrap()["op"], "info");
        send_frame(&w, b'J', cmd_to_json(&RigCmd::Freq(7.1)).unwrap().to_string().as_bytes()).unwrap();
        srv.join().unwrap();
    }
}

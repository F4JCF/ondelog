//! Liaison avec le modem VARA (EA5HVK, programme séparé à installer) par son interface TCP :
//! port de commande (8300 par défaut) et port de données (port + 1).
//! OndeLog ne contient pas le modem : il le pilote, commande le PTT par le CAT et note les QSO.
use crate::shared::Shared;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Le PTT n'est jamais laissé plus longtemps que cela, même si VARA ne le relâche pas
pub const PTT_MAX_S: f64 = 60.0;

/// Variantes de VARA et leur sous-mode ADIF (mode ADIF « DYNAMIC »)
pub const VARIANTS: &[(&str, &str)] = &[
    ("hf", "VARA HF"),
    ("fm1200", "VARA FM 1200"),
    ("fm9600", "VARA FM 9600"),
    ("sat", "VARA SATELLITE"),
];

pub fn submode(variant: &str) -> &'static str {
    VARIANTS.iter().find(|(k, _)| *k == variant).map(|(_, v)| *v).unwrap_or("VARA HF")
}

/// Message reçu de VARA sur le port de commande
#[derive(Debug, PartialEq)]
pub enum Event {
    Ok,
    Wrong,
    Ptt(bool),
    Busy(bool),
    Buffer(u32),
    Connected { a: String, b: String, bw: String },
    Disconnected,
    Pending,
    CancelPending,
    Registered(String),
    Link(bool),
    Sn(f32),
    CqFrame(String),
    MissingSoundcard,
    Alive,
    Version(String),
    Other(String),
}

pub fn parse(line: &str) -> Event {
    let line = line.trim();
    let w: Vec<&str> = line.split_whitespace().collect();
    let up = |i: usize| w.get(i).map(|s| s.to_ascii_uppercase()).unwrap_or_default();
    match up(0).as_str() {
        "OK" => Event::Ok,
        "WRONG" => Event::Wrong,
        "PTT" => Event::Ptt(up(1) == "ON"),
        "BUSY" => Event::Busy(up(1) == "ON"),
        "BUFFER" => Event::Buffer(w.get(1).and_then(|s| s.parse().ok()).unwrap_or(0)),
        "CONNECTED" if w.len() >= 3 => {
            // « CONNECTED A B 2300 » ou « CONNECTED A B via D1 D2 2300 »
            let bw = if w.len() > 3 && w.last().map(|s| s.chars().all(|c| c.is_ascii_digit())).unwrap_or(false) {
                w.last().unwrap().to_string()
            } else {
                String::new()
            };
            Event::Connected { a: up(1), b: up(2), bw }
        }
        "DISCONNECTED" => Event::Disconnected,
        "PENDING" => Event::Pending,
        "CANCELPENDING" => Event::CancelPending,
        "REGISTERED" => Event::Registered(up(1)),
        "LINK" => Event::Link(up(1) == "REGISTERED"),
        "SN" => Event::Sn(w.get(1).and_then(|s| s.replace(',', ".").parse().ok()).unwrap_or(0.0)),
        "CQFRAME" => Event::CqFrame(up(1)),
        "MISSING" => Event::MissingSoundcard,
        "IAMALIVE" => Event::Alive,
        "VERSION" => Event::Version(w[1..].join(" ")),
        _ => Event::Other(line.to_string()),
    }
}

/// Liaison terminée, à noter au carnet
#[derive(Clone, Debug)]
pub struct Ended {
    pub call: String,
    pub start: String,
    pub sn: Option<f32>,
}

#[derive(Default)]
pub struct State {
    /// connecté au programme VARA
    pub tnc: bool,
    pub msg: String,
    pub version: String,
    /// liaison radio en cours : (indicatif du correspondant, bande passante, début UTC)
    pub link: Option<(String, String, String)>,
    pub pending: bool,
    pub busy: bool,
    pub ptt: bool,
    pub ptt_since: f64,
    pub buffer: u32,
    pub sn: Option<f32>,
    pub registered: bool,
    /// texte : (émis ?, texte)
    pub text: Vec<(bool, String)>,
    /// indicatifs entendus en CQ (trame CQFRAME)
    pub heard: Vec<(String, String)>,
    pub ended: Vec<Ended>,
}

impl State {
    pub fn push(&mut self, tx: bool, s: &str) {
        if s.is_empty() {
            return;
        }
        match self.text.last_mut() {
            Some((t, txt)) if *t == tx => txt.push_str(s),
            _ => self.text.push((tx, s.to_string())),
        }
        let total: usize = self.text.iter().map(|(_, t)| t.len()).sum();
        if total > 20_000 && self.text.len() > 1 {
            self.text.remove(0);
        }
    }
    fn note(&mut self, s: &str) {
        let nl = if self.text.is_empty() { "" } else { "\n" };
        self.push(false, &format!("{nl}— {s} —\n"));
    }
}

pub struct Config {
    pub host: String,
    pub port: u16,
    pub mycall: String,
    pub variant: String,
    pub bw: u32,
    pub ptt_cat: bool,
}

pub struct Engine {
    pub st: Arc<Mutex<State>>,
    run: Arc<AtomicBool>,
    cmd: Arc<Mutex<Option<TcpStream>>>,
    data: Arc<Mutex<Option<TcpStream>>>,
    sh: Arc<Shared>,
    ptt_cat: bool,
}

impl Drop for Engine {
    fn drop(&mut self) {
        if self.st.lock().unwrap().link.is_some() {
            self.command("DISCONNECT");
        }
        self.run.store(false, Ordering::SeqCst);
        if self.ptt_cat && self.st.lock().unwrap().ptt {
            self.sh.rig_cmd(crate::cat::RigCmd::Ptt(false));
        }
        for s in [&self.cmd, &self.data] {
            if let Some(t) = s.lock().unwrap().take() {
                let _ = t.shutdown(std::net::Shutdown::Both);
            }
        }
    }
}

fn now_utc() -> String {
    chrono::Utc::now().format("%Y-%m-%d %H:%M:%S").to_string()
}

fn open(host: &str, port: u16) -> std::io::Result<TcpStream> {
    let addr = (host, port)
        .to_socket_addrs()?
        .next()
        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::NotFound, "adresse inconnue"))?;
    let s = TcpStream::connect_timeout(&addr, Duration::from_secs(3))?;
    let _ = s.set_nodelay(true);
    Ok(s)
}

impl Engine {
    pub fn start(sh: Arc<Shared>, cfg: Config) -> Engine {
        let st = Arc::new(Mutex::new(State { msg: "connexion à VARA…".into(), ..Default::default() }));
        let run = Arc::new(AtomicBool::new(true));
        let cmd: Arc<Mutex<Option<TcpStream>>> = Arc::new(Mutex::new(None));
        let data: Arc<Mutex<Option<TcpStream>>> = Arc::new(Mutex::new(None));
        let e = Engine { st: st.clone(), run: run.clone(), cmd: cmd.clone(), data: data.clone(), sh: sh.clone(), ptt_cat: cfg.ptt_cat };
        std::thread::spawn(move || {
            while run.load(Ordering::SeqCst) {
                session(&sh, &cfg, &st, &run, &cmd, &data);
                if !run.load(Ordering::SeqCst) {
                    break;
                }
                // nouvel essai toutes les 5 s (VARA lancé après OndeLog, ou redémarré)
                for _ in 0..50 {
                    if !run.load(Ordering::SeqCst) {
                        return;
                    }
                    std::thread::sleep(Duration::from_millis(100));
                }
            }
        });
        e
    }

    pub fn command(&self, c: &str) {
        if let Some(s) = self.cmd.lock().unwrap().as_mut() {
            let _ = s.write_all(format!("{c}\r").as_bytes());
        }
    }

    /// Texte à émettre vers le correspondant (liaison établie)
    pub fn send_text(&self, t: &str) -> bool {
        let mut g = self.data.lock().unwrap();
        let Some(s) = g.as_mut() else { return false };
        let t = format!("{}\r", t.trim_end());
        if s.write_all(t.as_bytes()).is_err() {
            return false;
        }
        drop(g);
        self.st.lock().unwrap().push(true, &t.replace('\r', "\n"));
        true
    }

    pub fn connect(&self, mycall: &str, dest: &str) {
        self.command(&format!("CONNECT {} {}", mycall.to_uppercase(), dest.trim().to_uppercase()));
        self.st.lock().unwrap().msg = format!("appel de {}…", dest.trim().to_uppercase());
    }
}

fn session(
    sh: &Arc<Shared>,
    cfg: &Config,
    st: &Arc<Mutex<State>>,
    run: &Arc<AtomicBool>,
    cmd: &Arc<Mutex<Option<TcpStream>>>,
    data: &Arc<Mutex<Option<TcpStream>>>,
) {
    let c = match open(&cfg.host, cfg.port) {
        Ok(c) => c,
        Err(e) => {
            st.lock().unwrap().msg = format!("VARA injoignable sur {}:{} ({e}) : lancez VARA puis patientez", cfg.host, cfg.port);
            sh.ctx.request_repaint();
            return;
        }
    };
    let d = match open(&cfg.host, cfg.port.wrapping_add(1)) {
        Ok(d) => d,
        Err(e) => {
            st.lock().unwrap().msg = format!("port de données {} injoignable ({e})", cfg.port.wrapping_add(1));
            return;
        }
    };
    let _ = c.set_read_timeout(Some(Duration::from_millis(500)));
    let _ = d.set_read_timeout(Some(Duration::from_millis(500)));
    *cmd.lock().unwrap() = c.try_clone().ok();
    *data.lock().unwrap() = d.try_clone().ok();
    {
        let mut g = st.lock().unwrap();
        g.tnc = true;
        g.msg = "VARA connecté, en écoute".into();
    }
    let say = |s: &str| {
        if let Some(t) = cmd.lock().unwrap().as_mut() {
            let _ = t.write_all(format!("{s}\r").as_bytes());
        }
    };
    if !cfg.mycall.is_empty() {
        say(&format!("MYCALL {}", cfg.mycall.to_uppercase()));
    }
    say("VERSION");
    if cfg.variant == "hf" {
        say(&format!("BW{}", cfg.bw));
    }
    say("COMPRESSION TEXT");
    // échange clavier à clavier : écoute + CQ + S/B (inclut LISTEN ON)
    say("CHAT ON");
    // flux de données reçu
    let alive = Arc::new(AtomicBool::new(true));
    {
        let (st, run, alive, sh) = (st.clone(), run.clone(), alive.clone(), sh.clone());
        let mut d = d;
        std::thread::spawn(move || {
            let mut buf = [0u8; 4096];
            let mut pend: Vec<u8> = Vec::new();
            while run.load(Ordering::SeqCst) && alive.load(Ordering::SeqCst) {
                match d.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => {
                        pend.extend_from_slice(&buf[..n]);
                        // on n'affiche que des caractères UTF-8 complets
                        let cut = match std::str::from_utf8(&pend) {
                            Ok(_) => pend.len(),
                            Err(e) if e.error_len().is_none() => e.valid_up_to(),
                            Err(_) => pend.len(),
                        };
                        let rest = pend.split_off(cut);
                        let t = String::from_utf8_lossy(&pend).replace("\r\n", "\n").replace('\r', "\n");
                        pend = rest;
                        st.lock().unwrap().push(false, &t);
                        sh.ctx.request_repaint();
                    }
                    Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {}
                    Err(_) => break,
                }
            }
        });
    }
    // port de commande
    let mut r = BufReader::new(c);
    let mut acc: Vec<u8> = Vec::new();
    while run.load(Ordering::SeqCst) {
        // garde-fou PTT
        {
            let mut g = st.lock().unwrap();
            if g.ptt && crate::txaudio::now_secs() - g.ptt_since > PTT_MAX_S {
                g.ptt = false;
                g.msg = format!("PTT relâché par sécurité après {PTT_MAX_S:.0} s");
                drop(g);
                if cfg.ptt_cat {
                    sh.rig_cmd(crate::cat::RigCmd::Ptt(false));
                }
                say("ABORT");
            }
        }
        // en cas d'attente dépassée, read_until garde dans acc ce qui est déjà lu : la ligne se complète au tour suivant
        match r.read_until(b'\r', &mut acc) {
            Ok(0) => break,
            Ok(_) => {}
            Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => continue,
            Err(_) => break,
        }
        if acc.last() != Some(&b'\r') {
            continue;
        }
        let line = String::from_utf8_lossy(&acc).trim().to_string();
        acc.clear();
        if line.is_empty() {
            continue;
        }
        let ev = parse(&line);
        let mut g = st.lock().unwrap();
        match ev {
            Event::Ptt(on) => {
                if on != g.ptt && cfg.ptt_cat {
                    sh.rig_cmd(crate::cat::RigCmd::Ptt(on));
                }
                g.ptt = on;
                if on {
                    g.ptt_since = crate::txaudio::now_secs();
                }
            }
            Event::Busy(b) => g.busy = b,
            Event::Buffer(n) => g.buffer = n,
            Event::Pending => {
                g.pending = true;
                g.msg = "demande de liaison reçue…".into();
            }
            Event::CancelPending => {
                g.pending = false;
                g.msg = "VARA connecté, en écoute".into();
            }
            Event::Connected { a, b, bw } => {
                let my = cfg.mycall.to_uppercase();
                let base = |s: &str| s.split('-').next().unwrap_or("").to_string();
                let other = if base(&a) == base(&my) { b } else { a };
                let other = base(&other);
                g.pending = false;
                g.sn = None;
                g.msg = format!("liaison avec {other}");
                g.note(&format!("liaison avec {other} {} {}", if bw.is_empty() { String::new() } else { format!("({bw} Hz)") }, now_utc()));
                g.link = Some((other, bw, now_utc()));
            }
            Event::Disconnected => {
                if let Some((call, _, start)) = g.link.take() {
                    let sn = g.sn;
                    g.ended.push(Ended { call: call.clone(), start, sn });
                    g.note(&format!("fin de liaison avec {call}"));
                }
                g.pending = false;
                g.buffer = 0;
                g.msg = "VARA connecté, en écoute".into();
            }
            Event::Registered(_) => g.registered = true,
            Event::Sn(v) => g.sn = Some(v),
            Event::CqFrame(call) if !call.is_empty() => {
                g.heard.retain(|(c, _)| *c != call);
                g.heard.insert(0, (call.clone(), chrono::Utc::now().format("%H:%M").to_string()));
                g.heard.truncate(8);
                g.note(&format!("CQ de {call}"));
            }
            Event::MissingSoundcard => g.msg = "VARA ne trouve plus la carte son (souvent du retour HF) : redémarrez le PC".into(),
            Event::Version(v) => g.version = v,
            Event::Wrong => g.msg = "VARA a refusé une commande".into(),
            _ => {}
        }
        drop(g);
        sh.ctx.request_repaint();
    }
    // VARA fermé : on remet tout à zéro, PTT relâché
    alive.store(false, Ordering::SeqCst);
    *cmd.lock().unwrap() = None;
    *data.lock().unwrap() = None;
    let mut g = st.lock().unwrap();
    if g.ptt && cfg.ptt_cat {
        sh.rig_cmd(crate::cat::RigCmd::Ptt(false));
    }
    if let Some((call, _, start)) = g.link.take() {
        let sn = g.sn;
        g.ended.push(Ended { call, start, sn });
    }
    g.ptt = false;
    g.tnc = false;
    g.msg = "VARA s'est déconnecté : nouvel essai dans 5 s".into();
    sh.ctx.request_repaint();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn analyse() {
        assert_eq!(parse("PTT ON"), Event::Ptt(true));
        assert_eq!(parse("ptt off\r"), Event::Ptt(false));
        assert_eq!(parse("BUFFER 120"), Event::Buffer(120));
        assert_eq!(parse("CONNECTED F4JCF EA5XYZ 2300"), Event::Connected { a: "F4JCF".into(), b: "EA5XYZ".into(), bw: "2300".into() });
        assert_eq!(parse("CONNECTED F4JCF F1ABC via F1DIG"), Event::Connected { a: "F4JCF".into(), b: "F1ABC".into(), bw: "".into() });
        assert_eq!(parse("SN -3.5"), Event::Sn(-3.5));
        assert_eq!(parse("CQFRAME DL1ABC 500"), Event::CqFrame("DL1ABC".into()));
        assert_eq!(parse("ÊTRANGE"), Event::Other("ÊTRANGE".into()));
        assert_eq!(submode("fm9600"), "VARA FM 9600");
        assert_eq!(submode("?"), "VARA HF");
    }
}

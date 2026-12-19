//! APRS : position et messages, par Internet (APRS-IS) ou par radio (AFSK 1200 bauds sur 144,800 MHz,
//! modem logiciel : réception sur l'entrée audio du waterfall, émission par la sortie des modes numériques).
//! Couche AX.25 / APRS : crate yodel (MIT ou Apache-2.0).
use chrono::{DateTime, Utc};
use std::collections::{BTreeMap, VecDeque};
use std::io::{BufRead, BufReader, Write};
use std::net::TcpStream;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use yodel::aprs::message::MessageContent;
use yodel::aprs::{AprsPacket, Decoded, DecodedKind};
use yodel::ax25::{Address, UiFrame};

/// Destination « tocall » : APZxxx = logiciel expérimental (pas encore enregistré)
pub const TOCALL: &str = "APZOLG";
/// longueur maximale d'un message APRS
pub const MSG_MAX: usize = 67;

/// Mot de passe APRS-IS (algorithme public, calculé sur l'indicatif sans SSID)
pub fn passcode(call: &str) -> u16 {
    let base: Vec<u8> = call.split('-').next().unwrap_or("").trim().to_uppercase().bytes().collect();
    let mut h: u16 = 0x73e2;
    let mut i = 0;
    while i < base.len() {
        h ^= (base[i] as u16) << 8;
        if let Some(&c) = base.get(i + 1) {
            h ^= c as u16;
        }
        i += 2;
    }
    h & 0x7fff
}

/// Indicatif avec SSID (0 = sans SSID)
pub fn my_call(call: &str, ssid: u8) -> String {
    let c = call.trim().to_uppercase();
    let c = c.split('/').max_by_key(|p| p.len()).unwrap_or("").to_string();
    if ssid == 0 {
        c
    } else {
        format!("{c}-{ssid}")
    }
}

/// Texte reçu : UTF-8 si possible, sinon Latin-1
pub fn text(b: &[u8]) -> String {
    match std::str::from_utf8(b) {
        Ok(s) => s.to_string(),
        Err(_) => b.iter().map(|&c| c as char).collect(),
    }
    .chars()
    .filter(|c| !c.is_control())
    .collect()
}

fn dm(v: f64, deg_w: usize) -> (String, bool) {
    let a = v.abs();
    let mut d = a.floor();
    let mut m = ((a - d) * 60.0 * 100.0).round() / 100.0;
    if m >= 60.0 {
        d += 1.0;
        m = 0.0;
    }
    (format!("{:0w$}{:05.2}", d as u32, m, w = deg_w), v >= 0.0)
}

/// Rapport de position non compressé, station capable de messages (« = »)
pub fn position_info(lat: f64, lon: f64, symbol: &str, comment: &str) -> String {
    let (la, n) = dm(lat.clamp(-89.99, 89.99), 2);
    let (lo, e) = dm(lon.clamp(-179.99, 179.99), 3);
    let mut sy = symbol.chars();
    let t = sy.next().unwrap_or('/');
    let c = sy.next().unwrap_or('-');
    let com: String = comment.chars().filter(|c| c.is_ascii() && !c.is_ascii_control()).take(43).collect();
    format!("={la}{}{t}{lo}{}{c}{com}", if n { 'N' } else { 'S' }, if e { 'E' } else { 'W' })
}

/// Message (« :DESTINATAI:texte{id »)
pub fn message_info(to: &str, txt: &str, id: Option<&str>) -> String {
    let to: String = to.trim().to_uppercase().chars().take(9).collect();
    let t: String = txt.chars().map(|c| if c.is_ascii() && !c.is_ascii_control() && c != '|' && c != '~' && c != '{' { c } else { strip_accent(c) }).take(MSG_MAX).collect();
    match id {
        Some(i) => format!(":{to:<9}:{t}{{{i}"),
        None => format!(":{to:<9}:{t}"),
    }
}

pub fn ack_info(to: &str, id: &str) -> String {
    let to: String = to.trim().to_uppercase().chars().take(9).collect();
    format!(":{to:<9}:ack{id}")
}

/// APRS n'accepte que l'ASCII : é -> e, etc.
fn strip_accent(c: char) -> char {
    match c {
        'à' | 'â' | 'ä' => 'a',
        'é' | 'è' | 'ê' | 'ë' => 'e',
        'î' | 'ï' => 'i',
        'ô' | 'ö' => 'o',
        'ù' | 'û' | 'ü' => 'u',
        'ç' => 'c',
        'À' | 'Â' => 'A',
        'É' | 'È' | 'Ê' => 'E',
        'Ç' => 'C',
        'Ô' => 'O',
        _ => '?',
    }
}

/// Paquet au format texte « SOURCE>DEST,CHEMIN:info »
#[derive(Clone, Debug, PartialEq)]
pub struct Packet {
    pub src: String,
    pub dest: String,
    pub path: Vec<String>,
    pub info: Vec<u8>,
}

impl Packet {
    pub fn parse_line(line: &[u8]) -> Option<Packet> {
        let m = yodel::aprs::monitor::MonitorLine::parse(line).ok()?;
        Some(Packet {
            src: text(m.source),
            dest: text(m.dest),
            path: text(m.path).split(',').filter(|s| !s.is_empty()).map(|s| s.to_string()).collect(),
            info: m.info.to_vec(),
        })
    }
    pub fn line(&self) -> String {
        let mut h = format!("{}>{}", self.src, self.dest);
        for p in &self.path {
            h.push(',');
            h.push_str(p);
        }
        format!("{h}:{}", text(&self.info))
    }
    fn from_frame(f: &UiFrame) -> Packet {
        Packet {
            src: addr_text(&f.src),
            dest: addr_text(&f.dest),
            path: f.hops().map(|h| format!("{}{}", addr_text(&h.address), if h.repeated { "*" } else { "" })).collect(),
            info: f.info.to_vec(),
        }
    }
}

fn addr_text(a: &Address) -> String {
    let c = text(a.callsign.as_bytes());
    match a.ssid.value() {
        0 => c,
        s => format!("{c}-{s}"),
    }
}

fn parse_addr(s: &str) -> Result<Address, String> {
    let s = s.trim().trim_end_matches('*').to_uppercase();
    let (c, ssid) = match s.split_once('-') {
        Some((c, n)) => (c.to_string(), n.parse::<u8>().map_err(|_| format!("SSID invalide : {s}"))?),
        None => (s.clone(), 0),
    };
    Address::new(c.as_bytes(), ssid).map_err(|_| format!("indicatif invalide pour la radio : {s}"))
}

/// Trame AX.25 UI (sans FCS) à partir de l'indicatif, du chemin et du champ d'information
pub fn ui_frame(src: &str, path: &str, info: &str) -> Result<Vec<u8>, String> {
    let dest = parse_addr(TOCALL)?;
    let s = parse_addr(src)?;
    let hops: Vec<Address> = path.split(',').map(|p| p.trim()).filter(|p| !p.is_empty()).map(parse_addr).collect::<Result<_, _>>()?;
    let f = UiFrame::with_path(dest, s, &hops, info.as_bytes()).map_err(|e| e.to_string())?;
    Ok(f.to_vec())
}

/// Signal AFSK 1200 bauds (Bell 202) d'une trame, précédé de fanions pendant `txdelay_ms`
pub fn afsk_wave(frame: &[u8], rate: u32, txdelay_ms: u32) -> Result<Vec<f32>, String> {
    use yodel::{BaudRate, Modulator, ModulatorConfig, SampleRate, TonePair};
    // le modem accepte 8 à 48 kHz : au-delà, synthèse à mi-cadence puis doublement des échantillons
    let (r, rep) = if rate > 48_000 { (rate / 2, 2) } else { (rate, 1) };
    let cfg = ModulatorConfig::new(SampleRate::new(r).map_err(|e| e.to_string())?, BaudRate::BELL_202, TonePair::BELL_202).map_err(|e| e.to_string())?;
    let pre = ((txdelay_ms as usize * 1200) / 8000).max(8);
    let bits = yodel::nrzi::encode_iter(yodel::ax25::hdlc::frame_bits(frame, pre, 4));
    let mut out: Vec<f32> = Vec::new();
    for s in Modulator::new(cfg).f32_samples(bits) {
        for _ in 0..rep {
            out.push(s * 0.8);
        }
    }
    Ok(out)
}

/// Démodulateur : échantillons audio -> paquets
pub struct RfRx {
    rate: u32,
    dec: u32,
    rx: Option<yodel::ax25::FrameReceiver<512>>,
    phase: u32,
}

impl RfRx {
    pub fn new() -> RfRx {
        RfRx { rate: 0, dec: 1, rx: None, phase: 0 }
    }
    pub fn push(&mut self, samples: &[f32], rate: u32) -> Vec<Packet> {
        use yodel::{AfskDemodulator, BaudRate, DemodulatorConfig, SampleRate, TonePair};
        if rate != self.rate || self.rx.is_none() {
            self.rate = rate;
            self.dec = rate.div_ceil(48_000).max(1);
            let r = rate / self.dec;
            self.rx = SampleRate::new(r)
                .ok()
                .and_then(|sr| DemodulatorConfig::new(sr, BaudRate::BELL_202, TonePair::BELL_202).ok())
                .and_then(|c| AfskDemodulator::new(c).ok())
                .map(yodel::ax25::FrameReceiver::new);
        }
        let mut out = vec![];
        let Some(rx) = self.rx.as_mut() else { return out };
        for &s in samples {
            self.phase += 1;
            if self.phase < self.dec {
                continue;
            }
            self.phase = 0;
            if let Some(Ok(bytes)) = rx.push_sample_f32(s.clamp(-1.0, 1.0)) {
                if let Ok(f) = UiFrame::parse(bytes) {
                    out.push(Packet::from_frame(&f));
                }
            }
        }
        out
    }
}

/// Ce qu'un paquet nous apprend
#[derive(Clone, Debug, PartialEq)]
pub enum Heard {
    Pos { name: String, lat: f64, lon: f64, sym: (char, char), comment: String, course_speed: Option<(u16, u16)>, killed: bool },
    Msg { to: String, text: String, id: Option<String> },
    Ack { to: String, id: String },
    Rej { to: String, id: String },
    Status(String),
    Other,
}

fn sym_of(s: yodel::aprs::symbol::Symbol) -> (char, char) {
    let (t, c) = s.to_wire();
    (t as char, c as char)
}

pub fn decode(p: &Packet) -> Heard {
    let d = match yodel::ax25::Address::new(p.dest.split('-').next().unwrap_or("").as_bytes(), p.dest.split('-').nth(1).and_then(|n| n.parse().ok()).unwrap_or(0)) {
        Ok(a) => Decoded::decode_frame(a, &p.info),
        Err(_) => Decoded::decode(&p.info),
    };
    heard_of(&d, &p.src)
}

fn heard_of(d: &Decoded, src: &str) -> Heard {
    let pos = |name: &str, c: yodel::Coordinates, sym, comment: &[u8], cs| Heard::Pos {
        name: name.to_string(),
        lat: c.latitude.to_degrees(),
        lon: c.longitude.to_degrees(),
        sym,
        comment: text(comment).trim().to_string(),
        course_speed: cs,
        killed: false,
    };
    match &d.kind {
        DecodedKind::Packet(p) => match p {
            AprsPacket::Position(x) => pos(src, x.coordinates(), sym_of(x.symbol), x.comment, None),
            AprsPacket::PositionCs(x) => {
                let cs = match x.cs {
                    yodel::aprs::position::CompressedCs::CourseSpeed { course, speed } => Some((course, speed)),
                    _ => None,
                };
                pos(src, x.coordinates(), sym_of(x.position.symbol), x.position.comment, cs.map(|(c, s)| (c as u16, s as u16)))
            }
            AprsPacket::PositionTimestamped(x) => pos(src, x.coordinates(), sym_of(x.position.symbol), x.position.comment, None),
            AprsPacket::PositionWeather(x) => pos(src, x.coordinates(), ('/', '_'), b"", None),
            AprsPacket::Object(o) => {
                let mut h = pos(text(o.name).trim(), o.coordinates(), sym_of(o.symbol), o.comment, None);
                if let Heard::Pos { killed, .. } = &mut h {
                    *killed = !o.live;
                }
                h
            }
            AprsPacket::Item(o) => {
                let mut h = pos(text(o.name).trim(), o.coordinates(), sym_of(o.symbol), o.comment, None);
                if let Heard::Pos { killed, .. } = &mut h {
                    *killed = !o.live;
                }
                h
            }
            AprsPacket::Message(m) => {
                let to = text(m.addressee.as_bytes()).trim().to_string();
                match m.content {
                    MessageContent::Text { text: t, id } => Heard::Msg { to, text: text(t), id: id.map(text) },
                    MessageContent::Ack { id } => Heard::Ack { to, id: text(id) },
                    MessageContent::Reject { id } => Heard::Rej { to, id: text(id) },
                }
            }
            AprsPacket::Status(s) => Heard::Status(text(s.text)),
            _ => Heard::Other,
        },
        DecodedKind::MicE(m) => {
            let cs = if m.speed > 0 || m.course > 0 { Some((m.course, (m.speed as f64 * 1.852).round() as u16)) } else { None };
            pos(src, m.coordinates(), sym_of(m.symbol), m.status, cs)
        }
        _ => Heard::Other,
    }
}

/// Paquet tiers (relayé d'Internet vers la radio) : le paquet d'origine
pub fn inner(p: &Packet) -> Option<Packet> {
    let i = p.info.strip_prefix(b"}")?;
    Packet::parse_line(i)
}

// ---------------------------------------------------------------------------------------------
// État partagé

#[derive(Clone, Debug)]
pub struct Station {
    pub call: String,
    pub lat: f64,
    pub lon: f64,
    pub sym: (char, char),
    pub comment: String,
    pub status: String,
    pub last: DateTime<Utc>,
    pub rf: bool,
    pub path: String,
    pub count: u32,
    pub course_speed: Option<(u16, u16)>,
    pub track: Vec<(f64, f64)>,
    /// objet ou item (nom choisi par une autre station)
    pub object_of: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Msg {
    pub at: DateTime<Utc>,
    pub from: String,
    pub to: String,
    pub text: String,
    pub id: Option<String>,
    pub out: bool,
    pub acked: bool,
    pub rejected: bool,
    pub tries: u32,
    pub next_try: Option<Instant>,
    pub rf: bool,
    pub read: bool,
}

/// Envoi demandé par un fil (accusé de réception) : traité par l'interface
#[derive(Clone, Debug)]
pub struct Outgoing {
    pub info: String,
    pub rf: bool,
}

#[derive(Default)]
pub struct State {
    pub stations: BTreeMap<String, Station>,
    pub msgs: Vec<Msg>,
    pub log: VecDeque<(DateTime<Utc>, bool, String)>,
    pub is_status: String,
    pub is_ok: bool,
    pub rf_heard: u32,
    pub outbox: Vec<Outgoing>,
    /// nouveaux messages à signaler
    pub new_msgs: Vec<(String, String)>,
    pub me: String,
    recent: VecDeque<(Instant, String)>,
    acks: VecDeque<(Instant, String)>,
}

impl State {
    /// Accusé de réception, au plus un toutes les 25 s pour le même message (les copies des relais n'en redemandent pas)
    fn ack(&mut self, to: &str, id: &str, rf: bool) {
        let key = format!("{to}|{id}");
        self.acks.retain(|(t, _)| t.elapsed() < Duration::from_secs(25));
        if self.acks.iter().any(|(_, k)| *k == key) {
            return;
        }
        self.acks.push_back((Instant::now(), key));
        self.outbox.push(Outgoing { info: ack_info(to, id), rf });
    }

    /// Traite un paquet reçu ; `rf` = reçu par la radio
    pub fn handle(&mut self, p: Packet, rf: bool) {
        self.log.push_back((Utc::now(), rf, p.line()));
        while self.log.len() > 500 {
            self.log.pop_front();
        }
        if rf {
            self.rf_heard += 1;
        }
        // paquet tiers : on regarde le paquet d'origine
        let p = if p.info.first() == Some(&b'}') { inner(&p).unwrap_or(p) } else { p };
        // doublons (copies répétées par les relais) : ignorés 30 s
        let key = format!("{}|{}", p.src, text(&p.info));
        self.recent.retain(|(t, _)| t.elapsed() < Duration::from_secs(30));
        let dup = self.recent.iter().any(|(_, k)| *k == key);
        if !dup {
            self.recent.push_back((Instant::now(), key));
        }
        let path = p.path.join(",");
        match decode(&p) {
            Heard::Pos { name, lat, lon, sym, comment, course_speed, killed } => {
                if killed {
                    self.stations.remove(&name);
                    return;
                }
                if !(lat.is_finite() && lon.is_finite()) || (lat == 0.0 && lon == 0.0) {
                    return;
                }
                let obj = if name != p.src { Some(p.src.clone()) } else { None };
                let e = self.stations.entry(name.clone()).or_insert_with(|| Station {
                    call: name.clone(),
                    lat,
                    lon,
                    sym,
                    comment: String::new(),
                    status: String::new(),
                    last: Utc::now(),
                    rf,
                    path: String::new(),
                    count: 0,
                    course_speed: None,
                    track: vec![],
                    object_of: obj.clone(),
                });
                if (e.lat - lat).abs() > 1e-5 || (e.lon - lon).abs() > 1e-5 {
                    e.track.push((e.lat, e.lon));
                    if e.track.len() > 30 {
                        e.track.remove(0);
                    }
                }
                e.lat = lat;
                e.lon = lon;
                e.sym = sym;
                e.comment = comment;
                e.last = Utc::now();
                e.rf = rf || (e.rf && dup);
                e.path = path;
                if !dup {
                    e.count += 1;
                }
                e.course_speed = course_speed;
                e.object_of = obj;
            }
            Heard::Status(t) => {
                if let Some(s) = self.stations.get_mut(&p.src) {
                    s.status = t;
                }
            }
            Heard::Msg { to, text: t, id } => {
                if dup {
                    // l'autre station répète : on renvoie l'accusé sans afficher deux fois
                    if to.eq_ignore_ascii_case(&self.me) {
                        if let Some(i) = &id {
                            self.ack(&p.src, i, rf);
                        }
                    }
                    return;
                }
                let mine = to.eq_ignore_ascii_case(&self.me);
                // bulletins et messages entre autres stations : seulement les nôtres
                if !mine {
                    return;
                }
                if let Some(i) = &id {
                    self.ack(&p.src, i, rf);
                    // déjà reçu (répétition plus tard) : pas de doublon
                    if self.msgs.iter().any(|m| !m.out && m.from == p.src && m.id.as_deref() == Some(i.as_str()) && m.text == t) {
                        return;
                    }
                }
                self.new_msgs.push((p.src.clone(), t.clone()));
                self.msgs.push(Msg { at: Utc::now(), from: p.src.clone(), to, text: t, id, out: false, acked: false, rejected: false, tries: 0, next_try: None, rf, read: false });
            }
            Heard::Ack { to, id } | Heard::Rej { to, id } if to.eq_ignore_ascii_case(&self.me) => {
                let rej = matches!(decode(&p), Heard::Rej { .. });
                for m in self.msgs.iter_mut().filter(|m| m.out && m.to.eq_ignore_ascii_case(&p.src) && m.id.as_deref() == Some(id.as_str())) {
                    if rej {
                        m.rejected = true;
                    } else {
                        m.acked = true;
                    }
                    m.next_try = None;
                }
            }
            _ => {}
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Client APRS-IS

#[derive(Clone, Debug, PartialEq)]
pub struct IsCfg {
    pub server: String,
    pub call: String,
    pub pass: u16,
    pub filter: String,
}

pub struct IsClient {
    pub tx: Sender<String>,
    stop: Arc<AtomicBool>,
    pub cfg: IsCfg,
}

impl Drop for IsClient {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

static IS_GEN: AtomicU64 = AtomicU64::new(0);

pub fn is_start(cfg: IsCfg, st: Arc<Mutex<State>>, ctx: eframe::egui::Context) -> IsClient {
    let (tx, rx) = channel::<String>();
    let stop = Arc::new(AtomicBool::new(false));
    let c2 = cfg.clone();
    let s2 = stop.clone();
    IS_GEN.fetch_add(1, Ordering::SeqCst);
    std::thread::spawn(move || is_run(c2, st, rx, s2, ctx));
    IsClient { tx, stop, cfg }
}

fn is_status(st: &Arc<Mutex<State>>, ok: bool, s: String, ctx: &eframe::egui::Context) {
    let mut g = st.lock().unwrap();
    g.is_ok = ok;
    g.is_status = s;
    drop(g);
    ctx.request_repaint();
}

fn is_run(cfg: IsCfg, st: Arc<Mutex<State>>, rx: Receiver<String>, stop: Arc<AtomicBool>, ctx: eframe::egui::Context) {
    let mut wait = 5u64;
    while !stop.load(Ordering::SeqCst) {
        is_status(&st, false, format!("connexion à {}…", cfg.server), &ctx);
        match is_session(&cfg, &st, &rx, &stop, &ctx) {
            Ok(()) => wait = 5,
            Err(e) => {
                is_status(&st, false, format!("{e} ; nouvel essai dans {wait} s"), &ctx);
            }
        }
        for _ in 0..wait * 10 {
            if stop.load(Ordering::SeqCst) {
                return;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        wait = (wait * 2).min(300);
    }
}

fn is_session(cfg: &IsCfg, st: &Arc<Mutex<State>>, rx: &Receiver<String>, stop: &AtomicBool, ctx: &eframe::egui::Context) -> Result<(), String> {
    use std::net::ToSocketAddrs;
    let addr = cfg.server.to_socket_addrs().map_err(|e| format!("{} : {e}", cfg.server))?.next().ok_or("serveur introuvable")?;
    let mut s = TcpStream::connect_timeout(&addr, Duration::from_secs(15)).map_err(|e| format!("{} : {e}", cfg.server))?;
    s.set_read_timeout(Some(Duration::from_millis(500))).ok();
    let login = format!("user {} pass {} vers OndeLog {}{}\r\n", cfg.call, cfg.pass, env!("CARGO_PKG_VERSION"), if cfg.filter.is_empty() { String::new() } else { format!(" filter {}", cfg.filter) });
    s.write_all(login.as_bytes()).map_err(|e| e.to_string())?;
    let mut rd = BufReader::new(s.try_clone().map_err(|e| e.to_string())?);
    let mut buf: Vec<u8> = vec![];
    let mut last_rx = Instant::now();
    let mut last_tx = Instant::now();
    loop {
        if stop.load(Ordering::SeqCst) {
            return Ok(());
        }
        match rd.read_until(b'\n', &mut buf) {
            Ok(0) => return Err("connexion fermée par le serveur".into()),
            Ok(_) if buf.ends_with(b"\n") => {
                last_rx = Instant::now();
                let line: Vec<u8> = buf.iter().copied().filter(|&c| c != b'\r' && c != b'\n').collect();
                buf.clear();
                if line.first() == Some(&b'#') {
                    let t = text(&line);
                    if let Some(r) = t.split("logresp").nth(1) {
                        let ok = r.contains(" verified");
                        let msg = if ok {
                            format!("connecté à {} (vérifié : émission possible)", t.split("server").nth(1).map(|x| x.trim()).unwrap_or(&cfg.server))
                        } else {
                            "connecté en écoute seule : mot de passe refusé (indicatif non vérifié)".to_string()
                        };
                        is_status(st, ok, msg, ctx);
                    }
                    continue;
                }
                if let Some(p) = Packet::parse_line(&line) {
                    st.lock().unwrap().handle(p, false);
                    ctx.request_repaint();
                }
            }
            Ok(_) => {}
            Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {}
            Err(e) => return Err(e.to_string()),
        }
        while let Ok(l) = rx.try_recv() {
            s.write_all(format!("{l}\r\n").as_bytes()).map_err(|e| e.to_string())?;
            last_tx = Instant::now();
        }
        if last_tx.elapsed() > Duration::from_secs(120) {
            s.write_all(b"#keepalive OndeLog\r\n").map_err(|e| e.to_string())?;
            last_tx = Instant::now();
        }
        if last_rx.elapsed() > Duration::from_secs(90) {
            return Err("plus rien reçu depuis 90 s".into());
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Réception radio

pub struct RfListener {
    stop: Arc<AtomicBool>,
}

impl Drop for RfListener {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

pub fn rf_start(st: Arc<Mutex<State>>, ctx: eframe::egui::Context) -> RfListener {
    let stop = Arc::new(AtomicBool::new(false));
    let s2 = stop.clone();
    let rx = crate::audio::subscribe();
    std::thread::spawn(move || {
        let mut dem = RfRx::new();
        while !s2.load(Ordering::SeqCst) {
            match rx.recv_timeout(Duration::from_millis(300)) {
                Ok((blk, rate)) => {
                    let ps = dem.push(&blk, rate);
                    if !ps.is_empty() {
                        let mut g = st.lock().unwrap();
                        for p in ps {
                            g.handle(p, true);
                        }
                        drop(g);
                        ctx.request_repaint();
                    }
                }
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                Err(_) => break,
            }
        }
    });
    RfListener { stop }
}

/// Distance (km) et azimut (°) entre deux points
pub fn dist_az(a: (f64, f64), b: (f64, f64)) -> (f64, f64) {
    let (la1, lo1, la2, lo2) = (a.0.to_radians(), a.1.to_radians(), b.0.to_radians(), b.1.to_radians());
    let dl = lo2 - lo1;
    let c = (la1.sin() * la2.sin() + la1.cos() * la2.cos() * dl.cos()).clamp(-1.0, 1.0).acos();
    let y = dl.sin() * la2.cos();
    let x = la1.cos() * la2.sin() - la1.sin() * la2.cos() * dl.cos();
    (c * 6371.0, (y.atan2(x).to_degrees() + 360.0) % 360.0)
}

/// Description française des symboles les plus courants
pub fn sym_name(s: (char, char)) -> String {
    let primary = s.0 == '/';
    let t = match (primary, s.1) {
        (true, '-') => "maison",
        (true, '>') => "voiture",
        (true, '[') => "piéton",
        (true, 'b') => "vélo",
        (true, '<') => "moto",
        (true, 'k') => "camion",
        (true, 'u') => "poids lourd",
        (true, 'v') => "fourgon",
        (true, 'j') => "4x4",
        (true, 'R') => "camping-car",
        (true, 'U') => "bus",
        (true, 'Y') | (true, 's') => "bateau",
        (true, 'O') => "ballon",
        (true, '\'') => "avion",
        (true, 'X') => "hélicoptère",
        (true, '#') => "relais numérique (digi)",
        (true, '&') => "passerelle (igate)",
        (true, '_') => "station météo",
        (true, 'r') => "antenne / relais",
        (true, 'y') => "maison avec yagi",
        (true, ';') => "camping, portable",
        (true, 'a') => "ambulance",
        (true, 'f') => "pompiers",
        (true, '!') => "police",
        (true, 'n') => "nœud",
        (true, '$') => "téléphone",
        (false, '#') => "relais numérique (digi)",
        (false, '&') => "passerelle (igate)",
        (false, 'S') => "satellite",
        (false, 'k') => "véhicule",
        (false, '>') => "voiture",
        (false, '-') => "maison",
        (false, 'n') => "point",
        (false, 'a') => "ARES / RACES",
        _ => "",
    };
    if !t.is_empty() {
        return t.to_string();
    }
    match yodel::aprs::symbol::Symbol::from_wire(s.0 as u8, s.1 as u8).describe() {
        yodel::aprs::symbol::SymbolDescription::Known(d) => d.to_string(),
        _ => format!("symbole {}{}", s.0, s.1),
    }
}

/// Symboles proposés pour sa propre station
pub const MY_SYMBOLS: [(&str, &str); 10] = [
    ("/-", "maison"),
    ("/y", "maison avec yagi"),
    ("/>", "voiture"),
    ("/[", "piéton"),
    ("/b", "vélo"),
    ("/R", "camping-car"),
    ("/;", "camping, portable"),
    ("/Y", "bateau"),
    ("/'", "avion"),
    ("/k", "camion"),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn passcodes() {
        // valeurs connues (calculateurs publics)
        assert_eq!(passcode("N0CALL"), 13023);
        assert_eq!(passcode("n0call-9"), 13023);
    }

    #[test]
    fn position_et_message() {
        let p = position_info(48.8566, 2.3522, "/-", "OndeLog");
        assert_eq!(p, "=4851.40N/00221.13E-OndeLog");
        let p = position_info(-33.5, -70.25, "/>", "");
        assert_eq!(p, "=3330.00S/07015.00W>");
        assert_eq!(message_info("f4xyz-9", "Bonjour été", Some("12")), ":F4XYZ-9  :Bonjour ete{12");
        assert_eq!(ack_info("F4XYZ", "12"), ":F4XYZ    :ack12");
        // relu par le décodeur
        let pk = Packet { src: "F4JCF".into(), dest: TOCALL.into(), path: vec![], info: p.into_bytes() };
        match decode(&pk) {
            Heard::Pos { lat, lon, sym, .. } => {
                assert!((lat + 33.5).abs() < 1e-3 && (lon + 70.25).abs() < 1e-3);
                assert_eq!(sym, ('/', '>'));
            }
            h => panic!("{h:?}"),
        }
    }

    #[test]
    fn lignes_aprs_is() {
        let p = Packet::parse_line(b"F4ABC-9>APRS,WIDE1-1,qAR,F1ZZZ:!4903.50N/07201.75W-Bonjour").unwrap();
        assert_eq!(p.src, "F4ABC-9");
        assert_eq!(p.path, vec!["WIDE1-1", "qAR", "F1ZZZ"]);
        let mut st = State { me: "F4JCF".into(), ..Default::default() };
        st.handle(p.clone(), false);
        let s = st.stations.get("F4ABC-9").unwrap();
        assert!((s.lat - 49.0583).abs() < 1e-3 && (s.lon + 72.029).abs() < 1e-3);
        assert_eq!(s.comment, "Bonjour");
        // message pour moi -> accusé de réception à envoyer
        st.handle(Packet::parse_line(b"F4ABC-9>APRS,TCPIP*,qAC,T2FR::F4JCF    :Salut{7").unwrap(), false);
        assert_eq!(st.msgs.len(), 1);
        assert_eq!(st.outbox.len(), 1);
        assert_eq!(st.outbox[0].info, ":F4ABC-9  :ack7");
        // la même répétée aussitôt (copie d'un relais) : ni doublon ni nouvel accusé
        st.handle(Packet::parse_line(b"F4ABC-9>APRS,TCPIP*,qAC,T2FR::F4JCF    :Salut{7").unwrap(), false);
        assert_eq!((st.msgs.len(), st.outbox.len()), (1, 1));
        // accusé reçu pour un message envoyé
        st.msgs.push(Msg { at: Utc::now(), from: "F4JCF".into(), to: "F4ABC-9".into(), text: "73".into(), id: Some("3".into()), out: true, acked: false, rejected: false, tries: 1, next_try: Some(Instant::now()), rf: false, read: true });
        st.handle(Packet::parse_line(b"F4ABC-9>APRS,TCPIP*::F4JCF    :ack3").unwrap(), false);
        assert!(st.msgs.iter().any(|m| m.out && m.acked));
        // mic-e
        let p = Packet { src: "F4ABC-7".into(), dest: "S32UVT".into(), path: vec![], info: b"`(_fn\"Oj/".to_vec() };
        assert!(matches!(decode(&p), Heard::Pos { .. }));
    }

    #[test]
    fn modem_aller_retour() {
        let info = message_info("F4ABC", "Essai radio", Some("1"));
        let f = ui_frame("F4JCF-9", "WIDE1-1,WIDE2-1", &info).unwrap();
        let mut wave = vec![0.0f32; 4800];
        wave.extend(afsk_wave(&f, 48_000, 300).unwrap());
        wave.extend(vec![0.0f32; 4800]);
        // un peu de bruit
        let mut x: u32 = 1;
        for s in wave.iter_mut() {
            x = x.wrapping_mul(1103515245).wrapping_add(12345);
            *s = *s * 0.5 + ((x >> 16) as f32 / 65536.0 - 0.5) * 0.1;
        }
        let mut rx = RfRx::new();
        let mut got = vec![];
        for c in wave.chunks(1024) {
            got.extend(rx.push(c, 48_000));
        }
        assert_eq!(got.len(), 1, "{got:?}");
        assert_eq!(got[0].src, "F4JCF-9");
        assert_eq!(got[0].dest, TOCALL);
        assert_eq!(got[0].path, vec!["WIDE1-1", "WIDE2-1"]);
        assert_eq!(got[0].info, info.as_bytes());
        // à 44,1 kHz aussi
        let w2 = afsk_wave(&f, 44_100, 200).unwrap();
        let mut rx = RfRx::new();
        let n: usize = w2.chunks(512).map(|c| rx.push(c, 44_100).len()).sum();
        assert_eq!(n, 1);
    }
}

#[cfg(test)]
mod banc {
    use super::*;

    /// Fichier audio d'essai (s16, 48 kHz) : ONDELOG_APRS_RAW=/tmp/sim/aprs.raw cargo test --release banc -- --ignored
    #[test]
    #[ignore]
    fn fichier_essai() {
        let path = std::env::var("ONDELOG_APRS_RAW").unwrap_or("/tmp/sim/aprs.raw".into());
        let mut w: Vec<f32> = vec![0.0; 48_000];
        for (src, info) in [
            ("F4ZZZ-9", "=4342.00N/00715.00E>En route vers Menton".to_string()),
            ("F1RAD", "=4345.50N/00705.30E#Digi OndeLog test".to_string()),
            ("F4ZZZ-9", message_info("F4JCF", "Bonjour par radio", Some("42"))),
        ] {
            let f = ui_frame(src, "WIDE1-1", &info).unwrap();
            w.extend(afsk_wave(&f, 48_000, 200).unwrap().iter().map(|s| s * 0.5));
            w.extend(vec![0.0; 48_000]);
        }
        let b: Vec<u8> = w.iter().flat_map(|s| ((s * 32000.0) as i16).to_le_bytes()).collect();
        std::fs::write(path, b).unwrap();
    }
}

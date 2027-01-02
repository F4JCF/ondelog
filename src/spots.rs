//! Spots : POTA, WWFF, SOTA, WWBOTA (API web) et DX cluster (telnet). Un clic accorde le poste.
//! Sources et formats repris de CAT Pilot et JCF Portable (F4JCF).
use crate::shared::Shared;
use serde_json::Value;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const SOURCES: [&str; 5] = ["POTA", "WWFF", "SOTA", "WWBOTA", "DX"];

pub const CLUSTERS: &[(&str, &str)] = &[
    (
        "dxc.ve7cc.net:23",
        "VE7CC (Canada), CC Cluster, très fréquenté",
    ),
    ("dxfun.com:8000", "DXFun (Pays-Bas), DXSpider"),
    ("gb7mbc.spoo.org:8000", "GB7MBC (Angleterre), DXSpider"),
    ("w3lpl.net:7373", "W3LPL (États-Unis), filtré, rapide"),
    ("dxc.nc7j.com:23", "NC7J (États-Unis), AR-Cluster"),
    (
        "telnet.reversebeacon.net:7000",
        "RBN : CW et RTTY des skimmers",
    ),
    ("telnet.reversebeacon.net:7001", "RBN : FT8 et FT4"),
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Spot {
    pub source: &'static str,
    /// HH:MM UTC
    pub time: String,
    pub call: String,
    pub hz: u64,
    pub mode: String,
    /// référence du programme (parc, sommet…)
    pub reference: String,
    pub info: String,
    pub spotter: String,
    pub comment: String,
}

#[derive(Default)]
pub struct State {
    pub lists: std::collections::HashMap<&'static str, Vec<Spot>>,
    pub msg: std::collections::HashMap<&'static str, String>,
    pub cluster_msg: String,
    pub fetched: Option<Instant>,
}

pub struct Spots {
    pub state: Arc<Mutex<State>>,
    /// la fenêtre est ouverte : les listes web sont rafraîchies chaque minute
    pub active: Arc<AtomicBool>,
    pub refresh: Arc<AtomicBool>,
    cluster_run: Arc<AtomicBool>,
    cluster_gen: Arc<AtomicU64>,
    cluster_sock: Arc<Mutex<Option<TcpStream>>>,
}

fn num(v: Option<&Value>) -> f64 {
    match v {
        Some(Value::Number(n)) => n.as_f64().unwrap_or(0.0),
        Some(Value::String(s)) => s.trim().parse().unwrap_or(0.0),
        _ => 0.0,
    }
}

fn st(v: &Value, k: &str) -> String {
    match v.get(k) {
        Some(Value::String(s)) => s.trim().to_string(),
        Some(Value::Number(n)) => n.to_string(),
        _ => String::new(),
    }
}

/// "2026-12-12T21:40:12" -> "21:40"
fn hhmm(ts: &str) -> String {
    ts.get(11..16).unwrap_or("").to_string()
}

/// Heure d'un spot WWFF : secondes depuis 1970 (« 1798899900 ») ou date en clair
fn hhmm_wwff(t: &str) -> String {
    if t.len() >= 9 && t.bytes().all(|b| b.is_ascii_digit()) {
        let n: i64 = t.parse().unwrap_or(0);
        let secs = if n > 100_000_000_000 { n / 1000 } else { n };
        return chrono::DateTime::from_timestamp(secs, 0).map(|d| d.format("%H:%M").to_string()).unwrap_or_default();
    }
    if t.len() >= 16 {
        hhmm(t)
    } else {
        t.to_string()
    }
}

fn mode_norm(m: &str) -> String {
    match m.to_uppercase().as_str() {
        "USB" | "LSB" | "PHONE" => "SSB".into(),
        x => x.to_string(),
    }
}

pub fn parse_pota(v: &Value) -> Vec<Spot> {
    v.as_array()
        .map(|a| {
            a.iter()
                .map(|s| Spot {
                    source: "POTA",
                    time: hhmm(&st(s, "spotTime")),
                    call: st(s, "activator").to_uppercase(),
                    hz: (num(s.get("frequency")) * 1000.0).round() as u64,
                    mode: mode_norm(&st(s, "mode")),
                    reference: st(s, "reference"),
                    info: {
                        let n = st(s, "name");
                        if n.is_empty() {
                            st(s, "parkName")
                        } else {
                            n
                        }
                    },
                    spotter: st(s, "spotter"),
                    comment: st(s, "comments"),
                })
                .collect()
        })
        .unwrap_or_default()
}

pub fn parse_wwff(v: &Value) -> Vec<Spot> {
    v.as_array()
        .map(|a| {
            a.iter()
                .filter(|s| s.is_object())
                .map(|s| Spot {
                    source: "WWFF",
                    time: hhmm_wwff(&st(s, "spot_time")),
                    call: st(s, "activator").to_uppercase(),
                    hz: (num(s.get("frequency_khz")) * 1000.0).round() as u64,
                    mode: mode_norm(&st(s, "mode")),
                    reference: st(s, "reference"),
                    info: st(s, "reference_name"),
                    spotter: st(s, "spotter"),
                    comment: st(s, "remarks"),
                })
                .collect()
        })
        .unwrap_or_default()
}

pub fn parse_sota(v: &Value) -> Vec<Spot> {
    let mut seen = std::collections::HashSet::new();
    let mut out: Vec<Spot> = v
        .as_array()
        .map(|a| {
            a.iter()
                .filter(|s| {
                    let t = st(s, "type");
                    t.is_empty() || t == "NORMAL"
                })
                .filter_map(|s| {
                    let call = st(s, "activatorCallsign").to_uppercase();
                    if !seen.insert(call.clone()) {
                        return None;
                    }
                    let mut reference = st(s, "summitCode");
                    let assoc = st(s, "associationCode");
                    if !assoc.is_empty() && !reference.contains('/') {
                        reference = format!("{assoc}/{reference}");
                    }
                    Some(Spot {
                        source: "SOTA",
                        time: hhmm(&st(s, "timeStamp")),
                        call,
                        hz: (num(s.get("frequency")) * 1e6).round() as u64,
                        mode: mode_norm(&st(s, "mode")),
                        reference,
                        info: {
                            let n = st(s, "summitName");
                            if n.is_empty() {
                                st(s, "summitDetails")
                            } else {
                                n
                            }
                        },
                        spotter: st(s, "callsign"),
                        comment: st(s, "comments"),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    out.sort_by(|a, b| b.time.cmp(&a.time));
    out
}

pub fn parse_wwbota(v: &Value) -> Vec<Spot> {
    v.as_array()
        .map(|a| {
            a.iter()
                .filter(|s| {
                    let t = st(s, "type");
                    t.is_empty() || t == "Live"
                })
                .map(|s| {
                    let refs = s
                        .get("references")
                        .and_then(|r| r.as_array())
                        .cloned()
                        .unwrap_or_default();
                    Spot {
                        source: "WWBOTA",
                        time: hhmm(&st(s, "time")),
                        call: st(s, "call").to_uppercase(),
                        hz: (num(s.get("freq")) * 1e6).round() as u64,
                        mode: mode_norm(&st(s, "mode")),
                        reference: refs
                            .iter()
                            .map(|r| st(r, "reference"))
                            .collect::<Vec<_>>()
                            .join(" "),
                        info: if refs.len() == 1 {
                            st(&refs[0], "name")
                        } else {
                            String::new()
                        },
                        spotter: st(s, "spotter"),
                        comment: st(s, "comment"),
                    }
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Mode probable d'un spot de cluster : d'après le commentaire, sinon le plan de bandes
pub fn guess_mode(hz: u64, comment: &str) -> String {
    let c = comment.to_uppercase();
    for m in ["FT8", "FT4", "CW", "SSB", "RTTY", "PSK", "JS8", "FM", "Q65"] {
        if c.split(|ch: char| !ch.is_ascii_alphanumeric())
            .any(|w| w == m)
        {
            return m.into();
        }
    }
    match crate::bandplan::segment_at(hz).map(|s| s.2) {
        Some("CW") => "CW".into(),
        Some("NUM") => "DATA".into(),
        Some("BLU") | Some("ALL") => "SSB".into(),
        Some("FM") | Some("RLY") => "FM".into(),
        _ => String::new(),
    }
}

/// « DX de F4ABC:     14074.0  JA1XYZ       FT8 -12 dB                 2140Z »
pub fn parse_dx_line(line: &str) -> Option<Spot> {
    let i = line.to_ascii_uppercase().find("DX DE")?;
    let rest = line.get(i + 5..)?.trim_start();
    let (spotter, rest) = rest.split_once(char::is_whitespace)?;
    let rest = rest.trim_start();
    let (khz, rest) = rest.split_once(char::is_whitespace)?;
    let khz: f64 = khz.parse().ok()?;
    let rest = rest.trim_start();
    let (call, rest) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
    let rest = rest.trim();
    // l'heure « 2140Z » termine la ligne (parfois suivie d'un locator)
    let words: Vec<&str> = rest.split_whitespace().collect();
    let tpos = words.iter().rposition(|w| {
        w.len() == 5 && w.ends_with('Z') && w.get(..4).map(|d| d.chars().all(|c| c.is_ascii_digit())).unwrap_or(false)
    })?;
    let t = words[tpos];
    let comment = words[..tpos].join(" ");
    let hz = (khz * 1000.0).round() as u64;
    if call.is_empty() || hz == 0 {
        return None;
    }
    Some(Spot {
        source: "DX",
        time: format!("{}:{}", t.get(..2).unwrap_or("00"), t.get(2..4).unwrap_or("00")),
        call: call.to_uppercase(),
        hz,
        mode: guess_mode(hz, &comment),
        reference: String::new(),
        info: comment.clone(),
        spotter: spotter.trim_end_matches(':').to_uppercase(),
        comment,
    })
}

/// Mode à envoyer au poste pour un spot
pub fn rig_mode_for(mode: &str, hz: u64) -> Option<String> {
    let m = mode.to_uppercase();
    Some(match m.as_str() {
        "CW" => "CW".into(),
        "SSB" | "USB" | "LSB" | "PHONE" => {
            if m == "LSB" || (m != "USB" && hz < 10_000_000) {
                "LSB".into()
            } else {
                "USB".into()
            }
        }
        "AM" => "AM".into(),
        "FM" => "FM".into(),
        "FT8" | "FT4" | "DATA" | "PSK" | "PSK31" | "JS8" | "DIGI" | "Q65" | "RTTY" => {
            "PKTUSB".into()
        }
        _ => return None,
    })
}

/// Mode ADIF pour la saisie
pub fn log_mode_for(mode: &str) -> Option<&'static str> {
    Some(match mode.to_uppercase().as_str() {
        "CW" => "CW",
        "SSB" | "USB" | "LSB" | "PHONE" => "SSB",
        "AM" => "AM",
        "FM" => "FM",
        "FT8" => "FT8",
        "FT4" => "FT4",
        "RTTY" => "RTTY",
        "PSK" | "PSK31" => "PSK",
        "JS8" => "JS8",
        _ => return None,
    })
}

fn get_json(agent: &ureq::Agent, url: &str) -> Result<Value, String> {
    let r = agent
        .get(url)
        .set("Accept", "application/json")
        .call()
        .map_err(|e| e.to_string())?;
    let body = r.into_string().map_err(|e| e.to_string())?;
    serde_json::from_str(&body).map_err(|e| e.to_string())
}

impl Spots {
    pub fn start(sh: Arc<Shared>) -> Spots {
        let s = Spots {
            state: Default::default(),
            active: Default::default(),
            refresh: Default::default(),
            cluster_run: Default::default(),
            cluster_gen: Default::default(),
            cluster_sock: Default::default(),
        };
        let (state, active, refresh) = (s.state.clone(), s.active.clone(), s.refresh.clone());
        std::thread::spawn(move || {
            let agent = ureq::AgentBuilder::new()
                .timeout(Duration::from_secs(15))
                .user_agent(crate::lookup::AGENT)
                .build();
            loop {
                let due = state
                    .lock()
                    .unwrap()
                    .fetched
                    .map(|t| t.elapsed() > Duration::from_secs(60))
                    .unwrap_or(true);
                if (active.load(Ordering::SeqCst) && due) || refresh.swap(false, Ordering::SeqCst) {
                    let jobs: [(&'static str, &str, fn(&Value) -> Vec<Spot>); 4] = [
                        ("POTA", "https://api.pota.app/spot/activator", parse_pota),
                        (
                            "WWFF",
                            "https://spots.wwff.co/static/spots.json",
                            parse_wwff,
                        ),
                        (
                            "SOTA",
                            "https://api-db2.sota.org.uk/api/spots/-1/all/all/",
                            parse_sota,
                        ),
                        ("WWBOTA", "https://api.wwbota.org/spots/", parse_wwbota),
                    ];
                    for (key, url, parse) in jobs {
                        let r = get_json(&agent, url).map(|v| parse(&v));
                        let mut g = state.lock().unwrap();
                        match r {
                            Ok(list) => {
                                g.msg.insert(
                                    key,
                                    format!(
                                        "{} spots, à {}",
                                        list.len(),
                                        chrono::Utc::now().format("%H:%M UTC")
                                    ),
                                );
                                g.lists.insert(key, list);
                            }
                            Err(e) => {
                                g.msg.insert(key, format!("indisponible : {e}"));
                            }
                        }
                        drop(g);
                        sh.ctx.request_repaint();
                    }
                    state.lock().unwrap().fetched = Some(Instant::now());
                }
                std::thread::sleep(Duration::from_millis(500));
            }
        });
        s
    }

    /// La station est-elle spotée en activation (POTA, WWFF, SOTA, WWBOTA) ? (programme, référence, heure)
    pub fn activation_of(&self, call: &str) -> Option<(String, String, String)> {
        let base = |c: &str| {
            c.split('/').max_by_key(|p| p.len()).unwrap_or("").to_uppercase()
        };
        let want = call.trim().to_uppercase();
        let g = self.state.lock().unwrap();
        for key in ["POTA", "WWFF", "SOTA", "WWBOTA"] {
            let Some(list) = g.lists.get(key) else { continue };
            let hit = list
                .iter()
                .find(|s| s.call.eq_ignore_ascii_case(&want))
                .or_else(|| list.iter().find(|s| base(&s.call) == base(&want)));
            if let Some(s) = hit {
                if !s.reference.is_empty() {
                    return Some((key.to_string(), s.reference.to_uppercase(), s.time.clone()));
                }
            }
        }
        None
    }

    /// Âge des listes de spots
    pub fn age(&self) -> Option<Duration> {
        self.state.lock().unwrap().fetched.map(|t| t.elapsed())
    }

    pub fn cluster_running(&self) -> bool {
        self.cluster_run.load(Ordering::SeqCst)
    }

    pub fn disconnect(&self) {
        self.cluster_run.store(false, Ordering::SeqCst);
        self.cluster_gen.fetch_add(1, Ordering::SeqCst);
        if let Some(s) = self.cluster_sock.lock().unwrap().take() {
            let _ = s.shutdown(std::net::Shutdown::Both);
        }
        self.state.lock().unwrap().cluster_msg = "Cluster déconnecté".into();
    }

    pub fn send_cluster(&self, line: &str) {
        if let Some(s) = self.cluster_sock.lock().unwrap().as_mut() {
            let _ = s.write_all(format!("{line}\r\n").as_bytes());
        }
    }

    /// Connexion telnet au cluster : login avec l'indicatif, puis lecture des lignes « DX de »
    pub fn connect(&self, host: &str, call: &str, ctx: eframe::egui::Context) {
        self.disconnect();
        let gen = self.cluster_gen.fetch_add(1, Ordering::SeqCst) + 1;
        self.cluster_run.store(true, Ordering::SeqCst);
        let (state, run, genc, sockc) = (
            self.state.clone(),
            self.cluster_run.clone(),
            self.cluster_gen.clone(),
            self.cluster_sock.clone(),
        );
        let (host, call) = (host.trim().to_string(), call.trim().to_uppercase());
        std::thread::spawn(move || {
            let alive = || run.load(Ordering::SeqCst) && genc.load(Ordering::SeqCst) == gen;
            let set_msg = |m: String| {
                state.lock().unwrap().cluster_msg = m;
                ctx.request_repaint();
            };
            set_msg(format!("Connexion à {host}…"));
            let addr = if host.contains(':') {
                host.clone()
            } else {
                format!("{host}:23")
            };
            let sock = match std::net::ToSocketAddrs::to_socket_addrs(&addr)
                .map_err(|e| e.to_string())
                .and_then(|mut a| a.next().ok_or_else(|| "adresse inconnue".to_string()))
                .and_then(|a| {
                    TcpStream::connect_timeout(&a, Duration::from_secs(15))
                        .map_err(|e| e.to_string())
                }) {
                Ok(s) => s,
                Err(e) => {
                    set_msg(format!("Cluster injoignable : {e}"));
                    if genc.load(Ordering::SeqCst) == gen {
                        run.store(false, Ordering::SeqCst);
                    }
                    return;
                }
            };
            let _ = sock.set_read_timeout(Some(Duration::from_secs(1)));
            *sockc.lock().unwrap() = sock.try_clone().ok();
            let mut sock = sock;
            let mut buf: Vec<u8> = vec![];
            let mut logged = false;
            let mut last_rx = Instant::now();
            let mut chunk = [0u8; 4096];
            while alive() {
                match sock.read(&mut chunk) {
                    Ok(0) => break,
                    Ok(n) => {
                        last_rx = Instant::now();
                        buf.extend_from_slice(&chunk[..n]);
                    }
                    Err(e)
                        if matches!(
                            e.kind(),
                            std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                        ) =>
                    {
                        if last_rx.elapsed() > Duration::from_secs(300) {
                            break;
                        }
                        // invite sans retour à la ligne (« login: »)
                        if !logged && !buf.is_empty() {
                            let t = String::from_utf8_lossy(&buf).to_lowercase();
                            let t = t.trim_end();
                            if t.ends_with("login:")
                                || t.ends_with("call:")
                                || t.ends_with("callsign:")
                                || t.ends_with("enter your call:")
                                || t.ends_with("please enter your callsign:")
                            {
                                let _ = sock.write_all(format!("{call}\r\n").as_bytes());
                                logged = true;
                                buf.clear();
                                set_msg(format!("Connecté à {host} ({call})"));
                            }
                        }
                        continue;
                    }
                    Err(_) => break,
                }
                let text: String = buf.iter().map(|&b| b as char).collect();
                let lower = text.to_lowercase();
                if !logged
                    && ["login:", "call:", "callsign:"]
                        .iter()
                        .any(|p| lower.trim_end().ends_with(p))
                {
                    let _ = sock.write_all(format!("{call}\r\n").as_bytes());
                    logged = true;
                    buf.clear();
                    set_msg(format!("Connecté à {host} ({call})"));
                    continue;
                }
                let text = text.replace('\r', "");
                let mut parts: Vec<&str> = text.split('\n').collect();
                let rest = parts.pop().unwrap_or("").to_string();
                let mut new = vec![];
                for l in parts {
                    if let Some(sp) = parse_dx_line(l) {
                        new.push(sp);
                    }
                }
                buf = rest.chars().map(|c| c as u8).collect();
                if !new.is_empty() {
                    if !logged {
                        logged = true;
                        set_msg(format!("Connecté à {host} ({call})"));
                    }
                    let mut g = state.lock().unwrap();
                    let list = g.lists.entry("DX").or_default();
                    for sp in new {
                        // même station sur la même bande : on garde le spot le plus récent
                        let band = crate::bands::band_for(sp.hz as f64 / 1e6);
                        list.retain(|o| {
                            !(o.call == sp.call
                                && crate::bands::band_for(o.hz as f64 / 1e6) == band)
                        });
                        list.insert(0, sp);
                    }
                    list.truncate(300);
                    drop(g);
                    ctx.request_repaint();
                }
            }
            if genc.load(Ordering::SeqCst) == gen {
                run.store(false, Ordering::SeqCst);
                set_msg("Cluster déconnecté".into());
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn station_en_activation() {
        let s = Spots {
            state: Default::default(),
            active: Default::default(),
            refresh: Default::default(),
            cluster_run: Default::default(),
            cluster_gen: Default::default(),
            cluster_sock: Default::default(),
        };
        let sp = Spot { source: "POTA", time: "15:21".into(), call: "F4ABC/P".into(), reference: "fr-2477".into(), ..Default::default() };
        s.state.lock().unwrap().lists.insert("POTA", vec![sp]);
        assert_eq!(s.activation_of("f4abc/p"), Some(("POTA".into(), "FR-2477".into(), "15:21".into())));
        assert_eq!(s.activation_of("F4ABC").map(|x| x.1), Some("FR-2477".into()));
        assert!(s.activation_of("F4ABD").is_none());
    }
    #[test]
    fn parse() {
        let s = parse_dx_line(
            "DX de F4ABC:     14074.0  JA1XYZ       FT8 -12 dB from PM95       2140Z",
        )
        .unwrap();
        assert_eq!(
            (
                s.call.as_str(),
                s.hz,
                s.mode.as_str(),
                s.time.as_str(),
                s.spotter.as_str()
            ),
            ("JA1XYZ", 14_074_000, "FT8", "21:40", "F4ABC")
        );
        let s = parse_dx_line("DX de EA3XX-#:    7012.5  VK2AB  CW 18 dB 25 WPM CQ  0712Z JN11")
            .unwrap();
        assert_eq!((s.mode.as_str(), s.time.as_str()), ("CW", "07:12"));
        let s = parse_dx_line("DX de G4XYZ:     14250.0  ZL1AA   up 5                      1830Z")
            .unwrap();
        assert_eq!(s.mode, "SSB");
        assert!(parse_dx_line("Bonjour F4JCF").is_none());

        let pota: Value = serde_json::from_str(r#"[{"activator":"f4jcf/p","frequency":"14285","mode":"SSB","reference":"FR-2477","name":"Parc du Paradou","spotTime":"2026-12-12T21:40:00","spotter":"F4ABC","comments":"tnx"}]"#).unwrap();
        let p = parse_pota(&pota);
        assert_eq!(
            (
                p[0].call.as_str(),
                p[0].hz,
                p[0].reference.as_str(),
                p[0].time.as_str()
            ),
            ("F4JCF/P", 14_285_000, "FR-2477", "21:40")
        );
        let sota: Value = serde_json::from_str(r#"[{"activatorCallsign":"F4JCF/P","frequency":"7.032","mode":"cw","associationCode":"F","summitCode":"AM-468","summitName":"Mont Vial","timeStamp":"2026-12-12T10:05:00","callsign":"F4ABC","type":"NORMAL"},{"activatorCallsign":"F4JCF/P","frequency":"7.032","mode":"cw","summitCode":"AM-468","timeStamp":"2026-12-12T10:00:00","type":"NORMAL"}]"#).unwrap();
        let s = parse_sota(&sota);
        assert_eq!(s.len(), 1);
        assert_eq!(
            (s[0].reference.as_str(), s[0].hz, s[0].mode.as_str()),
            ("F/AM-468", 7_032_000, "CW")
        );
        assert_eq!(rig_mode_for("SSB", 7_100_000).as_deref(), Some("LSB"));
        assert_eq!(rig_mode_for("SSB", 14_200_000).as_deref(), Some("USB"));
        assert_eq!(rig_mode_for("FT8", 14_074_000).as_deref(), Some("PKTUSB"));
    }
}

/// Âge d'un spot en minutes d'après son heure « HH:MM » UTC (le passage de minuit est pris en compte)
pub fn age_min(time: &str, now_min: i64) -> i64 {
    let h: i64 = time.get(..2).and_then(|x| x.parse().ok()).unwrap_or(0);
    let m: i64 = time.get(3..5).and_then(|x| x.parse().ok()).unwrap_or(0);
    (now_min - (h * 60 + m)).rem_euclid(1440)
}

#[cfg(test)]
mod tri {
    #[test]
    fn heure_wwff() {
        // 1798899900 = 2027-01-02 14:25:00 UTC
        assert_eq!(super::hhmm_wwff("1798899900"), "14:25");
        assert_eq!(super::hhmm_wwff("1798899900000"), "14:25");
        assert_eq!(super::hhmm_wwff("2026-12-12T21:40:12"), "21:40");
        assert_eq!(super::hhmm_wwff("21:40"), "21:40");
    }
    #[test]
    fn age() {
        assert_eq!(super::age_min("23:58", 2), 4);
        assert_eq!(super::age_min("21:05", 21 * 60 + 23), 18);
    }
}

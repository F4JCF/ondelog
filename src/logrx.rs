//! Réception des QSO envoyés par d'autres logiciels (VarAC, JS8Call, Fldigi…) sur le réseau local.
//! Un même port écoute en UDP et en TCP et comprend :
//!  - un enregistrement ADIF brut (« Log4OM », « UcxLog », « HRD » de VarAC, JTAlert…) ;
//!  - le XML « contactinfo » de N1MM (UDP ou TCP) ;
//!  - la commande « externallog » de DXKeeper (TCP) ;
//!  - les messages UDP de WSJT-X (QSO notés).
use crate::db::Qso;
use crate::shared::Shared;
use std::io::Read;
use std::net::{Ipv4Addr, SocketAddrV4, TcpListener, UdpSocket};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Default)]
pub struct State {
    /// QSO reçus (QSO, logiciel d'origine), à noter au carnet par l'interface
    pub logged: Vec<(Qso, String)>,
    pub msg: String,
    /// dernier QSO reçu : (logiciel, indicatif, heure locale)
    pub last: Option<(String, String, String)>,
}

fn tag<'a>(xml: &'a str, name: &str) -> Option<&'a str> {
    let lo = xml.to_ascii_lowercase();
    let open = format!("<{name}>");
    let a = lo.find(&open)? + open.len();
    let b = a + lo.get(a..)?.find(&format!("</{name}>"))?;
    xml.get(a..b).map(|s| s.trim())
}

fn xml_unescape(s: &str) -> String {
    s.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&")
}

/// XML « contactinfo » de N1MM
fn from_n1mm(xml: &str) -> Option<(Qso, String)> {
    let g = |n: &str| tag(xml, n).map(xml_unescape).unwrap_or_default();
    let call = g("call").to_uppercase();
    let ts = g("timestamp");
    if call.is_empty() || ts.len() < 16 || !ts.is_ascii() {
        return None;
    }
    let start = if ts.len() >= 19 { ts[..19].to_string() } else { format!("{}:00", &ts[..16]) };
    // fréquences en dizaines de hertz
    let f10: f64 = g("txfreq").parse().or_else(|_| g("rxfreq").parse()).unwrap_or(0.0);
    let freq = f10 * 10.0 / 1e6;
    let mode = g("mode").to_uppercase();
    let mut q = Qso {
        call,
        start,
        freq,
        band: crate::bands::band_for(freq).unwrap_or("").to_string(),
        mode,
        rst_sent: g("snt"),
        rst_rcvd: g("rcv"),
        name: g("name"),
        qth: g("qth"),
        gridsquare: g("gridsquare").to_uppercase(),
        comment: g("comment"),
        station_callsign: g("mycall").to_uppercase(),
        tx_pwr: g("power"),
        ..Default::default()
    };
    let op = g("operator");
    if !op.is_empty() {
        q.extra.insert("OPERATOR".into(), op.to_uppercase());
    }
    let app = g("app");
    Some((q, if app.is_empty() { "N1MM".into() } else { app }))
}

/// Tout ce qu'un message peut contenir comme QSO
pub fn extract(text: &str) -> Vec<(Qso, String)> {
    let lo = text.to_ascii_lowercase();
    if lo.contains("<contactinfo") {
        return from_n1mm(text).into_iter().collect();
    }
    // DXKeeper : <command:11>externallog<parameters:N><ExternalLogADIF:M>…<eor>
    let body = match lo.find("<externallogadif:") {
        Some(p) => match text.get(p..).and_then(|s| s.find('>')) {
            Some(gt) => text.get(p + gt + 1..).unwrap_or(""),
            None => return vec![],
        },
        None => text,
    };
    let mut body = body.to_string();
    if !body.to_ascii_lowercase().contains("<eor>") {
        body.push_str("<EOR>");
    }
    crate::adif::parse(&body)
        .into_iter()
        .filter_map(|m| {
            let prog = m.get("PROGRAMID").cloned().unwrap_or_default();
            let mut q = crate::adif::record_to_qso(m)?;
            q.extra.remove("PROGRAMID");
            q.extra.remove("PROGRAMVERSION");
            // VarAC peut envoyer « VARA HF » comme mode (au lieu de DYNAMIC / VARA HF)
            if q.mode.to_ascii_uppercase().starts_with("VARA") {
                q.mode = q.mode.to_uppercase();
            }
            let src = if !prog.is_empty() {
                prog
            } else if q.mode.starts_with("VARA") {
                "VarAC".into()
            } else {
                "ADIF".into()
            };
            Some((q, src))
        })
        .collect()
}

/// Requête HTTP (« POST /… ») : elle vient d'un navigateur, jamais d'un logiciel de trafic. Sans ce refus, une page
/// web ouverte sur ce PC pourrait écrire dans le carnet.
fn is_http(b: &[u8]) -> bool {
    let n = b.iter().take_while(|c| c.is_ascii_uppercase()).count();
    n >= 3 && b.get(n) == Some(&b' ') && matches!(b.get(n + 1), Some(b'/' | b'*'))
}

fn deliver(sh: &Arc<Shared>, st: &Arc<Mutex<State>>, text: &str) {
    let list = extract(text);
    if list.is_empty() {
        return;
    }
    let mut g = st.lock().unwrap();
    for (q, src) in list {
        g.last = Some((src.clone(), q.call.clone(), chrono::Local::now().format("%H:%M").to_string()));
        g.logged.push((q, src));
    }
    sh.ctx.request_repaint();
}

/// Fil d'écoute : suit les paramètres (activé, port, réseau local) sans redémarrage
pub fn start(sh: Arc<Shared>) -> Arc<Mutex<State>> {
    let st = Arc::new(Mutex::new(State::default()));
    let st2 = st.clone();
    std::thread::spawn(move || {
        let mut cur: Option<(u16, bool)> = None;
        let mut socks: Option<(UdpSocket, TcpListener)> = None;
        let mut buf = vec![0u8; 65536];
        loop {
            let s = sh.settings();
            let want = s.logrx_on.then_some((s.logrx_port, s.logrx_lan));
            if want != cur {
                socks = None;
                cur = want;
                let msg = match want {
                    None => String::new(),
                    Some((p, lan)) => {
                        let ip = if lan { Ipv4Addr::UNSPECIFIED } else { Ipv4Addr::LOCALHOST };
                        let a = SocketAddrV4::new(ip, p);
                        match (UdpSocket::bind(a), TcpListener::bind(a)) {
                            (Ok(u), Ok(t)) => {
                                let _ = u.set_read_timeout(Some(Duration::from_millis(300)));
                                let _ = t.set_nonblocking(true);
                                socks = Some((u, t));
                                format!("à l'écoute sur le port {p} (UDP et TCP)")
                            }
                            (Err(e), _) | (_, Err(e)) => format!("port {p} indisponible : {e}"),
                        }
                    }
                };
                st2.lock().unwrap().msg = msg;
                sh.ctx.request_repaint();
            }
            let Some((u, t)) = &socks else {
                std::thread::sleep(Duration::from_millis(700));
                continue;
            };
            if let Ok(n) = u.recv(&mut buf) {
                // protocole binaire de WSJT-X (option « HRD » de VarAC, par exemple)
                if buf[..n].starts_with(&[0xAD, 0xBC, 0xCB, 0xDA]) {
                    if let Some(q) = crate::wsjtx::parse(&buf[..n]).and_then(crate::wsjtx::to_qso) {
                        let src = if q.mode.starts_with("VARA") { "VarAC" } else { "WSJT-X" };
                        let mut g = st2.lock().unwrap();
                        g.last = Some((src.into(), q.call.clone(), chrono::Local::now().format("%H:%M").to_string()));
                        g.logged.push((q, src.into()));
                        sh.ctx.request_repaint();
                    }
                } else {
                    deliver(&sh, &st2, &String::from_utf8_lossy(&buf[..n]));
                }
            }
            // TCP : une connexion par QSO (ou plusieurs QSO à la suite)
            while let Ok((mut c, _)) = t.accept() {
                let (sh, st) = (sh.clone(), st2.clone());
                std::thread::spawn(move || {
                    let _ = c.set_nonblocking(false);
                    let _ = c.set_read_timeout(Some(Duration::from_secs(2)));
                    let mut acc: Vec<u8> = Vec::new();
                    let mut b = [0u8; 8192];
                    let mut checked = false;
                    loop {
                        match c.read(&mut b) {
                            Ok(0) => break,
                            Ok(n) => {
                                acc.extend_from_slice(&b[..n]);
                                if !checked && acc.len() >= 12 {
                                    checked = true;
                                    if is_http(&acc) {
                                        return;
                                    }
                                }
                                // enregistrement complet : on le traite sans attendre la fin de la connexion
                                let txt = String::from_utf8_lossy(&acc).to_ascii_lowercase();
                                let end = txt.rfind("<eor>").map(|p| p + 5).or_else(|| txt.rfind("</contactinfo>").map(|p| p + 14));
                                if let Some(e) = end {
                                    let done: Vec<u8> = acc.drain(..e.min(acc.len())).collect();
                                    deliver(&sh, &st, &String::from_utf8_lossy(&done));
                                }
                                if acc.len() > 1_000_000 {
                                    break;
                                }
                            }
                            Err(_) => break,
                        }
                    }
                    if !acc.is_empty() && (checked || !is_http(&acc)) {
                        deliver(&sh, &st, &String::from_utf8_lossy(&acc));
                    }
                });
            }
        }
    });
    st
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn navigateur_refuse() {
        assert!(is_http(b"POST / HTTP/1.1\r\n"));
        assert!(is_http(b"GET /?a=1 HTTP/1.1\r\n"));
        assert!(is_http(b"OPTIONS * HTTP/1.1\r\n"));
        assert!(!is_http(b"<call:5>F1ABC<eor>"));
        assert!(!is_http(b"ADIF Export\n<EOH>"));
        assert!(!is_http(b"<?xml version=\"1.0\"?>"));
    }

    #[test]
    fn tcp_carnet_et_navigateur() {
        use std::io::Write;
        // le port libre trouvé peut être repris par un autre test avant l'ouverture : on attend l'écoute, sinon un autre port
        let (st, port) = (0..10)
            .find_map(|_| {
                let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
                let mut s = crate::settings::Settings::default();
                s.logrx_port = port;
                let st = start(crate::shared::for_test(s));
                for _ in 0..200 {
                    let msg = st.lock().unwrap().msg.clone();
                    if !msg.is_empty() {
                        return msg.starts_with("à l'écoute").then_some((st, port));
                    }
                    std::thread::sleep(Duration::from_millis(50));
                }
                None
            })
            .expect("aucun port disponible");
        let rec = |c: &str| format!("<call:5>{c}<qso_date:8>20261221<time_on:4>1200<band:3>20m<mode:3>SSB<eor>");
        let send = |parts: &[String]| {
            let mut c = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
            for p in parts {
                let _ = c.write_all(p.as_bytes());
                std::thread::sleep(Duration::from_millis(100));
            }
        };
        send(&[format!("POST / HTTP/1.1\r\nHost: x\r\n\r\n<EOH>{}", rec("F1WEB"))]);
        send(&["POST / HTTP/1.1\r\nHost: x\r\n\r\n".into(), format!("<EOH>{}", rec("F2WEB"))]);
        send(&[rec("F1ABC"), rec("F2ABC")]);
        std::thread::sleep(Duration::from_millis(800));
        let calls: Vec<String> = st.lock().unwrap().logged.iter().map(|x| x.0.call.clone()).collect();
        assert_eq!(calls, ["F1ABC", "F2ABC"]);
    }

    #[test]
    fn formats() {
        let a = extract("<call:6>DL1ABC <qso_date:8>20261215 <time_on:6>215800 <freq:9>14.105000 <mode:7>DYNAMIC <submode:7>VARA HF <rst_sent:3>+05 <name:5>José <programid:5>VarAC <eor>");
        assert_eq!(a.len(), 1);
        assert_eq!(a[0].0.mode, "VARA HF");
        assert_eq!(a[0].0.band, "20m");
        assert_eq!(a[0].0.name, "José");
        assert_eq!(a[0].1, "VarAC");
        let b = extract("<command:11>externallog<parameters:120><ExternalLogADIF:100><call:5>F1ABC<qso_date:8>20261215<time_on:4>2200<mode:7>VARA HF<band:3>40m<eor>");
        assert_eq!(b.len(), 1);
        assert_eq!(b[0].0.call, "F1ABC");
        assert_eq!(b[0].0.mode, "VARA HF");
        let c = extract("<?xml version=\"1.0\"?><contactinfo><app>VarAC</app><timestamp>2026-12-15 22:01:05</timestamp><mycall>F4JCF</mycall><rxfreq>710500</rxfreq><txfreq>710500</txfreq><mode>VARA HF</mode><call>ea5xyz</call><snt>-3</snt><rcv>+2</rcv></contactinfo>");
        assert_eq!(c.len(), 1);
        assert_eq!(c[0].0.call, "EA5XYZ");
        assert_eq!(c[0].0.start, "2026-12-15 22:01:05");
        assert!((c[0].0.freq - 7.105).abs() < 1e-6);
        assert_eq!(c[0].1, "VarAC");
        assert!(extract("bonjour Ê").is_empty());
    }
}

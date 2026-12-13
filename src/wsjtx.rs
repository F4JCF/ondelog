//! Lien avec WSJT-X (et JTDX, MSHV, JS8Call) : écoute des messages UDP du protocole « NetworkMessage »
//! de WSJT-X. Les QSO notés là-bas arrivent au carnet ; l'état (fréquence, mode, correspondant) est affiché.
use crate::db::Qso;
use crate::shared::Shared;
use std::net::{Ipv4Addr, SocketAddrV4, UdpSocket};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const MAGIC: u32 = 0xADBC_CBDA;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Status {
    pub program: String,
    pub dial_hz: u64,
    pub mode: String,
    pub dx_call: String,
    pub dx_grid: String,
    pub de_call: String,
    pub transmitting: bool,
}

#[derive(Default)]
pub struct State {
    pub status: Option<(Status, Instant)>,
    /// QSO reçus, à noter au carnet par l'interface
    pub logged: Vec<Qso>,
    pub msg: String,
}

/// Lecteur des types Qt QDataStream (gros-boutiste)
struct Rd<'a> {
    b: &'a [u8],
    p: usize,
}

impl<'a> Rd<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let s = self.b.get(self.p..self.p + n)?;
        self.p += n;
        Some(s)
    }
    fn u8(&mut self) -> Option<u8> {
        Some(self.take(1)?[0])
    }
    fn u32(&mut self) -> Option<u32> {
        Some(u32::from_be_bytes(self.take(4)?.try_into().ok()?))
    }
    fn u64(&mut self) -> Option<u64> {
        Some(u64::from_be_bytes(self.take(8)?.try_into().ok()?))
    }
    fn i64(&mut self) -> Option<i64> {
        Some(self.u64()? as i64)
    }
    fn bool(&mut self) -> Option<bool> {
        Some(self.u8()? != 0)
    }
    /// QByteArray utf-8 : longueur u32 (0xffffffff = nul) puis les octets
    fn s(&mut self) -> Option<String> {
        let n = self.u32()?;
        if n == u32::MAX {
            return Some(String::new());
        }
        Some(String::from_utf8_lossy(self.take(n as usize)?).trim().to_string())
    }
    /// QDateTime : jour julien i64, ms depuis minuit u32, spécification de temps u8 (+ décalage si 2)
    fn datetime(&mut self) -> Option<String> {
        let jd = self.i64()?;
        let ms = self.u32()?;
        if self.u8()? == 2 {
            self.u32()?;
        }
        let d = chrono::NaiveDate::from_num_days_from_ce_opt((jd - 1_721_425) as i32)?;
        let t = chrono::NaiveTime::from_num_seconds_from_midnight_opt(ms / 1000, 0)?;
        Some(format!("{} {}", d.format("%Y-%m-%d"), t.format("%H:%M:%S")))
    }
}

pub enum Msg {
    Status(Status),
    Adif(String),
    Logged(Qso),
    Other,
}

pub fn parse(b: &[u8]) -> Option<Msg> {
    let mut r = Rd { b, p: 0 };
    if r.u32()? != MAGIC {
        return None;
    }
    let _schema = r.u32()?;
    let kind = r.u32()?;
    let id = r.s()?;
    Some(match kind {
        1 => {
            let dial_hz = r.u64()?;
            let mode = r.s()?;
            let dx_call = r.s()?;
            let _report = r.s()?;
            let _tx_mode = r.s()?;
            let _tx_enabled = r.bool()?;
            let transmitting = r.bool()?;
            let _decoding = r.bool()?;
            let _rx_df = r.u32()?;
            let _tx_df = r.u32()?;
            let de_call = r.s()?;
            let _de_grid = r.s()?;
            let dx_grid = r.s()?;
            Msg::Status(Status { program: id, dial_hz, mode, dx_call, dx_grid, de_call, transmitting })
        }
        5 => {
            let _off = r.datetime()?;
            let call = r.s()?.to_uppercase();
            let grid = r.s()?.to_uppercase();
            let hz = r.u64()?;
            let mode = r.s()?;
            let rst_sent = r.s()?;
            let rst_rcvd = r.s()?;
            let tx_pwr = r.s()?;
            let comment = r.s()?;
            let name = r.s()?;
            let start = r.datetime()?;
            let operator = r.s().unwrap_or_default();
            let my_call = r.s().unwrap_or_default();
            let my_grid = r.s().unwrap_or_default();
            let freq = hz as f64 / 1e6;
            let mut q = Qso {
                call,
                start,
                freq,
                band: crate::bands::band_for(freq).unwrap_or("").to_string(),
                mode: mode.to_uppercase(),
                rst_sent,
                rst_rcvd,
                name,
                gridsquare: grid,
                comment,
                station_callsign: my_call.to_uppercase(),
                my_gridsquare: my_grid.to_uppercase(),
                tx_pwr,
                ..Default::default()
            };
            if !operator.is_empty() {
                q.extra.insert("OPERATOR".into(), operator.to_uppercase());
            }
            Msg::Logged(q)
        }
        12 => Msg::Adif(r.s()?),
        _ => Msg::Other,
    })
}

/// QSO tiré d'un message (ADIF ou « QSO Logged »)
pub fn to_qso(m: Msg) -> Option<Qso> {
    match m {
        Msg::Logged(q) if !q.call.is_empty() => Some(q),
        Msg::Adif(t) => crate::adif::parse(&t).into_iter().next().and_then(crate::adif::record_to_qso),
        _ => None,
    }
}

fn bind(addr: &str, port: u16) -> std::io::Result<UdpSocket> {
    let ip: Ipv4Addr = addr.trim().parse().unwrap_or(Ipv4Addr::LOCALHOST);
    let sock = socket2::Socket::new(socket2::Domain::IPV4, socket2::Type::DGRAM, Some(socket2::Protocol::UDP))?;
    // en multidiffusion, plusieurs programmes (JTAlert, GridTracker…) peuvent écouter le même port
    sock.set_reuse_address(true)?;
    #[cfg(unix)]
    sock.set_reuse_port(true)?;
    let local = if ip.is_multicast() { Ipv4Addr::UNSPECIFIED } else { ip };
    sock.bind(&SocketAddrV4::new(local, port).into())?;
    let s: UdpSocket = sock.into();
    if ip.is_multicast() {
        s.join_multicast_v4(&ip, &Ipv4Addr::UNSPECIFIED)?;
    }
    s.set_read_timeout(Some(Duration::from_millis(500)))?;
    Ok(s)
}

/// Fil d'écoute : suit les paramètres (activé, adresse, port) sans redémarrage
pub fn start(sh: Arc<Shared>) -> Arc<Mutex<State>> {
    let st = Arc::new(Mutex::new(State::default()));
    let st2 = st.clone();
    std::thread::spawn(move || {
        let mut cur: Option<(String, u16)> = None;
        let mut sock: Option<UdpSocket> = None;
        let mut buf = vec![0u8; 65536];
        loop {
            let s = sh.settings();
            let want = s.wsjtx_on.then(|| (s.wsjtx_addr.clone(), s.wsjtx_port));
            if want != cur {
                sock = None;
                cur = want.clone();
                let msg = match &want {
                    None => String::new(),
                    Some((a, p)) => match bind(a, *p) {
                        Ok(x) => {
                            sock = Some(x);
                            format!("à l'écoute sur {a}:{p}")
                        }
                        Err(e) => format!("port {p} indisponible : {e}"),
                    },
                };
                let mut g = st2.lock().unwrap();
                g.msg = msg;
                g.status = None;
                sh.ctx.request_repaint();
            }
            let Some(so) = &sock else {
                std::thread::sleep(Duration::from_millis(700));
                continue;
            };
            let Ok(n) = so.recv(&mut buf) else { continue };
            match parse(&buf[..n]) {
                Some(Msg::Status(x)) => {
                    let mut g = st2.lock().unwrap();
                    if g.status.as_ref().map(|s| s.0 != x).unwrap_or(true) {
                        sh.ctx.request_repaint();
                    }
                    g.status = Some((x, Instant::now()));
                }
                Some(m @ (Msg::Adif(_) | Msg::Logged(_))) => {
                    if let Some(q) = to_qso(m) {
                        st2.lock().unwrap().logged.push(q);
                        sh.ctx.request_repaint();
                    }
                }
                _ => {}
            }
        }
    });
    st
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(out: &mut Vec<u8>, t: &str) {
        out.extend((t.len() as u32).to_be_bytes());
        out.extend(t.as_bytes());
    }
    fn head(kind: u32) -> Vec<u8> {
        let mut v = vec![];
        v.extend(MAGIC.to_be_bytes());
        v.extend(3u32.to_be_bytes());
        v.extend(kind.to_be_bytes());
        s(&mut v, "WSJT-X");
        v
    }
    fn dt(v: &mut Vec<u8>, jd: i64, ms: u32) {
        v.extend(jd.to_be_bytes());
        v.extend(ms.to_be_bytes());
        v.push(1);
    }

    #[test]
    fn messages() {
        // état
        let mut v = head(1);
        v.extend(14_074_000u64.to_be_bytes());
        for t in ["FT8", "EA3XYZ", "-12", "FT8"] {
            s(&mut v, t);
        }
        v.extend([1, 0, 1]);
        v.extend(1200u32.to_be_bytes());
        v.extend(1500u32.to_be_bytes());
        for t in ["F4JCF", "JN33", "JN11"] {
            s(&mut v, t);
        }
        match parse(&v) {
            Some(Msg::Status(x)) => {
                assert_eq!((x.dial_hz, x.mode.as_str(), x.dx_call.as_str(), x.dx_grid.as_str()), (14_074_000, "FT8", "EA3XYZ", "JN11"));
            }
            _ => panic!("état"),
        }
        // QSO noté (2026-12-13 = jour julien 2461388)
        let mut v = head(5);
        dt(&mut v, 2_461_388, (10 * 3600 + 21 * 60) * 1000);
        for t in ["EA3XYZ", "JN11"] {
            s(&mut v, t);
        }
        v.extend(14_074_000u64.to_be_bytes());
        for t in ["FT8", "-07", "-12", "50", "", "Jordi"] {
            s(&mut v, t);
        }
        dt(&mut v, 2_461_388, (10 * 3600 + 20 * 60 + 15) * 1000);
        for t in ["", "F4JCF", "JN33MO"] {
            s(&mut v, t);
        }
        let q = to_qso(parse(&v).unwrap()).unwrap();
        assert_eq!(q.call, "EA3XYZ");
        assert_eq!(q.start, "2026-12-13 10:20:15");
        assert_eq!(q.band, "20m");
        assert_eq!((q.rst_sent.as_str(), q.rst_rcvd.as_str(), q.name.as_str()), ("-07", "-12", "Jordi"));
        // ADIF
        let mut v = head(12);
        s(&mut v, "<adif_ver:5>3.1.0 <EOH> <call:6>DL1ABC <gridsquare:4>JO62 <mode:4>MFSK <submode:3>FT4 <qso_date:8>20261213 <time_on:6>102500 <freq:9>14.080500 <band:3>20m <rst_sent:3>-05 <rst_rcvd:3>+02 <EOR>");
        let q = to_qso(parse(&v).unwrap()).unwrap();
        assert_eq!((q.call.as_str(), q.mode.as_str(), q.start.as_str()), ("DL1ABC", "FT4", "2026-12-13 10:25:00"));
        assert!(parse(b"autre chose").is_none());
    }
}

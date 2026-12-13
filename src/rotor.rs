//! Rotor d'antenne : Yaesu GS-232 (et les interfaces qui l'imitent), Hy-Gain DCU-1, ou rotctld (Hamlib).
//! Un fil lit l'azimut chaque seconde et exécute les ordres (aller à, arrêt).
use crate::shared::Shared;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const BACKENDS: &[(&str, &str)] = &[
    ("none", "Aucun rotor"),
    ("gs232", "Yaesu GS-232 (G-1000DXC, G-2800, ERC, K3NG…)"),
    ("dcu1", "Hy-Gain DCU-1 / DCU-2"),
    ("rotctld", "rotctld (Hamlib, réseau)"),
];

pub enum Cmd {
    Goto(f64),
    /// azimut et élévation (satellites) ; élévation ignorée si le rotor ne la gère pas
    GotoAzEl(f64, f64),
    Stop,
}

#[derive(Default)]
pub struct State {
    pub az: Option<f64>,
    pub target: Option<f64>,
    pub msg: String,
    pub moving: bool,
}

/// Analyse la réponse d'un rotor : « +0123 » (GS-232), « AZ=123 », « ;123 » (DCU-1), « 123.4 » (rotctld)
pub fn parse_az(s: &str) -> Option<f64> {
    let t = s.trim().trim_start_matches(';');
    let t = t.strip_prefix("AZ=").unwrap_or(t);
    let t = t.strip_prefix('+').unwrap_or(t);
    let num: String = t.chars().take_while(|c| c.is_ascii_digit() || *c == '.' || *c == '-').collect();
    let v: f64 = num.parse().ok()?;
    (-180.0..=540.0).contains(&v).then_some(v)
}

trait Rotor {
    fn position(&mut self) -> Result<f64, String>;
    fn goto(&mut self, az: f64) -> Result<(), String>;
    fn stop(&mut self) -> Result<(), String>;
    fn goto_azel(&mut self, az: f64, _el: f64) -> Result<(), String> {
        self.goto(az)
    }
}

struct SerialRot {
    port: Box<dyn serialport::SerialPort>,
    dcu: bool,
    elev: bool,
}

impl SerialRot {
    fn ask(&mut self, cmd: &str, term: u8) -> Result<String, String> {
        let _ = self.port.clear(serialport::ClearBuffer::Input);
        self.port.write_all(cmd.as_bytes()).map_err(|e| e.to_string())?;
        let deadline = Instant::now() + Duration::from_millis(800);
        let mut s = Vec::new();
        let mut b = [0u8; 1];
        while Instant::now() < deadline {
            match self.port.read(&mut b) {
                Ok(1) => {
                    if b[0] == term || b[0] == b'\n' {
                        if s.iter().any(|c: &u8| c.is_ascii_digit()) {
                            return Ok(String::from_utf8_lossy(&s).to_string());
                        }
                        s.clear();
                    } else {
                        s.push(b[0]);
                    }
                }
                Ok(_) => {}
                Err(e) if e.kind() == std::io::ErrorKind::TimedOut => break,
                Err(e) => return Err(e.to_string()),
            }
        }
        if s.iter().any(|c| c.is_ascii_digit()) {
            return Ok(String::from_utf8_lossy(&s).to_string());
        }
        Err("pas de réponse du rotor".into())
    }
}

impl Rotor for SerialRot {
    fn position(&mut self) -> Result<f64, String> {
        let r = if self.dcu { self.ask("AI1;", b';')? } else { self.ask("C\r", b'\r')? };
        parse_az(&r).ok_or(format!("réponse incomprise : {r}"))
    }
    fn goto(&mut self, az: f64) -> Result<(), String> {
        let a = az.round().rem_euclid(360.0) as u32;
        let cmd = if self.dcu { format!("AP1{a:03};AM1;") } else { format!("M{a:03}\r") };
        self.port.write_all(cmd.as_bytes()).map_err(|e| e.to_string())
    }
    fn stop(&mut self) -> Result<(), String> {
        let cmd = if self.dcu { ";" } else { "S\r" };
        self.port.write_all(cmd.as_bytes()).map_err(|e| e.to_string())
    }
    fn goto_azel(&mut self, az: f64, el: f64) -> Result<(), String> {
        if self.dcu || !self.elev {
            return self.goto(az);
        }
        let a = az.round().rem_euclid(360.0) as u32;
        let e = el.round().clamp(0.0, 180.0) as u32;
        self.port.write_all(format!("W{a:03} {e:03}\r").as_bytes()).map_err(|e| e.to_string())
    }
}

struct Rotctld {
    r: BufReader<TcpStream>,
    w: TcpStream,
    elev: bool,
}

impl Rotctld {
    fn line(&mut self) -> Result<String, String> {
        let mut l = String::new();
        self.r.read_line(&mut l).map_err(|e| e.to_string())?;
        Ok(l.trim().to_string())
    }
}

impl Rotor for Rotctld {
    fn position(&mut self) -> Result<f64, String> {
        self.w.write_all(b"p\n").map_err(|e| e.to_string())?;
        let az = self.line()?;
        let _el = self.line()?;
        parse_az(&az).ok_or(format!("réponse incomprise : {az}"))
    }
    fn goto(&mut self, az: f64) -> Result<(), String> {
        self.w.write_all(format!("P {:.1} 0\n", az.rem_euclid(360.0)).as_bytes()).map_err(|e| e.to_string())?;
        self.line().map(|_| ())
    }
    fn stop(&mut self) -> Result<(), String> {
        self.w.write_all(b"S\n").map_err(|e| e.to_string())?;
        self.line().map(|_| ())
    }
    fn goto_azel(&mut self, az: f64, el: f64) -> Result<(), String> {
        let e = if self.elev { el.clamp(0.0, 90.0) } else { 0.0 };
        self.w.write_all(format!("P {:.1} {:.1}\n", az.rem_euclid(360.0), e).as_bytes()).map_err(|e| e.to_string())?;
        self.line().map(|_| ())
    }
}

fn open(s: &crate::settings::Settings) -> Result<Box<dyn Rotor>, String> {
    match s.rot_backend.as_str() {
        "gs232" | "dcu1" => {
            let port = serialport::new(s.rot_port.trim(), s.rot_baud)
                .timeout(Duration::from_millis(200))
                .open()
                .map_err(|e| {
                    let t = e.to_string();
                    if t.contains("No such file") || t.contains("os error 2") {
                        format!("port {} absent (rotor débranché ?)", s.rot_port)
                    } else {
                        t
                    }
                })?;
            Ok(Box::new(SerialRot { port, dcu: s.rot_backend == "dcu1", elev: s.rot_elev }))
        }
        "rotctld" => {
            use std::net::ToSocketAddrs;
            let a = (s.rot_host.trim(), s.rot_tcp)
                .to_socket_addrs()
                .map_err(|e| e.to_string())?
                .next()
                .ok_or("adresse rotctld invalide")?;
            let w = TcpStream::connect_timeout(&a, Duration::from_secs(2)).map_err(|e| format!("rotctld injoignable : {e}"))?;
            let _ = w.set_read_timeout(Some(Duration::from_secs(2)));
            let r = BufReader::new(w.try_clone().map_err(|e| e.to_string())?);
            Ok(Box::new(Rotctld { r, w, elev: s.rot_elev }))
        }
        _ => Err(String::new()),
    }
}

pub struct RotorLink {
    pub st: Arc<Mutex<State>>,
    tx: Sender<Cmd>,
}

impl RotorLink {
    pub fn send(&self, c: Cmd) {
        let mut g = self.st.lock().unwrap();
        match &c {
            Cmd::Goto(a) | Cmd::GotoAzEl(a, _) => {
                g.target = Some(a.rem_euclid(360.0));
                g.moving = true;
            }
            Cmd::Stop => {
                g.target = None;
                g.moving = false;
            }
        }
        drop(g);
        let _ = self.tx.send(c);
    }
}

pub fn start(sh: Arc<Shared>) -> RotorLink {
    let st = Arc::new(Mutex::new(State::default()));
    let (tx, rx): (Sender<Cmd>, Receiver<Cmd>) = channel();
    let st2 = st.clone();
    std::thread::spawn(move || {
        let mut key = String::new();
        let mut dev: Option<Box<dyn Rotor>> = None;
        let mut retry = Instant::now();
        loop {
            let s = sh.settings();
            let k = format!("{}|{}|{}|{}|{}|{}", s.rot_backend, s.rot_port, s.rot_baud, s.rot_host, s.rot_tcp, s.rot_elev);
            if k != key {
                key = k;
                dev = None;
                retry = Instant::now();
                let mut g = st2.lock().unwrap();
                g.az = None;
                g.msg.clear();
            }
            if s.rot_backend == "none" {
                while rx.try_recv().is_ok() {}
                std::thread::sleep(Duration::from_millis(500));
                continue;
            }
            if dev.is_none() && Instant::now() >= retry {
                match open(&s) {
                    Ok(d) => {
                        dev = Some(d);
                        st2.lock().unwrap().msg.clear();
                    }
                    Err(e) => {
                        let mut g = st2.lock().unwrap();
                        g.az = None;
                        g.msg = e;
                        retry = Instant::now() + Duration::from_secs(5);
                    }
                }
                sh.ctx.request_repaint();
            }
            let Some(d) = dev.as_mut() else {
                while rx.try_recv().is_ok() {}
                std::thread::sleep(Duration::from_millis(300));
                continue;
            };
            let mut failed = None;
            while let Ok(c) = rx.try_recv() {
                let r = match c {
                    Cmd::Goto(a) => d.goto(a),
                    Cmd::GotoAzEl(a, e) => d.goto_azel(a, e),
                    Cmd::Stop => d.stop(),
                };
                if let Err(e) = r {
                    failed = Some(e);
                }
            }
            match d.position() {
                Ok(az) => {
                    let mut g = st2.lock().unwrap();
                    g.az = Some(az);
                    if let Some(t) = g.target {
                        let diff = ((az - t + 540.0).rem_euclid(360.0) - 180.0).abs();
                        if diff < 3.0 {
                            g.moving = false;
                        }
                    }
                    if let Some(e) = failed {
                        g.msg = e;
                    } else {
                        g.msg.clear();
                    }
                }
                Err(e) => {
                    let mut g = st2.lock().unwrap();
                    g.msg = e;
                    g.az = None;
                    dev = None;
                    retry = Instant::now() + Duration::from_secs(3);
                }
            }
            sh.ctx.request_repaint();
            std::thread::sleep(Duration::from_millis(700));
        }
    });
    RotorLink { st, tx }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reponses() {
        assert_eq!(parse_az("+0123"), Some(123.0));
        assert_eq!(parse_az("AZ=045"), Some(45.0));
        assert_eq!(parse_az(";270"), Some(270.0));
        assert_eq!(parse_az("181.500000"), Some(181.5));
        assert_eq!(parse_az("+0450"), Some(450.0));
        assert_eq!(parse_az("?>"), None);
    }

    #[test]
    fn rotctld_simule() {
        use std::net::TcpListener;
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let t = std::thread::spawn(move || {
            let (s, _) = l.accept().unwrap();
            let mut r = BufReader::new(s.try_clone().unwrap());
            let mut w = s;
            let mut az = 10.0;
            let mut line = String::new();
            for _ in 0..3 {
                line.clear();
                r.read_line(&mut line).unwrap();
                let c = line.trim().to_string();
                if c == "p" {
                    w.write_all(format!("{az:.6}\n0.000000\n").as_bytes()).unwrap();
                } else if let Some(x) = c.strip_prefix("P ") {
                    az = x.split(' ').next().unwrap().parse().unwrap();
                    w.write_all(b"RPRT 0\n").unwrap();
                } else {
                    w.write_all(b"RPRT 0\n").unwrap();
                }
            }
        });
        let s = crate::settings::Settings { rot_backend: "rotctld".into(), rot_host: "127.0.0.1".into(), rot_tcp: port, ..Default::default() };
        let mut d = open(&s).unwrap();
        assert_eq!(d.position().unwrap(), 10.0);
        d.goto(-45.0).unwrap();
        assert_eq!(d.position().unwrap(), 315.0);
        t.join().unwrap();
    }
}

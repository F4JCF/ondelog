//! GPS : position du portable, lue sur un récepteur GPS USB (trames NMEA sur un port série) ou par gpsd (Linux).
//! Donne le locator et sert à proposer le parc ou le sommet le plus proche (refs::RefDb::nearest).
use std::io::{BufRead, BufReader, Write};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::shared::Shared;

#[derive(Clone, Debug, PartialEq)]
pub struct Fix {
    pub lat: f64,
    pub lon: f64,
    pub alt: Option<f64>,
    pub sats: Option<u32>,
    /// heure UTC du point (HH:MM:SS)
    pub time: String,
}

impl Fix {
    pub fn grid(&self) -> String {
        crate::refs::latlon_to_grid(self.lat, self.lon).to_uppercase()
    }
}

/// Coordonnée NMEA (ddmm.mmmm ou dddmm.mmmm) + hémisphère -> degrés décimaux
fn coord(v: &str, hemi: &str) -> Option<f64> {
    let dot = v.find('.').unwrap_or(v.len());
    if dot < 3 {
        return None;
    }
    let deg: f64 = v[..dot - 2].parse().ok()?;
    let min: f64 = v[dot - 2..].parse().ok()?;
    let x = deg + min / 60.0;
    Some(if hemi == "S" || hemi == "W" { -x } else { x })
}

fn checksum_ok(line: &str) -> bool {
    let Some(body) = line.strip_prefix('$') else { return false };
    match body.split_once('*') {
        Some((data, cs)) => {
            let x = data.bytes().fold(0u8, |a, b| a ^ b);
            u8::from_str_radix(cs.trim(), 16).map(|c| c == x).unwrap_or(false)
        }
        None => true, // certains récepteurs n'en mettent pas
    }
}

/// Suivi des trames NMEA : GGA (position, altitude, satellites) et RMC (position, validité)
#[derive(Default)]
pub struct Nmea {
    pub fix: Option<Fix>,
    pub sats: Option<u32>,
    pub valid: bool,
}

impl Nmea {
    /// Traite une ligne ; renvoie true si la position a changé
    pub fn line(&mut self, line: &str) -> bool {
        let line = line.trim();
        if !checksum_ok(line) {
            return false;
        }
        let data = line.get(1..).unwrap_or("").split('*').next().unwrap_or("");
        let f: Vec<&str> = data.split(',').collect();
        let kind = f[0].get(2..).unwrap_or("");
        match kind {
            "GGA" if f.len() >= 10 => {
                let q: u32 = f[6].parse().unwrap_or(0);
                self.sats = f[7].parse().ok();
                if q == 0 {
                    self.valid = false;
                    return false;
                }
                let (Some(lat), Some(lon)) = (coord(f[2], f[3]), coord(f[4], f[5])) else { return false };
                self.valid = true;
                self.fix = Some(Fix { lat, lon, alt: f[9].parse().ok(), sats: self.sats, time: hms(f[1]) });
                true
            }
            "RMC" if f.len() >= 7 => {
                if f[2] != "A" {
                    self.valid = false;
                    return false;
                }
                let (Some(lat), Some(lon)) = (coord(f[3], f[4]), coord(f[5], f[6])) else { return false };
                self.valid = true;
                let alt = self.fix.as_ref().and_then(|x| x.alt);
                self.fix = Some(Fix { lat, lon, alt, sats: self.sats, time: hms(f[1]) });
                true
            }
            "GSV" if f.len() >= 4 => false,
            _ => false,
        }
    }
}

fn hms(t: &str) -> String {
    if t.len() >= 6 && t.as_bytes()[..6].is_ascii() {
        format!("{}:{}:{}", &t[0..2], &t[2..4], &t[4..6])
    } else {
        String::new()
    }
}

/// Ports série où un récepteur GPS est probable (pour la liste des paramètres)
pub fn ports() -> Vec<String> {
    serialport::available_ports().map(|v| v.into_iter().map(|p| p.port_name).collect()).unwrap_or_default()
}

fn set(sh: &Shared, fix: Option<Fix>, msg: String) {
    let mut st = sh.status.lock().unwrap();
    if st.gps != fix || st.gps_msg != msg {
        st.gps = fix;
        st.gps_msg = msg;
        drop(st);
        sh.ctx.request_repaint();
    }
}

/// Fil de lecture du GPS ; se relance quand les réglages changent
pub fn start(sh: Arc<Shared>) {
    std::thread::spawn(move || loop {
        let c = sh.settings();
        let sig = (c.gps_source.clone(), c.gps_port.clone(), c.gps_baud, c.gps_host.clone());
        let changed = || {
            let c = sh.settings();
            (c.gps_source.clone(), c.gps_port.clone(), c.gps_baud, c.gps_host.clone()) != sig
        };
        match c.gps_source.as_str() {
            "nmea" if !c.gps_port.is_empty() => run_nmea(&sh, &c.gps_port, c.gps_baud, &changed),
            "gpsd" => run_gpsd(&sh, &c.gps_host, &changed),
            _ => {
                set(&sh, None, String::new());
                while !changed() {
                    std::thread::sleep(Duration::from_secs(1));
                }
                continue;
            }
        }
        // déconnecté ou en erreur : on réessaie (ou on applique les nouveaux réglages)
        for _ in 0..5 {
            if changed() {
                break;
            }
            std::thread::sleep(Duration::from_secs(1));
        }
    });
}

fn run_nmea(sh: &Shared, port: &str, baud: u32, changed: &dyn Fn() -> bool) {
    let p = match serialport::new(port, baud).timeout(Duration::from_millis(500)).open() {
        Ok(p) => p,
        Err(e) => {
            set(sh, None, format!("GPS : port {port} indisponible ({e})"));
            return;
        }
    };
    set(sh, None, format!("GPS : écoute de {port}, recherche des satellites…"));
    let mut r = BufReader::new(p);
    let mut n = Nmea::default();
    let mut last_data = Instant::now();
    let mut line = String::new();
    while !changed() {
        line.clear();
        match r.read_line(&mut line) {
            Ok(0) => return,
            Ok(_) => {
                if line.starts_with('$') {
                    last_data = Instant::now();
                }
                n.line(&line);
                let msg = if n.valid {
                    String::new()
                } else {
                    match n.sats {
                        Some(s) => format!("GPS : pas encore de position ({s} satellites)"),
                        None => "GPS : pas encore de position".to_string(),
                    }
                };
                set(sh, if n.valid { n.fix.clone() } else { None }, msg);
            }
            Err(e) if e.kind() == std::io::ErrorKind::TimedOut => {
                line.clear();
            }
            Err(e) => {
                set(sh, None, format!("GPS : {e}"));
                return;
            }
        }
        if last_data.elapsed() > Duration::from_secs(5) {
            set(sh, None, format!("GPS : aucune trame NMEA sur {port} (vitesse {baud} bauds ?)"));
            last_data = Instant::now();
        }
    }
}

fn run_gpsd(sh: &Shared, host: &str, changed: &dyn Fn() -> bool) {
    let host = if host.trim().is_empty() { "127.0.0.1:2947" } else { host.trim() };
    let addr = if host.contains(':') { host.to_string() } else { format!("{host}:2947") };
    let s = match addr.parse().ok().and_then(|a| std::net::TcpStream::connect_timeout(&a, Duration::from_secs(3)).ok()) {
        Some(s) => s,
        None => {
            set(sh, None, format!("GPS : gpsd injoignable ({addr})"));
            return;
        }
    };
    let _ = s.set_read_timeout(Some(Duration::from_millis(1000)));
    let mut w = match s.try_clone() {
        Ok(w) => w,
        Err(_) => return,
    };
    let _ = w.write_all(b"?WATCH={\"enable\":true,\"json\":true};\n");
    set(sh, None, "GPS : gpsd connecté, recherche des satellites…".into());
    let mut r = BufReader::new(s);
    let mut line = String::new();
    let mut sats: Option<u32> = None;
    while !changed() {
        line.clear();
        match r.read_line(&mut line) {
            Ok(0) => {
                set(sh, None, "GPS : gpsd a fermé la connexion".into());
                return;
            }
            Ok(_) => {
                let Ok(v) = serde_json::from_str::<serde_json::Value>(&line) else { continue };
                match v["class"].as_str() {
                    Some("SKY") => {
                        if let Some(u) = v["uSat"].as_u64() {
                            sats = Some(u as u32);
                        } else if let Some(a) = v["satellites"].as_array() {
                            sats = Some(a.iter().filter(|x| x["used"].as_bool() == Some(true)).count() as u32);
                        }
                    }
                    Some("TPV") => {
                        let mode = v["mode"].as_u64().unwrap_or(0);
                        match (mode >= 2, v["lat"].as_f64(), v["lon"].as_f64()) {
                            (true, Some(lat), Some(lon)) => {
                                let time = v["time"].as_str().and_then(|t| t.get(11..19)).unwrap_or("").to_string();
                                let alt = v["altMSL"].as_f64().or(v["alt"].as_f64());
                                set(sh, Some(Fix { lat, lon, alt, sats, time }), String::new());
                            }
                            _ => set(sh, None, "GPS : pas encore de position".into()),
                        }
                    }
                    _ => {}
                }
            }
            Err(e) if matches!(e.kind(), std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock) => {}
            Err(e) => {
                set(sh, None, format!("GPS : {e}"));
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trames_nmea() {
        let mut n = Nmea::default();
        // exemple classique (somme de contrôle exacte)
        assert!(n.line("$GPGGA,123519,4807.038,N,01131.000,E,1,08,0.9,545.4,M,46.9,M,,*47"));
        let f = n.fix.clone().unwrap();
        assert!((f.lat - 48.1173).abs() < 1e-4);
        assert!((f.lon - 11.516_666).abs() < 1e-4);
        assert_eq!(f.sats, Some(8));
        assert_eq!(f.alt, Some(545.4));
        assert_eq!(f.grid(), "JN58SC");
        // somme de contrôle fausse : ignorée
        assert!(!n.line("$GPGGA,123519,4807.038,N,01131.000,E,1,08,0.9,545.4,M,46.9,M,,*48"));
        // RMC sans position valide
        let mut m = Nmea::default();
        assert!(!m.line("$GPRMC,123519,V,,,,,,,230394,,*3C") && !m.valid);
        assert!(m.line("$GPRMC,081836,A,3751.65,S,14507.36,E,000.0,360.0,130998,011.3,E*62"));
        let f = m.fix.unwrap();
        assert!(f.lat < -37.0 && f.lon > 145.0);
    }
}

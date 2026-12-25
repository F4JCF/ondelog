//! Satellites amateurs : orbites (SGP4), passages, effet Doppler, transpondeurs.
//! Données : orbites (TLE) de CelesTrak et transpondeurs de SatNOGS, mises en cache dans
//! data_dir/satellites et actualisées une fois par jour (orbites) ou par semaine (transpondeurs).
use chrono::{DateTime, Duration, Utc};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver};

pub const TLE_URL: &str = "https://celestrak.org/NORAD/elements/gp.php?GROUP=amateur&FORMAT=tle";
pub const TX_URL: &str = "https://db.satnogs.org/api/transmitters/?format=json&status=active";

const C: f64 = 299_792_458.0;
const WGS84_A: f64 = 6378.137;
const WGS84_F: f64 = 1.0 / 298.257_223_563;

/// Satellite : nom, numéro NORAD et orbite prête à propager
pub struct Sat {
    pub name: String,
    pub norad: u64,
    elements: sgp4::Elements,
    constants: sgp4::Constants,
}

/// Position vue de la station
#[derive(Clone, Copy, Debug, Default)]
pub struct Look {
    pub az: f64,
    pub el: f64,
    pub range_km: f64,
    /// vitesse radiale en m/s (positive : le satellite s'éloigne)
    pub range_rate: f64,
}

#[derive(Clone, Debug)]
pub struct Pass {
    pub aos: DateTime<Utc>,
    pub los: DateTime<Utc>,
    pub tca: DateTime<Utc>,
    pub max_el: f64,
    pub az_aos: f64,
    pub az_los: f64,
    /// passage déjà commencé au moment du calcul
    pub ongoing: bool,
}

/// Transpondeur ou balise d'un satellite (fréquences en Hz)
#[derive(Clone, Debug, PartialEq)]
pub struct Tx {
    pub norad: u64,
    pub desc: String,
    pub down: u64,
    pub down_hi: Option<u64>,
    pub up: Option<u64>,
    pub up_hi: Option<u64>,
    /// FM, LINEAR, CW, PKTFM, USB…
    pub mode: String,
    pub invert: bool,
    pub tone: Option<f64>,
}

impl Tx {
    pub fn linear(&self) -> bool {
        self.down_hi.is_some() && self.up_hi.is_some() && self.up.is_some()
    }
    /// Fréquence de réception par défaut (milieu de la bande pour un transpondeur linéaire)
    pub fn center_down(&self) -> u64 {
        match self.down_hi {
            Some(h) if h > self.down => (self.down + h) / 2,
            _ => self.down,
        }
    }
    /// Fréquence de montée correspondant à une fréquence de descente donnée (au satellite)
    pub fn up_for(&self, down: u64) -> Option<u64> {
        let up = self.up?;
        if self.linear() {
            let (dh, uh) = (self.down_hi?, self.up_hi?);
            let v = if self.invert {
                up as i64 + (dh as i64 - down as i64)
            } else {
                up as i64 + (down as i64 - self.down as i64)
            };
            Some(v.clamp(up as i64, uh as i64) as u64)
        } else {
            Some(up)
        }
    }
    /// Modes du poste : (réception, émission)
    pub fn rig_modes(&self) -> (String, String) {
        let m = self.mode.to_uppercase();
        let (a, b) = if self.linear() || m == "LINEAR" {
            ("USB", if self.invert { "LSB" } else { "USB" })
        } else if m == "CW" {
            ("CW", "CW")
        } else if m.contains("PKT") || m.contains("AFSK") || m.contains("APRS") {
            ("PKTFM", "PKTFM")
        } else if m == "USB" || m == "LSB" {
            (m.as_str(), m.as_str())
        } else {
            ("FM", "FM")
        };
        (a.to_string(), b.to_string())
    }
}

/// Transpondeurs de secours si SatNOGS est injoignable (leur état change : à vérifier)
pub fn builtin() -> Vec<Tx> {
    let t = |norad, desc: &str, down, down_hi, up, up_hi, mode: &str, invert, tone| Tx {
        norad,
        desc: desc.into(),
        down,
        down_hi,
        up,
        up_hi,
        mode: mode.into(),
        invert,
        tone,
    };
    vec![
        t(25544, "ISS — relais FM", 437_800_000, None, Some(145_990_000), None, "FM", false, Some(67.0)),
        t(25544, "ISS — phonie FM (Région 1)", 145_800_000, None, Some(145_200_000), None, "FM", false, None),
        t(25544, "ISS — APRS", 145_825_000, None, Some(145_825_000), None, "PKTFM", false, None),
        t(27607, "SO-50 — relais FM", 436_795_000, None, Some(145_850_000), None, "FM", false, Some(67.0)),
        t(43678, "PO-101 — relais FM", 145_900_000, None, Some(437_500_000), None, "FM", false, Some(141.3)),
        t(44909, "RS-44 — transpondeur linéaire", 435_610_000, Some(435_670_000), Some(145_935_000), Some(145_995_000), "LINEAR", true, None),
        t(7530, "AO-7 — mode B linéaire", 145_925_000, Some(145_975_000), Some(432_125_000), Some(432_175_000), "LINEAR", true, None),
    ]
}

/// Texte TLE (2 ou 3 lignes par satellite)
pub fn parse_tle(text: &str) -> Vec<Sat> {
    let lines: Vec<&str> = text.lines().map(|l| l.trim_end()).filter(|l| !l.trim().is_empty()).collect();
    let mut out = vec![];
    let mut i = 0;
    while i < lines.len() {
        let (name, l1, l2) = if lines[i].starts_with("1 ") && i + 1 < lines.len() && lines[i + 1].starts_with("2 ") {
            i += 2;
            (format!("SAT {}", lines[i - 2].get(2..7).unwrap_or("").trim()), lines[i - 2], lines[i - 1])
        } else if i + 2 < lines.len() && lines[i + 1].starts_with("1 ") && lines[i + 2].starts_with("2 ") {
            i += 3;
            (lines[i - 3].trim().to_string(), lines[i - 2], lines[i - 1])
        } else {
            i += 1;
            continue;
        };
        if let Ok(s) = Sat::new(&name, l1, l2) {
            out.push(s);
        }
    }
    out
}

fn ctcss_in(desc: &str) -> Option<f64> {
    // « 67 Hz », « 67.0Hz », « tone 141,3 Hz »
    let low = desc.to_lowercase();
    let pos = low.find("hz")?;
    let before = low[..pos].trim_end();
    let num: String = before.chars().rev().take_while(|c| c.is_ascii_digit() || *c == '.' || *c == ',').collect::<Vec<_>>().into_iter().rev().collect();
    let v: f64 = num.replace(',', ".").parse().ok()?;
    (60.0..260.0).contains(&v).then_some(v)
}

/// Réponse JSON de SatNOGS -> transpondeurs amateurs actifs
pub fn parse_satnogs(v: &Value) -> Vec<Tx> {
    let mut out = vec![];
    for t in v.as_array().into_iter().flatten() {
        let u = |k: &str| t.get(k).and_then(|x| x.as_u64()).filter(|x| *x > 0);
        let s = |k: &str| t.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string();
        if s("status") != "active" {
            continue;
        }
        let (Some(down), Some(norad)) = (u("downlink_low"), u("norad_cat_id")) else { continue };
        let service = s("service");
        if !service.is_empty() && service != "Amateur" {
            continue;
        }
        let mode = s("mode").to_uppercase();
        let up = u("uplink_low");
        let linear = u("downlink_high").is_some() && u("uplink_high").is_some() && up.is_some();
        let kind = if linear {
            "LINEAR".to_string()
        } else if mode.starts_with("FM") {
            "FM".to_string()
        } else if mode.is_empty() {
            "?".to_string()
        } else {
            mode.clone()
        };
        let desc = s("description");
        out.push(Tx {
            norad,
            desc: if desc.is_empty() { mode } else { desc.clone() },
            down,
            down_hi: u("downlink_high"),
            up,
            up_hi: u("uplink_high"),
            mode: kind,
            invert: t.get("invert").and_then(|x| x.as_bool()).unwrap_or(false),
            tone: ctcss_in(&desc),
        });
    }
    out
}

fn gmst(t: DateTime<Utc>) -> f64 {
    let jd = t.timestamp_millis() as f64 / 86_400_000.0 + 2_440_587.5;
    let d = jd - 2_451_545.0;
    let c = d / 36525.0;
    let g = 280.460_618_37 + 360.985_647_366_29 * d + 0.000_387_933 * c * c - c * c * c / 38_710_000.0;
    g.rem_euclid(360.0).to_radians()
}

/// Position de la station en coordonnées terrestres (km)
pub fn observer_ecef(lat: f64, lon: f64, alt_m: f64) -> [f64; 3] {
    let (la, lo) = (lat.to_radians(), lon.to_radians());
    let e2 = WGS84_F * (2.0 - WGS84_F);
    let n = WGS84_A / (1.0 - e2 * la.sin().powi(2)).sqrt();
    let h = alt_m / 1000.0;
    [
        (n + h) * la.cos() * lo.cos(),
        (n + h) * la.cos() * lo.sin(),
        (n * (1.0 - e2) + h) * la.sin(),
    ]
}

impl Sat {
    pub fn new(name: &str, l1: &str, l2: &str) -> Result<Sat, String> {
        let elements = sgp4::Elements::from_tle(Some(name.to_string()), l1.as_bytes(), l2.as_bytes()).map_err(|e| e.to_string())?;
        let constants = sgp4::Constants::from_elements(&elements).map_err(|e| e.to_string())?;
        Ok(Sat { name: name.to_string(), norad: elements.norad_id, elements, constants })
    }

    /// Date de l'orbite (TLE)
    pub fn epoch(&self) -> DateTime<Utc> {
        self.elements.datetime.and_utc()
    }

    /// Position en coordonnées terrestres (km)
    pub fn ecef(&self, t: DateTime<Utc>) -> Result<[f64; 3], String> {
        let m = self.elements.datetime_to_minutes_since_epoch(&t.naive_utc()).map_err(|e| e.to_string())?;
        let p = self.constants.propagate(m).map_err(|e| e.to_string())?;
        let r = p.position;
        let g = gmst(t);
        let (cg, sg) = (g.cos(), g.sin());
        Ok([cg * r[0] + sg * r[1], -sg * r[0] + cg * r[1], r[2]])
    }

    fn topo(lat: f64, lon: f64, obs: &[f64; 3], p: &[f64; 3]) -> (f64, f64, f64) {
        let d = [p[0] - obs[0], p[1] - obs[1], p[2] - obs[2]];
        let rng = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
        let (la, lo) = (lat.to_radians(), lon.to_radians());
        let e = -lo.sin() * d[0] + lo.cos() * d[1];
        let n = -la.sin() * lo.cos() * d[0] - la.sin() * lo.sin() * d[1] + la.cos() * d[2];
        let u = la.cos() * lo.cos() * d[0] + la.cos() * lo.sin() * d[1] + la.sin() * d[2];
        let az = e.atan2(n).to_degrees().rem_euclid(360.0);
        let el = (u / rng).asin().to_degrees();
        (az, el, rng)
    }

    /// Azimut, élévation, distance et vitesse radiale vus depuis (lat, lon)
    pub fn look(&self, lat: f64, lon: f64, t: DateTime<Utc>) -> Result<Look, String> {
        let obs = observer_ecef(lat, lon, 0.0);
        let p0 = self.ecef(t)?;
        let p1 = self.ecef(t + Duration::seconds(1))?;
        let (az, el, r0) = Self::topo(lat, lon, &obs, &p0);
        let (_, _, r1) = Self::topo(lat, lon, &obs, &p1);
        Ok(Look { az, el, range_km: r0, range_rate: (r1 - r0) * 1000.0 })
    }

    fn el(&self, lat: f64, lon: f64, obs: &[f64; 3], t: DateTime<Utc>) -> Result<(f64, f64), String> {
        let p = self.ecef(t)?;
        let (az, el, _) = Self::topo(lat, lon, obs, &p);
        Ok((az, el))
    }

    #[cfg_attr(not(test), allow(dead_code))]
    /// Point sous le satellite : latitude, longitude (degrés), altitude (km)
    pub fn subpoint(&self, t: DateTime<Utc>) -> Result<(f64, f64, f64), String> {
        let [x, y, z] = self.ecef(t)?;
        let lon = y.atan2(x).to_degrees();
        let r = (x * x + y * y).sqrt();
        let lat = z.atan2(r * (1.0 - WGS84_F).powi(2)).to_degrees();
        Ok((lat, lon, (x * x + y * y + z * z).sqrt() - WGS84_A))
    }

    fn edge(&self, lat: f64, lon: f64, obs: &[f64; 3], mut a: DateTime<Utc>, mut b: DateTime<Utc>, rising: bool) -> DateTime<Utc> {
        for _ in 0..12 {
            let m = a + (b - a) / 2;
            let above = self.el(lat, lon, obs, m).map(|x| x.1 > 0.0).unwrap_or(false);
            if above == rising {
                b = m;
            } else {
                a = m;
            }
        }
        if rising {
            b
        } else {
            a
        }
    }

    /// Passages des `hours` prochaines heures dont l'élévation maximale atteint min_el
    pub fn passes(&self, lat: f64, lon: f64, start: DateTime<Utc>, hours: i64, min_el: f64) -> Vec<Pass> {
        let obs = observer_ecef(lat, lon, 0.0);
        let step = Duration::seconds(30);
        let end = start + Duration::hours(hours);
        let mut out = vec![];
        let Ok((az0, mut prev_el)) = self.el(lat, lon, &obs, start) else { return out };
        let mut cur: Option<Pass> = (prev_el > 0.0).then(|| Pass {
            aos: start,
            los: start,
            tca: start,
            max_el: prev_el,
            az_aos: az0,
            az_los: az0,
            ongoing: true,
        });
        let mut t = start;
        while t < end {
            let t2 = t + step;
            let Ok((_, el)) = self.el(lat, lon, &obs, t2) else { break };
            if prev_el <= 0.0 && el > 0.0 {
                let aos = self.edge(lat, lon, &obs, t, t2, true);
                let az = self.el(lat, lon, &obs, aos).map(|x| x.0).unwrap_or(0.0);
                cur = Some(Pass { aos, los: aos, tca: t2, max_el: el, az_aos: az, az_los: az, ongoing: false });
            }
            if let Some(p) = cur.as_mut() {
                if el > p.max_el {
                    p.max_el = el;
                    p.tca = t2;
                }
                if prev_el > 0.0 && el <= 0.0 {
                    let los = self.edge(lat, lon, &obs, t, t2, false);
                    p.los = los;
                    p.az_los = self.el(lat, lon, &obs, los).map(|x| x.0).unwrap_or(0.0);
                    if p.max_el >= min_el {
                        out.push(p.clone());
                    }
                    cur = None;
                }
            }
            prev_el = el;
            t = t2;
        }
        out
    }
}

/// Fréquence reçue au sol pour une émission du satellite sur f (Hz)
pub fn doppler(f: f64, range_rate: f64) -> f64 {
    f * (1.0 - range_rate / C)
}

/// Fréquence à émettre au sol pour que le satellite reçoive f (Hz)
pub fn uplink(f: f64, range_rate: f64) -> f64 {
    f * (1.0 + range_rate / C)
}

/// Fréquence au satellite correspondant à une fréquence reçue au sol
pub fn at_sat(f_ground: f64, range_rate: f64) -> f64 {
    f_ground / (1.0 - range_rate / C)
}

/// Nom du satellite pour LoTW et l'ADIF (SAT_NAME) : « SO-50 (SAUDISAT 1C) » -> « SO-50 », ISS -> ARISS
pub fn adif_name(name: &str) -> String {
    let n = name.split(" (").next().unwrap_or(name).trim().to_uppercase();
    if n == "ISS" || n.starts_with("ISS ") {
        "ARISS".into()
    } else if n.starts_with("ES'HAIL") || n.starts_with("ESHAIL") || n.starts_with("QO-100") {
        crate::qo100::NAME.into()
    } else {
        n
    }
}

/// Les 50 tonalités CTCSS (ordre des postes Yaesu)
pub const CTCSS: [f64; 50] = [
    67.0, 69.3, 71.9, 74.4, 77.0, 79.7, 82.5, 85.4, 88.5, 91.5, 94.8, 97.4, 100.0, 103.5, 107.2, 110.9, 114.8, 118.8, 123.0, 127.3,
    131.8, 136.5, 141.3, 146.2, 151.4, 156.7, 159.8, 162.2, 165.5, 167.9, 171.3, 173.8, 177.3, 179.9, 183.5, 186.2, 189.9, 192.8,
    196.6, 199.5, 203.5, 206.5, 210.7, 218.1, 225.7, 229.1, 233.6, 241.8, 250.3, 254.1,
];

pub fn ctcss_index(tone: f64) -> usize {
    (0..CTCSS.len())
        .min_by(|a, b| (CTCSS[*a] - tone).abs().total_cmp(&(CTCSS[*b] - tone).abs()))
        .unwrap_or(0)
}

pub fn sat_dir() -> PathBuf {
    let d = crate::settings::data_dir().join("satellites");
    let _ = std::fs::create_dir_all(&d);
    d
}

/// Données chargées : satellites, transpondeurs et message d'état
pub struct Loaded {
    pub sats: Vec<Sat>,
    pub txs: Vec<Tx>,
    pub msg: String,
}

fn cached(name: &str, url: &str, max_age_s: u64, force: bool) -> Result<(String, String), String> {
    let path = sat_dir().join(name);
    let age = std::fs::metadata(&path).ok().and_then(|m| m.modified().ok()).and_then(|t| t.elapsed().ok()).map(|d| d.as_secs());
    let fresh = age.map(|a| a < max_age_s).unwrap_or(false);
    if force || !fresh {
        let agent = ureq::AgentBuilder::new()
            .timeout(std::time::Duration::from_secs(30))
            .user_agent(crate::lookup::AGENT)
            .build();
        match agent.get(url).call().map_err(|e| e.to_string()).and_then(|r| {
            let mut s = String::new();
            std::io::Read::read_to_string(&mut r.into_reader(), &mut s).map_err(|e| e.to_string())?;
            Ok(s)
        }) {
            Ok(txt) => {
                let _ = std::fs::write(&path, &txt);
                return Ok((txt, "actualisé".into()));
            }
            Err(e) => {
                if let Ok(t) = std::fs::read_to_string(&path) {
                    return Ok((t, "hors ligne, copie locale utilisée".into()));
                }
                return Err(e);
            }
        }
    }
    std::fs::read_to_string(&path).map(|t| (t, "copie locale".into())).map_err(|e| e.to_string())
}

/// Charge orbites et transpondeurs dans un fil (résultat sur le canal)
pub fn load(force: bool) -> Receiver<Loaded> {
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let mut msgs = vec![];
        let sats = match cached("amateur.tle", TLE_URL, 86_400, force) {
            Ok((t, how)) => {
                msgs.push(format!("orbites : {how}"));
                parse_tle(&t)
            }
            Err(e) => {
                let _ = tx.send(Loaded { sats: vec![], txs: builtin(), msg: format!("Orbites indisponibles : {e}") });
                return;
            }
        };
        let txs = match cached("transmitters.json", TX_URL, 7 * 86_400, force)
            .and_then(|(t, how)| serde_json::from_str::<Value>(&t).map(|v| (v, how)).map_err(|e| e.to_string()))
        {
            Ok((v, how)) => {
                msgs.push(format!("transpondeurs : {how}"));
                let l = parse_satnogs(&v);
                if l.is_empty() {
                    builtin()
                } else {
                    l
                }
            }
            Err(_) => {
                msgs.push("transpondeurs : liste intégrée (SatNOGS injoignable)".into());
                builtin()
            }
        };
        let _ = tx.send(Loaded { sats, txs, msg: msgs.join(" ; ") });
    });
    rx
}

/// Transpondeurs par satellite
pub fn by_norad(txs: &[Tx]) -> BTreeMap<u64, Vec<Tx>> {
    let mut m: BTreeMap<u64, Vec<Tx>> = BTreeMap::new();
    for t in txs {
        m.entry(t.norad).or_default().push(t.clone());
    }
    m
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    pub const ISS: &str = "ISS (ZARYA)
1 25544U 98067A   20194.88612269 -.00002218  00000-0 -31515-4 0  9992
2 25544  51.6461 221.2784 0001413  89.1723 280.4612 15.49507896236008";

    #[test]
    fn orbite_iss() {
        let sats = parse_tle(ISS);
        assert_eq!(sats.len(), 1);
        let s = &sats[0];
        assert_eq!(s.norad, 25544);
        assert_eq!(adif_name(&s.name), "ARISS");
        let t = Utc.with_ymd_and_hms(2020, 7, 13, 12, 0, 0).unwrap();
        let (lat, _lon, alt) = s.subpoint(t).unwrap();
        assert!(lat.abs() <= 52.0, "latitude {lat}");
        assert!((380.0..450.0).contains(&alt), "altitude {alt}");
        // valeurs de référence : bibliothèque sgp4 de Python (catpilot)
        let l = s.look(43.6, 1.44, t).unwrap();
        assert!((l.az - 243.2718).abs() < 0.05 && (l.el + 38.5616).abs() < 0.05, "{l:?}");
        assert!((l.range_km - 8584.706).abs() < 1.0 && (l.range_rate - 1105.67).abs() < 2.0, "{l:?}");
        let (la, lo, _) = s.subpoint(t).unwrap();
        assert!((la + 12.8351).abs() < 0.05 && (lo + 63.2682).abs() < 0.05);
        let ps = s.passes(43.6, 1.44, t, 24, 0.0);
        assert_eq!(ps.len(), 6);
        assert_eq!(ps[1].aos.format("%H:%M:%S").to_string(), "22:10:19");
        assert!((ps[1].max_el - 68.47).abs() < 0.3, "{}", ps[1].max_el);
        for p in &ps {
            assert!(p.los > p.aos && p.max_el > 0.0 && p.max_el <= 90.0);
            let d = (p.los - p.aos).num_seconds();
            assert!(d < 12 * 60, "durée {d}");
            // au milieu du passage, le satellite est visible ; vitesse radiale bornée
            let l = s.look(43.6, 1.44, p.tca).unwrap();
            assert!(l.el > -0.5 && l.range_rate.abs() < 8000.0);
        }
    }

    #[test]
    fn transpondeurs() {
        let v: Value = serde_json::from_str(
            r#"[{"status":"active","norad_cat_id":27607,"downlink_low":436795000,"uplink_low":145850000,"mode":"FM","description":"Mode V/U FM - tone 67.0Hz","service":"Amateur"},
               {"status":"active","norad_cat_id":44909,"downlink_low":435610000,"downlink_high":435670000,"uplink_low":145935000,"uplink_high":145995000,"mode":"SSB","invert":true,"description":"Mode V/U linear","service":"Amateur"},
               {"status":"inactive","norad_cat_id":1,"downlink_low":1}]"#,
        )
        .unwrap();
        let t = parse_satnogs(&v);
        assert_eq!(t.len(), 2);
        assert_eq!(t[0].tone, Some(67.0));
        assert_eq!(t[0].rig_modes().0, "FM");
        assert!(t[1].linear());
        assert_eq!(t[1].rig_modes(), ("USB".into(), "LSB".into()));
        // transpondeur inversé : haut de la descente = bas de la montée
        assert_eq!(t[1].up_for(435_670_000), Some(145_935_000));
        assert_eq!(t[1].up_for(t[1].center_down()), Some(145_965_000));
        assert_eq!(ctcss_index(67.0), 0);
        assert_eq!(ctcss_index(141.3), 22);
        // Doppler : satellite qui s'approche à 7 km/s sur 437,8 MHz -> environ +10 kHz
        let f = doppler(437_800_000.0, -7000.0);
        assert!((f - 437_800_000.0 - 10_222.0).abs() < 5.0, "{f}");
        assert!((at_sat(f, -7000.0) - 437_800_000.0).abs() < 0.01);
    }
}

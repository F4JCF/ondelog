//! WSPR : codage d'un message type 1 (indicatif, locator 4, puissance), synthèse du signal 4-FSK, fréquences des
//! bandes, et lecture des reports de WSPRnet (base publique wspr.live) pour la carte des signaux reçus.
use std::time::Duration;

/// Vecteur de synchronisation (162 bits) commun à tous les messages WSPR
const SYNC: [u8; 162] = [
    1, 1, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 1, 1, 1, 0, 0, 0, 1, 0, 0, 1, 0, 1, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 1, 0, 1, 0, 0, 0, 0, 0, 0, 1, 0, 1, 1, 0, 0, 1, 1, 0, 1, 0, 0, 0, 1, 1, 0, 1, 0, 0, 0, 0, 1, 1, 0, 1, 0, 1, 0, 1, 0, 1, 0, 0, 1, 0, 0, 1, 0, 1, 1, 0, 0, 0, 1, 1, 0, 1, 0, 1, 0, 0, 0, 1, 0, 0, 0, 0, 0, 1, 0, 0, 1, 0, 0, 1, 1, 1, 0, 1, 1, 0, 0, 1, 1, 0, 1, 0, 0, 0, 1, 1, 1, 0, 0, 0, 0, 0, 1, 0, 1, 0, 0, 1, 1, 0, 0, 0, 0, 0, 0, 0, 1, 1, 0, 1, 0, 1, 1, 0, 0, 0, 1, 1, 0, 0, 0,
];

/// Écart entre tonalités (Hz) et durée d'un symbole (s) : 12 000 / 8 192
pub const TONE_HZ: f64 = 12_000.0 / 8_192.0;
pub const SYMBOL_S: f64 = 8_192.0 / 12_000.0;
/// durée d'une émission (162 symboles, environ 110,6 s)
pub const TX_SECS: f64 = 162.0 * SYMBOL_S;

/// Fréquences « cadran » (USB) des sous-bandes WSPR ; le signal est à cadran + 1 400 à 1 600 Hz
pub const BANDS: [(&str, f64); 12] = [
    ("2200m", 0.136000),
    ("630m", 0.474200),
    ("160m", 1.836600),
    ("80m", 3.568600),
    ("60m", 5.287200),
    ("40m", 7.038600),
    ("30m", 10.138700),
    ("20m", 14.095600),
    ("17m", 18.104600),
    ("15m", 21.094600),
    ("12m", 24.924600),
    ("10m", 28.124600),
];

/// Puissances autorisées par le format (dBm) : finissent par 0, 3 ou 7
pub fn valid_dbm(d: i32) -> bool {
    (0..=60).contains(&d) && matches!(d % 10, 0 | 3 | 7)
}

/// dBm le plus proche d'une puissance en watts
pub fn dbm_of_watts(w: f64) -> i32 {
    let d = 10.0 * (w.max(0.001) * 1000.0).log10();
    let mut best = 0;
    for c in (0..=60).filter(|&c| valid_dbm(c)) {
        if (c as f64 - d).abs() < (best as f64 - d).abs() {
            best = c;
        }
    }
    best
}

pub fn watts_of_dbm(d: i32) -> f64 {
    10f64.powf(d as f64 / 10.0) / 1000.0
}

fn char_code(c: char) -> Option<u32> {
    match c {
        '0'..='9' => Some(c as u32 - '0' as u32),
        'A'..='Z' => Some(c as u32 - 'A' as u32 + 10),
        ' ' => Some(36),
        _ => None,
    }
}

/// Indicatif sur 28 bits : 6 caractères, le 3e est un chiffre (« K1ABC » devient « K1ABC » décalé : « ␣K1ABC »)
fn pack_call(call: &str) -> Result<u32, String> {
    let c: Vec<char> = call.trim().to_uppercase().chars().collect();
    let mut s: Vec<char> = if c.len() >= 2 && c[1].is_ascii_digit() { std::iter::once(' ').chain(c.iter().copied()).collect() } else { c.clone() };
    if s.len() > 6 || s.len() < 3 || !s[2].is_ascii_digit() {
        return Err("indicatif non codable en WSPR (format simple seulement, sans / : 6 caractères, chiffre en 2e ou 3e position)".into());
    }
    while s.len() < 6 {
        s.push(' ');
    }
    let bad = || "indicatif non codable en WSPR".to_string();
    let mut n = char_code(s[0]).ok_or_else(bad)?;
    n = n * 36 + char_code(s[1]).filter(|&v| v < 36).ok_or_else(bad)?;
    n = n * 10 + char_code(s[2]).filter(|&v| v < 10).ok_or_else(bad)?;
    for &ch in &s[3..6] {
        let v = char_code(ch).filter(|&v| v >= 10).ok_or_else(bad)?;
        n = n * 27 + (v - 10);
    }
    Ok(n)
}

/// Locator (4 caractères) et puissance sur 22 bits
fn pack_grid_power(grid: &str, dbm: i32) -> Result<u32, String> {
    let g: Vec<char> = grid.trim().to_uppercase().chars().collect();
    if g.len() < 4 || !('A'..='R').contains(&g[0]) || !('A'..='R').contains(&g[1]) || !g[2].is_ascii_digit() || !g[3].is_ascii_digit() {
        return Err("locator invalide (4 caractères, ex. JN33)".into());
    }
    if !valid_dbm(dbm) {
        return Err("puissance invalide (0 à 60 dBm, finissant par 0, 3 ou 7)".into());
    }
    let (l0, l1) = (g[0] as u32 - 'A' as u32, g[1] as u32 - 'A' as u32);
    let (d2, d3) = (g[2] as u32 - '0' as u32, g[3] as u32 - '0' as u32);
    let m = (179 - 10 * l0 - d2) * 180 + 10 * l1 + d3;
    Ok(m * 128 + dbm as u32 + 64)
}

/// Les 162 symboles (0 à 3) d'un message WSPR type 1
pub fn encode(call: &str, grid: &str, dbm: i32) -> Result<[u8; 162], String> {
    let n = pack_call(call)?;
    let m = pack_grid_power(grid, dbm)?;
    // 50 bits utiles + 31 bits à zéro pour vider le codeur
    let mut data = [0u8; 11];
    data[0] = (n >> 20) as u8;
    data[1] = (n >> 12) as u8;
    data[2] = (n >> 4) as u8;
    data[3] = (((n & 0x0f) << 4) | ((m >> 18) & 0x0f)) as u8;
    data[4] = (m >> 10) as u8;
    data[5] = (m >> 2) as u8;
    data[6] = ((m & 0x03) << 6) as u8;
    // code convolutif K=32, taux 1/2
    let (p1, p2) = (0xf2d0_5351u32, 0xe461_3c47u32);
    let mut reg = 0u32;
    let mut sym = [0u8; 162];
    let mut k = 0;
    for i in 0..81 {
        let bit = (data[i / 8] >> (7 - i % 8)) & 1;
        reg = (reg << 1) | bit as u32;
        sym[k] = ((reg & p1).count_ones() & 1) as u8;
        sym[k + 1] = ((reg & p2).count_ones() & 1) as u8;
        k += 2;
    }
    // entrelacement par inversion des bits de l'indice
    let mut out = [0u8; 162];
    let mut p = 0;
    for i in 0u32..256 {
        let j = (i as u8).reverse_bits() as usize;
        if j < 162 {
            out[j] = sym[p];
            p += 1;
            if p == 162 {
                break;
            }
        }
    }
    for i in 0..162 {
        out[i] = SYNC[i] + 2 * out[i];
    }
    Ok(out)
}

/// Signal audio (phase continue, fondus de 10 ms) à la cadence donnée, tonalité 0 à `f0` Hz
pub fn synth(symbols: &[u8; 162], rate: u32, f0: f64) -> Vec<f32> {
    let sps = SYMBOL_S * rate as f64;
    let n = (162.0 * sps) as usize;
    let mut out = Vec::with_capacity(n);
    let mut ph = 0.0f64;
    let ramp = (rate as f64 * 0.01) as usize;
    for i in 0..n {
        let s = ((i as f64 / sps) as usize).min(161);
        let f = f0 + symbols[s] as f64 * TONE_HZ;
        ph += 2.0 * std::f64::consts::PI * f / rate as f64;
        if ph > 2.0 * std::f64::consts::PI {
            ph -= 2.0 * std::f64::consts::PI;
        }
        let env = if i < ramp { i as f64 / ramp as f64 } else if n - i < ramp { (n - i) as f64 / ramp as f64 } else { 1.0 };
        out.push((ph.sin() * env) as f32);
    }
    out
}

/// Prochain début de créneau pair (secondes Unix), au moins `margin` s après `now`
pub fn next_slot(now: f64, margin: f64) -> f64 {
    let s = ((now + margin) / 120.0).ceil() * 120.0;
    s
}

/// Un report de WSPRnet : une station a entendu un signal
#[derive(Clone, Debug, Default)]
pub struct Spot {
    /// « AAAA-MM-JJ HH:MM:SS » UTC
    pub time: String,
    pub band: String,
    pub tx: String,
    pub tx_loc: String,
    pub rx: String,
    pub rx_loc: String,
    pub km: f64,
    pub snr: i32,
    pub freq_mhz: f64,
    pub dbm: i32,
    pub drift: i32,
}

/// Code de bande de wspr.live (MHz entiers) -> nom de bande
fn band_name(code: i64) -> String {
    match code {
        -1 => "2200m".into(),
        0 => "630m".into(),
        1 => "160m".into(),
        3 => "80m".into(),
        5 => "60m".into(),
        7 => "40m".into(),
        10 => "30m".into(),
        14 => "20m".into(),
        18 => "17m".into(),
        21 => "15m".into(),
        24 => "12m".into(),
        28 => "10m".into(),
        50 => "6m".into(),
        144 => "2m".into(),
        c => format!("{c} MHz"),
    }
}

/// Reports des dernières `hours` heures où `call` est l'émetteur (`as_tx`) ou le récepteur
pub fn fetch(call: &str, as_tx: bool, hours: u32) -> Result<Vec<Spot>, String> {
    let call: String = call.trim().to_uppercase().chars().filter(|c| c.is_ascii_alphanumeric() || *c == '/').collect();
    if call.is_empty() {
        return Err("indicatif vide".into());
    }
    let col = if as_tx { "tx_sign" } else { "rx_sign" };
    let q = format!(
        "SELECT toString(time) AS t, band, tx_sign, tx_loc, rx_sign, rx_loc, distance, snr, frequency, power, drift FROM wspr.rx WHERE {col} = '{call}' AND time > now() - INTERVAL {} HOUR ORDER BY time DESC LIMIT 2000 FORMAT JSON",
        hours.clamp(1, 24 * 7)
    );
    let base = std::env::var("ONDELOG_WSPRLIVE_URL").unwrap_or_else(|_| "https://db1.wspr.live/".into());
    let r = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(30))
        .user_agent(crate::lookup::AGENT)
        .build()
        .get(&base)
        .query("query", &q)
        .call()
        .map_err(|e| format!("wspr.live injoignable : {e}"))?;
    let j: serde_json::Value = serde_json::from_str(&r.into_string().unwrap_or_default()).map_err(|e| format!("réponse de wspr.live illisible : {e}"))?;
    Ok(parse(&j))
}

pub fn parse(j: &serde_json::Value) -> Vec<Spot> {
    let num = |v: &serde_json::Value| v.as_f64().or_else(|| v.as_str().and_then(|s| s.parse().ok())).unwrap_or(0.0);
    let s = |v: &serde_json::Value| v.as_str().unwrap_or("").to_string();
    j["data"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|r| Spot {
                    time: s(&r["t"]),
                    band: band_name(num(&r["band"]) as i64),
                    tx: s(&r["tx_sign"]),
                    tx_loc: s(&r["tx_loc"]),
                    rx: s(&r["rx_sign"]),
                    rx_loc: s(&r["rx_loc"]),
                    km: num(&r["distance"]),
                    snr: num(&r["snr"]) as i32,
                    freq_mhz: num(&r["frequency"]) / 1e6,
                    dbm: num(&r["power"]) as i32,
                    drift: num(&r["drift"]) as i32,
                })
                .collect()
        })
        .unwrap_or_default()
}

// ---------------------------------------------------------------------------------------------
// Réception : décodage d'un créneau (décodeur de la bibliothèque yodel) et envoi des réceptions à WSPRnet

/// Une station décodée
#[derive(Clone, Debug, PartialEq)]
pub struct Heard {
    /// début du créneau (s Unix)
    pub slot: i64,
    pub call: String,
    pub grid: String,
    pub dbm: i32,
    pub snr: i32,
    pub dt: f32,
    /// fréquence audio du centre du signal (Hz)
    pub audio_hz: f64,
}

/// Nombre d'échantillons (12 kHz) nécessaires : une émission entière
pub const RX_MIN_SAMPLES: usize = 1_327_104;

/// Décode un enregistrement de 12 kHz commençant au début du créneau ; deux passes (1 400-1 500 et 1 500-1 600 Hz)
pub fn decode_capture(slot: i64, samples: &[f32]) -> Vec<Heard> {
    use yodel::wspr::{WsprDecoder, WsprDecoderConfig};
    if samples.len() < RX_MIN_SAMPLES {
        return vec![];
    }
    // niveau normalisé : crête vers 30 % de la pleine échelle
    let peak = samples.iter().fold(0.0f32, |m, &s| m.max(s.abs())).max(1e-6);
    let g = 10_000.0 / peak;
    let pcm: Vec<i16> = samples.iter().map(|&s| (s * g).clamp(-32_767.0, 32_767.0) as i16).collect();
    let mut out: Vec<Heard> = vec![];
    for (c, w) in [(1450u32, 55u32), (1550, 55)] {
        let Ok(cfg) = WsprDecoderConfig::new(c, w).and_then(|x| x.max_candidates(16)) else { continue };
        let Ok(list) = WsprDecoder::new(cfg).decode(&pcm) else { continue };
        for d in list {
            let call: String = d.message.callsign().iter().map(|&b| b as char).collect::<String>().trim().to_string();
            let h = Heard {
                slot,
                call,
                grid: d.message.grid().as_str().to_string(),
                dbm: d.message.power_dbm() as i32,
                snr: d.snr_db.round() as i32,
                dt: d.dt_seconds - 1.0,
                audio_hz: d.freq_hz as f64 + 1.5 * TONE_HZ,
            };
            if !h.call.is_empty() && !out.iter().any(|o| o.call == h.call) {
                out.push(h);
            }
        }
    }
    out.sort_by(|a, b| b.snr.cmp(&a.snr));
    out
}

/// Envoie des réceptions à WSPRnet (même requête que WSJT-X) ; renvoie le nombre accepté
pub fn upload(rcall: &str, rgrid: &str, dial_mhz: f64, list: &[Heard]) -> Result<usize, String> {
    let base = std::env::var("ONDELOG_WSPRNET_URL").unwrap_or_else(|_| "http://wsprnet.org/post".into());
    let agent = ureq::AgentBuilder::new().timeout(Duration::from_secs(20)).build();
    let mut n = 0;
    for h in list {
        let t = chrono::DateTime::from_timestamp(h.slot, 0).unwrap_or_default();
        let tqrg = format!("{:.6}", dial_mhz + h.audio_hz / 1e6);
        let r = agent
            .get(&base)
            .query("function", "wspr")
            .query("rcall", rcall)
            .query("rgrid", rgrid)
            .query("rqrg", &format!("{dial_mhz:.6}"))
            .query("date", &t.format("%y%m%d").to_string())
            .query("time", &t.format("%H%M").to_string())
            .query("sig", &h.snr.to_string())
            .query("dt", &format!("{:.1}", h.dt))
            .query("drift", "0")
            .query("tqrg", &tqrg)
            .query("tcall", &h.call)
            .query("tgrid", &h.grid)
            .query("dbm", &h.dbm.to_string())
            .query("version", &format!("OndeLog {}", env!("CARGO_PKG_VERSION")))
            .query("mode", "2")
            .call()
            .map_err(|e| format!("WSPRnet : {e}"))?;
        let body = r.into_string().unwrap_or_default();
        if body.contains("added") {
            n += 1;
        } else {
            return Err(format!("WSPRnet a refusé : {}", body.chars().take(120).collect::<String>()));
        }
    }
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codage_comme_wsjtx() {
        // vecteurs de référence (wsprcode de WSJT-X)
        let k1a: [u8; 162] = [
            3, 3, 0, 0, 2, 2, 0, 0, 1, 2, 0, 0, 1, 1, 1, 0, 2, 0, 3, 0, 0, 3, 0, 1, 1, 3, 3, 0, 0, 0, 0, 2, 0, 2, 1, 0, 0, 3, 2, 1, 2, 0, 2, 0, 0, 0, 3, 0, 1, 3, 0, 2, 3, 1, 2, 3, 0, 2, 0, 3, 3, 0, 1, 2, 2, 0, 0, 1, 3, 2, 1, 0, 3, 2, 3, 2, 1, 0, 0, 3, 2, 2, 1, 2, 1, 1, 0, 0, 0, 1, 1, 0, 3, 2, 3, 2, 2, 2, 3, 0, 2, 2, 0, 0, 1, 2, 2, 1, 2, 0, 1, 3, 1, 2, 3, 3, 0, 0, 1, 1, 2, 3, 2, 2, 0, 3, 1, 3, 2, 2, 0, 2, 0, 3, 0, 3, 2, 0, 1, 1, 2, 2, 0, 0, 2, 2, 2, 1, 3, 2, 3, 2, 3, 1, 2, 0, 0, 3, 1, 2, 2, 2,
        ];
        assert_eq!(encode("K1A", "FN34", 33).unwrap(), k1a);
        let ka1bcd: [u8; 162] = [
            3, 3, 2, 2, 0, 2, 0, 2, 3, 2, 0, 2, 1, 1, 1, 0, 0, 2, 1, 0, 2, 3, 2, 1, 1, 1, 1, 0, 0, 2, 0, 2, 2, 0, 3, 2, 2, 3, 2, 3, 2, 2, 2, 0, 2, 0, 3, 0, 3, 1, 0, 2, 3, 1, 0, 3, 2, 2, 0, 1, 3, 2, 1, 2, 0, 2, 0, 3, 3, 0, 3, 2, 1, 2, 1, 0, 3, 0, 2, 3, 0, 0, 3, 0, 3, 3, 2, 0, 2, 1, 1, 0, 3, 0, 3, 2, 2, 0, 3, 2, 0, 0, 2, 0, 3, 2, 0, 1, 2, 2, 1, 3, 1, 2, 1, 3, 2, 0, 1, 1, 2, 3, 0, 0, 2, 1, 3, 3, 2, 0, 2, 2, 2, 3, 0, 1, 2, 2, 1, 1, 0, 2, 0, 0, 0, 0, 2, 3, 1, 2, 1, 2, 3, 3, 2, 2, 2, 3, 1, 2, 0, 2,
        ];
        assert_eq!(encode("KA1BCD", "AA00", 33).unwrap(), ka1bcd);
        assert!(encode("F4JCF", "JN33", 37).is_ok());
        assert!(encode("EA8/F4JCF", "JN33", 37).is_err());
        assert!(encode("F4JCF", "JN33", 36).is_err());
    }

    #[test]
    fn puissances_et_signal() {
        assert_eq!(dbm_of_watts(5.0), 37);
        assert_eq!(dbm_of_watts(1.0), 30);
        assert_eq!(dbm_of_watts(0.2), 23);
        assert!((watts_of_dbm(37) - 5.0).abs() < 0.02);
        let s = encode("F4JCF", "JN33", 37).unwrap();
        let x = synth(&s, 48_000, 1500.0);
        assert!((x.len() as f64 / 48_000.0 - TX_SECS).abs() < 0.01);
        assert_eq!(next_slot(1_000_000_000.0, 0.0) % 120.0, 0.0);
        assert!(next_slot(119.5, 1.0) == 240.0);
    }

    #[test]
    fn reponse_wspr_live() {
        let j: serde_json::Value = serde_json::from_str(r#"{"data":[{"t":"2026-12-19 22:40:00","band":14,"tx_sign":"F4JCF","tx_loc":"JN33","rx_sign":"K1ABC","rx_loc":"FN42","distance":6123,"snr":-21,"frequency":14097050,"power":37,"drift":0}]}"#).unwrap();
        let v = parse(&j);
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].band, "20m");
        assert_eq!(v[0].snr, -21);
        assert!((v[0].freq_mhz - 14.09705).abs() < 1e-9);
    }

    #[test]
    fn reception() {
        // notre propre signal, à -15 dB environ dans 2 500 Hz, commencé 1 s après le début du créneau
        let sym = encode("F4JCF", "JN33", 37).unwrap();
        let sig = synth(&sym, 12_000, 1500.0 - 1.5 * TONE_HZ);
        let mut x = vec![0.0f32; 12_000];
        x.extend(sig.iter().map(|s| s * 0.05));
        x.resize(12_000 * 115, 0.0);
        let mut r: u64 = 7;
        for s in x.iter_mut() {
            // bruit uniforme
            r = r.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            *s += ((r >> 33) as f32 / (1u64 << 31) as f32 - 0.5) * 0.6;
        }
        let d = decode_capture(1_700_000_000, &x);
        assert_eq!(d.len(), 1, "{d:?}");
        assert_eq!((d[0].call.as_str(), d[0].grid.as_str(), d[0].dbm), ("F4JCF", "JN33", 37));
        assert!(d[0].dt.abs() < 0.5 && (d[0].audio_hz - 1500.0).abs() < 2.0, "{:?}", d[0]);
    }

    /// Fichier audio d'essai (s16, 48 kHz, 120 s) : cargo test --release wspr_fichier -- --ignored
    #[test]
    #[ignore]
    fn wspr_fichier() {
        let mut x = vec![0.0f32; 48_000 * 120];
        for (c, g, p, f, a) in [("F4ABC", "JN18", 37, 1480.0, 0.08f32), ("G4XYZ", "IO91", 30, 1530.0, 0.03)] {
            let w = synth(&encode(c, g, p).unwrap(), 48_000, f - 1.5 * TONE_HZ);
            for (i, v) in w.iter().enumerate() {
                if let Some(o) = x.get_mut(48_000 + i) {
                    *o += v * a;
                }
            }
        }
        let mut r: u64 = 3;
        let b: Vec<u8> = x
            .iter()
            .flat_map(|s| {
                r = r.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                let n = ((r >> 33) as f32 / (1u64 << 31) as f32 - 0.5) * 0.3;
                (((s + n) * 20_000.0) as i16).to_le_bytes()
            })
            .collect();
        std::fs::write(std::env::var("ONDELOG_WSPR_RAW").unwrap_or("/tmp/sim/wspr.raw".into()), b).unwrap();
    }
}

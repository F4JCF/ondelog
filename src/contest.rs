//! Concours (contest) : réglages de l'opération, numéros de série, doublons et export Cabrillo 3.0.
use crate::db::{Operation, Qso};
use serde::{Deserialize, Serialize};

/// Clé du « programme » d'une opération de concours
pub const KEY: &str = "CONTEST";

/// Réglages d'un concours, gardés dans l'opération (synchronisés entre les PC)
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Contest {
    /// l'échange envoyé contient un numéro de série (001, 002…)
    pub serial: bool,
    /// échange fixe envoyé (département, zone, puissance…), après le numéro s'il y en a un
    pub exch: String,
    pub cat_operator: String,
    pub cat_assisted: String,
    pub cat_band: String,
    pub cat_mode: String,
    pub cat_power: String,
    pub cat_transmitter: String,
    /// indicatifs des opérateurs (multi-opérateur), séparés par des espaces ou des virgules
    pub operators: String,
    pub club: String,
    pub name: String,
    pub address: String,
    pub email: String,
}

impl Default for Contest {
    fn default() -> Self {
        Contest {
            serial: true,
            exch: String::new(),
            cat_operator: "SINGLE-OP".into(),
            cat_assisted: "NON-ASSISTED".into(),
            cat_band: "ALL".into(),
            cat_mode: "SSB".into(),
            cat_power: "HIGH".into(),
            cat_transmitter: "ONE".into(),
            operators: String::new(),
            club: String::new(),
            name: String::new(),
            address: String::new(),
            email: String::new(),
        }
    }
}

/// Concours courants : (identifiant Cabrillo, nom, numéro de série ?, échange conseillé)
pub const PRESETS: &[(&str, &str, bool, &str)] = &[
    ("REF-SSB", "Coupe du REF BLU (France)", false, "département, ex. 06"),
    ("REF-CW", "Coupe du REF CW (France)", false, "département, ex. 06"),
    ("CQ-WW-SSB", "CQ World Wide DX BLU", false, "zone CQ, ex. 14"),
    ("CQ-WW-CW", "CQ World Wide DX CW", false, "zone CQ, ex. 14"),
    ("CQ-WW-RTTY", "CQ World Wide DX RTTY", false, "zone CQ, ex. 14"),
    ("CQ-WPX-SSB", "CQ WPX BLU", true, ""),
    ("CQ-WPX-CW", "CQ WPX CW", true, ""),
    ("CQ-WPX-RTTY", "CQ WPX RTTY", true, ""),
    ("CQ-160-CW", "CQ 160 m CW", false, "pays, ex. F"),
    ("CQ-160-SSB", "CQ 160 m BLU", false, "pays, ex. F"),
    ("IARU-HF", "IARU HF Championship", false, "zone ITU, ex. 27"),
    ("ARRL-DX-SSB", "ARRL International DX BLU", false, "puissance, ex. 100"),
    ("ARRL-DX-CW", "ARRL International DX CW", false, "puissance, ex. 100"),
    ("DARC-WAEDC-CW", "WAE DX Contest CW", true, ""),
    ("DARC-WAEDC-SSB", "WAE DX Contest BLU", true, ""),
    ("EU-HF", "EU HF Championship", false, "année de licence, ex. 98"),
    ("UBA-DX-SSB", "UBA DX Contest BLU", true, ""),
    ("UBA-DX-CW", "UBA DX Contest CW", true, ""),
    ("HELVETIA", "Helvetia Contest", true, ""),
    ("IARU-VHF", "IARU Région 1 VHF/UHF", true, "locator, ex. JN18EU"),
];

pub const CAT_OPERATOR: &[(&str, &str)] = &[("SINGLE-OP", "Mono-opérateur"), ("MULTI-OP", "Multi-opérateur"), ("CHECKLOG", "Log de contrôle")];
pub const CAT_TRANSMITTER: &[(&str, &str)] = &[
    ("ONE", "Un émetteur (mono ou multi-mono)"),
    ("TWO", "Deux émetteurs (multi-deux)"),
    ("LIMITED", "Limité"),
    ("UNLIMITED", "Illimité (multi-multi)"),
    ("SWL", "Écouteur (SWL)"),
];
pub const CAT_ASSISTED: &[(&str, &str)] = &[("NON-ASSISTED", "Non assisté"), ("ASSISTED", "Assisté (cluster, skimmer)")];
pub const CAT_POWER: &[(&str, &str)] = &[("HIGH", "Forte (plus de 100 W)"), ("LOW", "Faible (100 W au plus)"), ("QRP", "QRP (5 W au plus)")];
pub const CAT_MODE: &[&str] = &["SSB", "CW", "RTTY", "DIGI", "FM", "MIXED"];
pub const CAT_BAND: &[&str] = &["ALL", "160M", "80M", "40M", "20M", "15M", "10M", "6M", "4M", "2M", "222", "432", "902", "1.2G", "2.3G", "VHF-3-BAND", "VHF-FM-ONLY"];

pub fn is_contest(o: &Operation) -> bool {
    o.program == KEY
}

fn ex<'a>(q: &'a Qso, k: &str) -> &'a str {
    q.extra.get(k).map(|s| s.as_str()).unwrap_or("")
}

/// QSO de l'opération (non supprimés)
pub fn op_qsos<'a>(qsos: &'a [Qso], op: &str) -> impl Iterator<Item = &'a Qso> + 'a {
    let op = op.to_string();
    qsos.iter().filter(move |q| !q.deleted && ex(q, "APP_ONDELOG_OP") == op)
}

/// Prochain numéro de série : le plus grand envoyé dans l'opération + 1 (tous PC confondus)
pub fn next_serial(qsos: &[Qso], op: &str) -> u32 {
    op_qsos(qsos, op).filter_map(|q| ex(q, "STX").trim().parse::<u32>().ok()).max().unwrap_or(0) + 1
}

/// Famille de mode pour les doublons et le Cabrillo : PH, CW, RY, DG, FM
pub fn mode_class(mode: &str) -> &'static str {
    match mode.to_uppercase().as_str() {
        "CW" => "CW",
        "SSB" | "USB" | "LSB" | "AM" | "C4FM" | "DIGITALVOICE" => "PH",
        "FM" => "FM",
        "RTTY" => "RY",
        _ => "DG",
    }
}

/// Doublon : même indicatif, même bande, même famille de mode dans l'opération (hors le QSO en cours de modification)
pub fn dupe<'a>(qsos: &'a [Qso], op: &str, call: &str, band: &str, mode: &str, except: &str) -> Option<&'a Qso> {
    let call = call.trim().to_uppercase();
    if call.len() < 3 {
        return None;
    }
    op_qsos(qsos, op).find(|q| q.uuid != except && q.call == call && q.band.eq_ignore_ascii_case(band) && mode_class(&q.mode) == mode_class(mode))
}

fn num_str(v: &str) -> String {
    let t = v.trim_start_matches('0');
    if t.is_empty() { "0".into() } else { t.to_string() }
}

/// Range l'échange envoyé / reçu dans les champs ADIF : numéro seul -> STX/SRX, sinon STX_STRING/SRX_STRING
pub fn put_exchange(q: &mut Qso, sent: &str, rcvd: &str) {
    for k in ["STX", "STX_STRING", "SRX", "SRX_STRING"] {
        q.extra.remove(k);
    }
    let mut put = |num: &str, txt: &str, v: &str| {
        let v = v.trim().to_uppercase();
        if v.is_empty() {
            return;
        }
        match v.split_once(' ') {
            Some((a, b)) if a.chars().all(|c| c.is_ascii_digit()) => {
                q.extra.insert(num.into(), num_str(a));
                q.extra.insert(txt.into(), b.trim().to_string());
            }
            _ if v.chars().all(|c| c.is_ascii_digit()) && v.len() <= 5 => {
                q.extra.insert(num.into(), num_str(&v));
            }
            _ => {
                q.extra.insert(txt.into(), v);
            }
        }
    };
    put("STX", "STX_STRING", sent);
    put("SRX", "SRX_STRING", rcvd);
}

/// Échange tel qu'il a été passé, reconstitué depuis les champs ADIF (« 001 », « 06 », « 012 06 »)
pub fn exchange(q: &Qso, sent: bool) -> String {
    let (n, t) = if sent { ("STX", "STX_STRING") } else { ("SRX", "SRX_STRING") };
    let num = ex(q, n).trim();
    let txt = ex(q, t).trim();
    let num = if num.is_empty() { String::new() } else { format!("{:03}", num.parse::<u32>().unwrap_or(0)) };
    [num.as_str(), txt].iter().filter(|s| !s.is_empty()).cloned().collect::<Vec<_>>().join(" ")
}

/// Champ fréquence du Cabrillo : kHz en HF, désignation de bande au-dessus de 30 MHz
fn cab_freq(q: &Qso) -> String {
    let f = q.freq;
    if f > 0.0 && f < 30.0 {
        return format!("{:.0}", f * 1000.0);
    }
    let b = q.band.to_lowercase();
    let by_band = match b.as_str() {
        "6m" => "50",
        "4m" => "70",
        "2m" => "144",
        "1.25m" => "222",
        "70cm" => "432",
        "33cm" => "902",
        "23cm" => "1.2G",
        "13cm" => "2.3G",
        "9cm" => "3.4G",
        "6cm" => "5.7G",
        "3cm" => "10G",
        _ => "",
    };
    if !by_band.is_empty() {
        return by_band.into();
    }
    format!("{:.0}", f * 1000.0)
}

/// Fichier Cabrillo 3.0 de l'opération
pub fn cabrillo(op: &Operation, c: &Contest, qsos: &[Qso], mycall: &str, grid: &str, version: &str) -> String {
    let mut list: Vec<&Qso> = op_qsos(qsos, &op.uuid).collect();
    list.sort_by(|a, b| a.start.cmp(&b.start));
    let mut ops: Vec<String> = c
        .operators
        .split([' ', ','])
        .map(|s| s.trim().to_uppercase())
        .filter(|s| !s.is_empty())
        .collect();
    for q in &list {
        let o = ex(q, "OPERATOR").trim().to_uppercase();
        if !o.is_empty() && !ops.contains(&o) {
            ops.push(o);
        }
    }
    if ops.is_empty() && !op.operator.trim().is_empty() {
        ops.push(op.operator.trim().to_uppercase());
    }
    let mut s = String::new();
    let mut h = |k: &str, v: &str| {
        if !v.trim().is_empty() {
            s.push_str(&format!("{k}: {}\r\n", v.trim()));
        }
    };
    h("START-OF-LOG", "3.0");
    h("CONTEST", &op.refs.trim().to_uppercase());
    h("CALLSIGN", mycall);
    h("CATEGORY-OPERATOR", &c.cat_operator);
    h("CATEGORY-ASSISTED", &c.cat_assisted);
    h("CATEGORY-BAND", &c.cat_band);
    h("CATEGORY-MODE", &c.cat_mode);
    h("CATEGORY-POWER", &c.cat_power);
    h("CATEGORY-TRANSMITTER", &c.cat_transmitter);
    h("GRID-LOCATOR", grid);
    h("OPERATORS", &ops.join(" "));
    h("CLUB", &c.club);
    h("NAME", &c.name);
    for l in c.address.lines() {
        h("ADDRESS", l);
    }
    h("EMAIL", &c.email);
    h("CREATED-BY", &format!("OndeLog {version}"));
    let two = c.cat_transmitter == "TWO";
    for q in list {
        let (d, t) = q.start.split_once(' ').unwrap_or((&q.start, ""));
        let rs = if q.rst_sent.trim().is_empty() { crate::bands::default_rst(&q.mode).to_string() } else { q.rst_sent.trim().to_string() };
        let rr = if q.rst_rcvd.trim().is_empty() { crate::bands::default_rst(&q.mode).to_string() } else { q.rst_rcvd.trim().to_string() };
        let my = if q.station_callsign.trim().is_empty() { mycall } else { q.station_callsign.trim() };
        let mut line = format!(
            "QSO: {:>5} {} {} {} {:<13} {:>3} {:<6} {:<13} {:>3} {:<6}",
            cab_freq(q),
            mode_class(&q.mode),
            d,
            t.replace(':', "").get(..4).unwrap_or("0000"),
            my,
            rs,
            exchange(q, true),
            q.call,
            rr,
            exchange(q, false)
        );
        if two {
            let tx = ex(q, "APP_ONDELOG_TX");
            line.push_str(&format!(" {}", if tx.is_empty() { "0" } else { tx }));
        }
        s.push_str(line.trim_end());
        s.push_str("\r\n");
    }
    s.push_str("END-OF-LOG:\r\n");
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn q(call: &str, start: &str, band: &str, mode: &str, stx: &str, srx: &str) -> Qso {
        let mut x = Qso { uuid: call.to_string() + start, call: call.into(), start: start.into(), band: band.into(), mode: mode.into(), rst_sent: "59".into(), rst_rcvd: "59".into(), freq: 14.2, ..Default::default() };
        x.extra.insert("APP_ONDELOG_OP".into(), "op".into());
        put_exchange(&mut x, stx, srx);
        x
    }

    #[test]
    fn serie_doublons_cabrillo() {
        let mut list = vec![q("DL1ABC", "2026-12-13 10:00:00", "20m", "SSB", "001", "015"), q("EA3XYZ", "2026-12-13 10:02:00", "20m", "SSB", "002", "123 06")];
        list[1].extra.insert("OPERATOR".into(), "F4ABC".into());
        assert_eq!(list[0].extra.get("STX").unwrap(), "1");
        assert_eq!(list[1].extra.get("SRX").unwrap(), "123");
        assert_eq!(list[1].extra.get("SRX_STRING").unwrap(), "06");
        assert_eq!(exchange(&list[1], false), "123 06");
        assert_eq!(next_serial(&list, "op"), 3);
        assert!(dupe(&list, "op", "dl1abc", "20m", "USB", "").is_some());
        assert!(dupe(&list, "op", "DL1ABC", "40m", "SSB", "").is_none());
        assert!(dupe(&list, "op", "DL1ABC", "20m", "CW", "").is_none());
        let op = Operation { uuid: "op".into(), program: KEY.into(), refs: "cq-wpx-ssb".into(), ..Default::default() };
        let c = Contest { cat_operator: "MULTI-OP".into(), operators: "F4JCF".into(), ..Default::default() };
        let t = cabrillo(&op, &c, &list, "F4JCF", "JN33MO", "0.17.0");
        assert!(t.starts_with("START-OF-LOG: 3.0\r\nCONTEST: CQ-WPX-SSB\r\nCALLSIGN: F4JCF\r\n"));
        assert!(t.contains("OPERATORS: F4JCF F4ABC\r\n"));
        assert!(t.contains("QSO: 14200 PH 2026-12-13 1000 F4JCF          59 001    DL1ABC         59 015\r\n"), "{t}");
        assert!(t.contains("EA3XYZ         59 123 06\r\n"));
        assert!(t.ends_with("END-OF-LOG:\r\n"));
    }
}

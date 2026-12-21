use crate::db::Qso;
use std::collections::BTreeMap;

/// Analyse un fichier ADIF (.adi) et retourne la liste des enregistrements (champ en majuscules -> valeur)
pub fn parse(text: &str) -> Vec<BTreeMap<String, String>> {
    let b = text.as_bytes();
    let mut i = 0;
    let mut out = Vec::new();
    let mut rec = BTreeMap::new();
    // Ignore l'en-tête s'il existe (le fichier ne commence pas par '<')
    let starts_with_tag = text.trim_start().starts_with('<');
    if !starts_with_tag {
        if let Some(p) = text.to_ascii_uppercase().find("<EOH>") {
            i = p + 5;
        } else {
            return out;
        }
    }
    while i < b.len() {
        let Some(lt) = b[i..].iter().position(|&c| c == b'<') else {
            break;
        };
        let start = i + lt + 1;
        let Some(gt) = b[start..].iter().position(|&c| c == b'>') else {
            break;
        };
        let tag = String::from_utf8_lossy(&b[start..start + gt]).to_string();
        i = start + gt + 1;
        let mut parts = tag.split(':');
        let name = parts.next().unwrap_or("").trim().to_ascii_uppercase();
        match name.as_str() {
            "EOH" => {
                rec.clear();
                continue;
            }
            "EOR" => {
                if !rec.is_empty() {
                    out.push(std::mem::take(&mut rec));
                }
                continue;
            }
            _ => {}
        }
        let len: usize = parts
            .next()
            .and_then(|l| l.trim().parse().ok())
            .unwrap_or(0);
        // une longueur absurde dans le fichier ne doit pas faire déborder le calcul
        let mut end = i.saturating_add(len).min(b.len());
        // ne pas couper un caractère UTF-8 en deux
        while end < b.len() && !text.is_char_boundary(end) {
            end += 1;
        }
        let val = String::from_utf8_lossy(&b[i..end]).trim().to_string();
        i = end;
        if !name.is_empty() && !val.is_empty() {
            rec.insert(name, val);
        }
    }
    out
}

fn take(m: &mut BTreeMap<String, String>, k: &str) -> String {
    m.remove(k).unwrap_or_default()
}

pub fn record_to_qso(mut m: BTreeMap<String, String>) -> Option<Qso> {
    let call = take(&mut m, "CALL").to_uppercase();
    let date = take(&mut m, "QSO_DATE");
    if call.is_empty() || date.len() != 8 || !date.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let mut time: String = take(&mut m, "TIME_ON").chars().filter(|c| c.is_ascii_digit()).take(6).collect();
    while time.len() < 6 {
        time.push('0');
    }
    let start = format!(
        "{}-{}-{} {}:{}:{}",
        &date[0..4],
        &date[4..6],
        &date[6..8],
        &time[0..2],
        &time[2..4],
        &time[4..6]
    );
    let freq: f64 = take(&mut m, "FREQ").parse().unwrap_or(0.0);
    let mut band = take(&mut m, "BAND").to_lowercase();
    if band.is_empty() {
        band = crate::bands::band_for(freq).unwrap_or("").to_string();
    }
    let mut mode = take(&mut m, "MODE").to_uppercase();
    // conserve le sous-mode (ex. FT4 est MFSK/FT4 en ADIF 3)
    if let Some(sub) = m.get("SUBMODE") {
        if (mode == "MFSK" && (sub == "FT4" || sub == "JS8"))
            || (mode == "DYNAMIC" && sub.to_ascii_uppercase().starts_with("VARA"))
            || (mode == "DIGITALVOICE" && sub.eq_ignore_ascii_case("C4FM"))
        {
            mode = sub.to_uppercase();
            m.remove("SUBMODE");
        }
    }
    let uuid = m.remove("APP_ONDELOG_UUID").unwrap_or_default();
    Some(Qso {
        uuid,
        call,
        start,
        freq,
        band,
        mode,
        rst_sent: take(&mut m, "RST_SENT"),
        rst_rcvd: take(&mut m, "RST_RCVD"),
        name: take(&mut m, "NAME"),
        qth: take(&mut m, "QTH"),
        gridsquare: take(&mut m, "GRIDSQUARE").to_uppercase(),
        comment: take(&mut m, "COMMENT"),
        station_callsign: take(&mut m, "STATION_CALLSIGN").to_uppercase(),
        my_gridsquare: take(&mut m, "MY_GRIDSQUARE").to_uppercase(),
        tx_pwr: take(&mut m, "TX_PWR"),
        extra: m,
        ..Default::default()
    })
}

fn field(out: &mut String, name: &str, val: &str) {
    if !val.is_empty() {
        out.push_str(&format!("<{}:{}>{} ", name, val.len(), val));
    }
}

pub fn export(qsos: &[Qso]) -> String {
    let mut s = String::new();
    s.push_str("Export OndeLog\n");
    field(&mut s, "ADIF_VER", "3.1.4");
    field(&mut s, "PROGRAMID", "OndeLog");
    field(&mut s, "PROGRAMVERSION", env!("CARGO_PKG_VERSION"));
    field(
        &mut s,
        "CREATED_TIMESTAMP",
        &chrono::Utc::now().format("%Y%m%d %H%M%S").to_string(),
    );
    s.push_str("<EOH>\n\n");
    for q in qsos {
        let d = q.start.replace(['-', ':'], "");
        let (date, time) = d.split_once(' ').unwrap_or((&d, "000000"));
        field(&mut s, "CALL", &q.call);
        field(&mut s, "QSO_DATE", date);
        field(&mut s, "TIME_ON", time);
        if q.freq > 0.0 {
            field(&mut s, "FREQ", &format!("{:.6}", q.freq));
        }
        field(&mut s, "BAND", &q.band);
        match q.mode.as_str() {
            "FT4" | "JS8" => {
                field(&mut s, "MODE", "MFSK");
                field(&mut s, "SUBMODE", &q.mode);
            }
            "C4FM" => {
                field(&mut s, "MODE", "DIGITALVOICE");
                field(&mut s, "SUBMODE", "C4FM");
            }
            m if m.starts_with("VARA") => {
                field(&mut s, "MODE", "DYNAMIC");
                field(&mut s, "SUBMODE", m);
            }
            m => field(&mut s, "MODE", m),
        }
        field(&mut s, "RST_SENT", &q.rst_sent);
        field(&mut s, "RST_RCVD", &q.rst_rcvd);
        field(&mut s, "NAME", &q.name);
        field(&mut s, "QTH", &q.qth);
        field(&mut s, "GRIDSQUARE", &q.gridsquare);
        field(&mut s, "COMMENT", &q.comment);
        field(&mut s, "STATION_CALLSIGN", &q.station_callsign);
        field(&mut s, "MY_GRIDSQUARE", &q.my_gridsquare);
        field(&mut s, "TX_PWR", &q.tx_pwr);
        for (k, v) in &q.extra {
            field(&mut s, k, v);
        }
        field(&mut s, "APP_ONDELOG_UUID", &q.uuid);
        s.push_str("<EOR>\n");
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn longueur_absurde() {
        let r = parse("<call:18446744073709551615>F4ABC<eor>");
        assert!(r.is_empty());
        let r = parse("<call:5>F4ABC<name:99999999999999999999999>x<eor>");
        assert_eq!(r[0]["CALL"], "F4ABC");
    }

    #[test]
    fn roundtrip() {
        let mut q = Qso {
            uuid: "u1".into(),
            call: "EA3XYZ".into(),
            start: "2026-12-12 20:15:00".into(),
            freq: 14.074,
            band: "20m".into(),
            mode: "FT4".into(),
            name: "José".into(),
            ..Default::default()
        };
        q.extra.insert("QSL_SENT".into(), "Y".into());
        let txt = export(&[q.clone()]);
        let recs = parse(&txt);
        assert_eq!(recs.len(), 1);
        let back = record_to_qso(recs.into_iter().next().unwrap()).unwrap();
        assert_eq!(back.call, "EA3XYZ");
        assert_eq!(back.mode, "FT4");
        assert_eq!(back.name, "José");
        assert_eq!(back.uuid, "u1");
        assert_eq!(back.start, q.start);
        assert_eq!(back.extra.get("QSL_SENT").map(|s| s.as_str()), Some("Y"));
    }

    #[test]
    fn vara_dynamic() {
        let q = Qso { call: "DL1ABC".into(), start: "2026-12-15 21:22:56".into(), mode: "VARA HF".into(), ..Default::default() };
        let txt = export(&[q]);
        assert!(txt.contains("<MODE:7>DYNAMIC") && txt.contains("<SUBMODE:7>VARA HF"), "{txt}");
        let back = record_to_qso(parse(&txt).into_iter().next().unwrap()).unwrap();
        assert_eq!(back.mode, "VARA HF");
        let q = Qso { call: "F1ABC".into(), start: "2026-12-19 21:22:56".into(), mode: "C4FM".into(), ..Default::default() };
        let txt = export(&[q]);
        assert!(txt.contains("<MODE:12>DIGITALVOICE") && txt.contains("<SUBMODE:4>C4FM"), "{txt}");
        assert_eq!(parse(&txt).into_iter().filter_map(record_to_qso).next().unwrap().mode, "C4FM");
        assert!(!back.extra.contains_key("SUBMODE"));
    }
}

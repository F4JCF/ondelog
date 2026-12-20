//! Export d'une activation au format attendu par chaque programme :
//! POTA (un fichier ADIF par parc et par jour UTC, nommé CALL@PARC-AAAAMMJJ.adi),
//! WWFF (un fichier ADIF par référence, CALL@REF AAAAMMJJ.adi) et SOTA (CSV V2 pour la base SOTA).
use std::collections::BTreeMap;


use crate::db::{Operation, Qso};

/// Programmes qui ont un format d'envoi propre
pub const PROGRAMS: &[&str] = &["POTA", "WWFF", "SOTA"];

fn safe(s: &str) -> String {
    s.trim().to_uppercase().replace(['/', '\\', ':', '*', '?', '"', '<', '>', '|'], "_")
}

fn refs_of(op: &Operation) -> Vec<String> {
    op.refs.split(',').map(|r| r.trim().to_uppercase()).filter(|r| !r.is_empty()).collect()
}

fn call_of(op: &Operation, q: &Qso) -> String {
    let c = if q.station_callsign.trim().is_empty() { &op.station_callsign } else { &q.station_callsign };
    c.trim().to_uppercase()
}

/// QSO de l'opération, non effacés, triés par heure
pub fn op_qsos(op: &Operation, qsos: &[Qso]) -> Vec<Qso> {
    let mut v: Vec<Qso> = qsos
        .iter()
        .filter(|q| !q.deleted && q.extra.get("APP_ONDELOG_OP").map(|u| u == &op.uuid).unwrap_or(false))
        .cloned()
        .collect();
    v.sort_by(|a, b| a.start.cmp(&b.start));
    v
}

fn day(q: &Qso) -> String {
    q.start.get(..10).unwrap_or("").replace('-', "")
}

/// Fichiers à écrire : (nom, contenu)
pub fn files(op: &Operation, qsos: &[Qso]) -> Result<Vec<(String, String)>, String> {
    let list = op_qsos(op, qsos);
    if list.is_empty() {
        return Err("aucun QSO dans cette opération".into());
    }
    let refs = refs_of(op);
    if refs.is_empty() {
        return Err("l'opération n'a pas de référence".into());
    }
    let mut out = vec![];
    match op.program.as_str() {
        "POTA" => {
            // un fichier par parc (activation multiple : le même carnet pour chaque parc) et par jour UTC
            for r in &refs {
                let mut by_day: BTreeMap<(String, String), Vec<Qso>> = BTreeMap::new();
                for q in &list {
                    let mut q = q.clone();
                    q.extra.insert("MY_SIG".into(), "POTA".into());
                    q.extra.insert("MY_SIG_INFO".into(), r.clone());
                    q.extra.insert("MY_POTA_REF".into(), r.clone());
                    if q.station_callsign.trim().is_empty() {
                        q.station_callsign = op.station_callsign.trim().to_uppercase();
                    }
                    by_day.entry((call_of(op, &q), day(&q))).or_default().push(q);
                }
                for ((call, d), qs) in by_day {
                    out.push((format!("{}@{}-{}.adi", safe(&call), safe(r), d), crate::adif::export(&qs)));
                }
            }
        }
        "WWFF" => {
            for r in &refs {
                let qs: Vec<Qso> = list
                    .iter()
                    .map(|q| {
                        let mut q = q.clone();
                        q.extra.insert("MY_SIG".into(), "WWFF".into());
                        q.extra.insert("MY_SIG_INFO".into(), r.clone());
                        q.extra.insert("MY_WWFF_REF".into(), r.clone());
                        if q.station_callsign.trim().is_empty() {
                            q.station_callsign = op.station_callsign.trim().to_uppercase();
                        }
                        q
                    })
                    .collect();
                let call = call_of(op, &qs[0]);
                out.push((format!("{}@{} {}.adi", safe(&call), safe(r), day(&qs[0])), crate::adif::export(&qs)));
            }
        }
        "SOTA" => {
            let r = &refs[0];
            let mut by_day: BTreeMap<String, Vec<&Qso>> = BTreeMap::new();
            for q in &list {
                by_day.entry(day(q)).or_default().push(q);
            }
            for (d, qs) in by_day {
                let call = call_of(op, qs[0]);
                let mut csv = String::new();
                for q in qs {
                    csv.push_str(&sota_line(&call, r, q));
                    csv.push('\n');
                }
                out.push((format!("{}_{}_{}.csv", safe(&call), safe(r), d), csv));
            }
        }
        p => return Err(format!("{p} : pas de format d'envoi propre, utilisez « Exporter l'opération (ADIF) »")),
    }
    Ok(out)
}

/// Bande au format SOTA (fréquence de la bande en MHz)
pub fn sota_band(band: &str, freq: f64) -> String {
    let b = match band.to_lowercase().as_str() {
        "160m" => "1.8MHz",
        "80m" => "3.5MHz",
        "60m" => "5MHz",
        "40m" => "7MHz",
        "30m" => "10MHz",
        "20m" => "14MHz",
        "17m" => "18MHz",
        "15m" => "21MHz",
        "12m" => "24MHz",
        "10m" => "28MHz",
        "6m" => "50MHz",
        "4m" => "70MHz",
        "2m" => "144MHz",
        "1.25m" => "220MHz",
        "70cm" => "433MHz",
        "23cm" => "1240MHz",
        _ => "",
    };
    if b.is_empty() && freq > 0.0 {
        format!("{freq:.3}MHz")
    } else {
        b.to_string()
    }
}

/// Mode au format SOTA : CW, SSB, FM, AM, Data ou Other
pub fn sota_mode(mode: &str) -> &'static str {
    match mode.to_uppercase().as_str() {
        "CW" => "CW",
        "SSB" | "USB" | "LSB" => "SSB",
        "FM" => "FM",
        "AM" => "AM",
        "C4FM" | "DMR" | "DSTAR" | "DIGITALVOICE" => "Other",
        _ => "Data",
    }
}

/// Champ CSV : entre guillemets s'il contient une virgule ou un guillemet
fn csv_field(s: &str) -> String {
    if s.contains([',', '"']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

/// Une ligne du CSV V2 de la base SOTA :
/// V2,MonIndicatif,MonSommet,JJ/MM/AA,HHMM,Bande,Mode,SonIndicatif,SonSommet,Notes
pub fn sota_line(call: &str, summit: &str, q: &Qso) -> String {
    let date = q.start.get(..10).unwrap_or("");
    let (y, m, d) = (date.get(2..4).unwrap_or(""), date.get(5..7).unwrap_or(""), date.get(8..10).unwrap_or(""));
    let time: String = q.start.get(11..16).unwrap_or("").replace(':', "");
    let their = q.extra.get("SOTA_REF").cloned().or_else(|| {
        (q.extra.get("SIG").map(|s| s.eq_ignore_ascii_case("SOTA")).unwrap_or(false)).then(|| q.extra.get("SIG_INFO").cloned().unwrap_or_default())
    });
    format!(
        "V2,{},{},{d}/{m}/{y},{time},{},{},{},{},{}",
        csv_field(call),
        csv_field(summit),
        sota_band(&q.band, q.freq),
        sota_mode(&q.mode),
        csv_field(&q.call.to_uppercase()),
        csv_field(&their.unwrap_or_default().to_uppercase()),
        csv_field(&q.comment)
    )
}

impl super::App {
    /// Écrit les fichiers de l'activation dans un dossier choisi
    pub(crate) fn export_program(&mut self, op: &Operation) {
        let files = match files(op, &self.qsos) {
            Ok(f) => f,
            Err(e) => {
                self.toast(format!("Export {} : {e}", op.program));
                return;
            }
        };
        let Some(dir) = rfd::FileDialog::new().set_title(crate::i18n::tr(format!("Dossier où écrire les fichiers {}", op.program))).pick_folder() else {
            return;
        };
        let mut ok = vec![];
        for (name, body) in &files {
            match std::fs::write(dir.join(name), body) {
                Ok(()) => ok.push(name.clone()),
                Err(e) => {
                    self.toast(format!("Écriture impossible de {name} : {e}"));
                    return;
                }
            }
        }
        let hint = match op.program.as_str() {
            "POTA" => "à envoyer sur pota.app, My Profile › Log Uploader",
            "WWFF" => "à envoyer au gestionnaire de logs WWFF de votre pays",
            _ => "à envoyer sur sotadata.org.uk, Upload › Activator CSV",
        };
        self.toast(format!("{} fichier(s) écrit(s) : {} ({hint})", ok.len(), ok.join(", ")));
        let _ = if cfg!(windows) {
            std::process::Command::new("explorer").arg(&dir).spawn()
        } else {
            std::process::Command::new("xdg-open").arg(&dir).spawn()
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn op(program: &str, refs: &str) -> Operation {
        Operation { uuid: "u1".into(), program: program.into(), refs: refs.into(), station_callsign: "F4JCF/P".into(), ..Default::default() }
    }

    fn q(call: &str, start: &str, band: &str, mode: &str) -> Qso {
        let mut q = Qso { call: call.into(), start: start.into(), band: band.into(), mode: mode.into(), freq: 7.15, ..Default::default() };
        q.extra.insert("APP_ONDELOG_OP".into(), "u1".into());
        q
    }

    #[test]
    fn pota_un_fichier_par_parc_et_par_jour() {
        let qs = vec![q("F4ABC", "2026-12-20 23:50:00", "40m", "SSB"), q("F5XYZ", "2026-12-21 00:10:00", "40m", "CW")];
        let f = files(&op("POTA", "FR-0001, FR-0002"), &qs).unwrap();
        let names: Vec<&str> = f.iter().map(|x| x.0.as_str()).collect();
        assert_eq!(names, ["F4JCF_P@FR-0001-20261220.adi", "F4JCF_P@FR-0001-20261221.adi", "F4JCF_P@FR-0002-20261220.adi", "F4JCF_P@FR-0002-20261221.adi"]);
        assert!(f[2].1.contains("<MY_SIG_INFO:7>FR-0002"));
        assert!(f[2].1.contains("<STATION_CALLSIGN:7>F4JCF/P"));
    }

    #[test]
    fn sota_csv() {
        let mut x = q("G4XYZ", "2026-12-20 10:05:00", "20m", "USB");
        x.extra.insert("SIG".into(), "SOTA".into());
        x.extra.insert("SIG_INFO".into(), "g/ld-001".into());
        x.comment = "merci, 73".into();
        assert_eq!(sota_line("F4JCF/P", "F/AM-001", &x), "V2,F4JCF/P,F/AM-001,20/12/26,1005,14MHz,SSB,G4XYZ,G/LD-001,\"merci, 73\"");
        let f = files(&op("SOTA", "F/AM-001"), &[x]).unwrap();
        assert_eq!(f[0].0, "F4JCF_P_F_AM-001_20261220.csv");
    }

    #[test]
    fn wwff() {
        let f = files(&op("WWFF", "FFF-1234"), &[q("F4ABC", "2026-12-20 10:00:00", "40m", "SSB")]).unwrap();
        assert_eq!(f[0].0, "F4JCF_P@FFF-1234 20261220.adi");
        assert!(f[0].1.contains("<MY_WWFF_REF:8>FFF-1234"));
    }
}

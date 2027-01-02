//! Alertes DX : un spot (DX cluster, POTA, WWFF, SOTA…) annonce une entité DXCC ou une île IOTA qui manque
//! au suivi des diplômes, sur toutes les bandes ou sur la bande du spot.
use crate::awards::{self, Confirm, Track};
use crate::db::Qso;
use crate::spots::Spot;
use crate::{bands, dxcc, theme};
use eframe::egui;
use std::collections::HashSet;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Why {
    /// entité jamais contactée
    NewEntity,
    /// entité contactée, mais pas sur cette bande
    NewBand,
    /// contactée sur cette bande, jamais confirmée
    Unconfirmed,
    /// île IOTA jamais contactée
    NewIota,
}

impl Why {
    pub fn label(self) -> &'static str {
        match self {
            Why::NewEntity => "Nouvelle entité DXCC",
            Why::NewBand => "Nouvelle bande pour cette entité",
            Why::Unconfirmed => "Entité à confirmer sur cette bande",
            Why::NewIota => "Nouvelle île IOTA",
        }
    }
    pub fn badge(self) -> &'static str {
        match self {
            Why::NewEntity => "NOUVEAU",
            Why::NewBand => "BANDE",
            Why::Unconfirmed => "QSL",
            Why::NewIota => "IOTA",
        }
    }
    pub fn color(self) -> egui::Color32 {
        match self {
            Why::NewEntity => theme::RED(),
            Why::NewBand => theme::AMBER(),
            Why::Unconfirmed => theme::CYAN(),
            Why::NewIota => theme::GREEN(),
        }
    }
}

/// Réglages des alertes (repris des paramètres)
#[derive(Clone, PartialEq)]
pub struct Rules {
    pub new_entity: bool,
    pub new_band: bool,
    pub unconfirmed: bool,
    pub iota: bool,
    /// bandes surveillées (vide = toutes)
    pub bands: Vec<String>,
    pub confirm: Confirm,
}

impl Rules {
    /// Cette alerte déjà notée correspond-elle encore aux bandes et aux motifs choisis ?
    pub fn shows(&self, a: &Alert) -> bool {
        let band = bands::band_for(a.spot.hz as f64 / 1e6).unwrap_or("");
        let why = match a.why {
            Why::NewEntity => self.new_entity,
            Why::NewBand => self.new_band,
            Why::Unconfirmed => self.unconfirmed,
            Why::NewIota => self.iota,
        };
        why && (self.bands.is_empty() || self.bands.iter().any(|b| b == band))
    }
}

/// Ce qui est déjà contacté : entité -> bande -> état (bande "" = toutes), îles IOTA
#[derive(Default)]
pub struct Worked {
    pub dxcc: awards::Matrix,
    pub iota: awards::Matrix,
}

impl Worked {
    pub fn build(qsos: &[Qso], c: Confirm) -> Worked {
        Worked {
            dxcc: awards::compute(Track::Dxcc, qsos, awards::MODE_FILTERS[0], c),
            iota: awards::compute(Track::Iota, qsos, awards::MODE_FILTERS[0], c),
        }
    }
}

/// Île IOTA citée dans le commentaire du spot (« IOTA EU-005 », « EU005 »…)
pub fn iota_in(text: &str) -> Option<String> {
    // travail sur les caractères (pas les octets) : les commentaires des spots ont des accents (« Ê »…)
    let c: Vec<char> = text.to_uppercase().chars().collect();
    for i in 0..c.len() {
        if i > 0 && c[i - 1].is_alphanumeric() {
            continue;
        }
        let cont: String = c[i..].iter().take(2).collect();
        if !["AF", "AN", "AS", "EU", "NA", "OC", "SA"].contains(&cont.as_str()) {
            continue;
        }
        let mut j = i + 2;
        if c.get(j) == Some(&'-') {
            j += 1;
        }
        let digits: String = c[j.min(c.len())..].iter().take_while(|x| x.is_ascii_digit()).collect();
        if digits.len() == 3 {
            return crate::awards::norm_iota(&format!("{cont}{digits}"));
        }
    }
    None
}

/// Pourquoi ce spot mérite une alerte (le motif le plus fort), ou None
pub fn classify(s: &Spot, w: &Worked, r: &Rules) -> Option<Why> {
    let band = bands::band_for(s.hz as f64 / 1e6)?;
    if !r.bands.is_empty() && !r.bands.iter().any(|b| b == band) {
        return None;
    }
    if let Some(e) = dxcc::lookup(&s.call) {
        let k = e.dxcc.to_string();
        if r.new_entity && w.dxcc.get(&k, "") == 0 {
            return Some(Why::NewEntity);
        }
        if r.new_band && w.dxcc.get(&k, band) == 0 {
            return Some(Why::NewBand);
        }
        if r.unconfirmed && w.dxcc.get(&k, band) == 1 && w.dxcc.get(&k, "") < 2 {
            return Some(Why::Unconfirmed);
        }
    }
    if r.iota {
        let isl = iota_in(&s.reference).or_else(|| iota_in(&s.comment)).or_else(|| iota_in(&s.info));
        if let Some(i) = isl {
            if w.iota.get(&i, "") == 0 {
                return Some(Why::NewIota);
            }
        }
    }
    None
}

#[derive(Clone)]
pub struct Alert {
    pub when: String,
    pub why: Why,
    pub spot: Spot,
}

/// État des alertes, gardé par l'application
#[derive(Default)]
pub struct DxAlerts {
    /// (indicatif, bande) déjà signalés pendant cette session
    seen: HashSet<(String, String)>,
    /// nouvelles alertes à montrer dans la fenêtre surgissante
    pub fresh: Vec<Alert>,
    /// historique (les 100 dernières)
    pub log: Vec<Alert>,
    pub win: bool,
    worked: Option<(String, Worked)>,
    last_scan: Option<std::time::Instant>,
    /// réglages du dernier passage
    last_rules: Option<Rules>,
    pub auto_tried: bool,
}

impl DxAlerts {
    /// Index des contacts à jour (recalculé quand le log change)
    pub fn worked(&mut self, qsos: &[Qso], c: Confirm) -> &Worked {
        let stamp: i64 = qsos.iter().map(|q| q.updated_at).max().unwrap_or(0);
        let key = format!("{}|{stamp}|{}{}{}", qsos.len(), c.paper, c.lotw, c.eqsl);
        if self.worked.as_ref().map(|w| w.0 != key).unwrap_or(true) {
            self.worked = Some((key, Worked::build(qsos, c)));
        }
        &self.worked.as_ref().unwrap().1
    }

    /// Passe les spots en revue (une fois par seconde au plus) ; renvoie vrai s'il y a du nouveau
    pub fn scan(&mut self, spots: &[Spot], qsos: &[Qso], r: &Rules) -> bool {
        if self.last_scan.map(|t| t.elapsed().as_millis() < 1000).unwrap_or(false) {
            return false;
        }
        self.last_scan = Some(std::time::Instant::now());
        // réglages changés : les spots écartés par l'ancien choix sont réexaminés, pas ceux déjà signalés
        if self.last_rules.as_ref() != Some(r) {
            self.last_rules = Some(r.clone());
            self.seen = self
                .log
                .iter()
                .map(|a| (a.spot.call.clone(), bands::band_for(a.spot.hz as f64 / 1e6).unwrap_or("").to_string()))
                .collect();
            self.fresh.retain(|a| r.shows(a));
        }
        let now = chrono::Utc::now();
        let now_min = now.format("%H").to_string().parse::<i64>().unwrap_or(0) * 60
            + now.format("%M").to_string().parse::<i64>().unwrap_or(0);
        let todo: Vec<&Spot> = spots
            .iter()
            .filter(|s| {
                let band = bands::band_for(s.hz as f64 / 1e6).unwrap_or("").to_string();
                !self.seen.contains(&(s.call.clone(), band))
            })
            .collect();
        if todo.is_empty() {
            return false;
        }
        self.worked(qsos, r.confirm);
        let w = &self.worked.as_ref().unwrap().1;
        let mut new = vec![];
        let mut seen = vec![];
        for s in todo {
            let band = bands::band_for(s.hz as f64 / 1e6).unwrap_or("").to_string();
            seen.push((s.call.clone(), band));
            // spot de plus de 15 minutes (relu à la connexion) : pas d'alerte
            let age = s
                .time
                .split_once(':')
                .and_then(|(h, m)| Some(h.parse::<i64>().ok()? * 60 + m.parse::<i64>().ok()?))
                .map(|t| (now_min - t).rem_euclid(1440))
                .unwrap_or(0);
            if age > 15 {
                continue;
            }
            if let Some(why) = classify(s, w, r) {
                new.push(Alert { when: now.format("%H:%M").to_string(), why, spot: s.clone() });
            }
        }
        self.seen.extend(seen);
        if new.is_empty() {
            return false;
        }
        self.fresh.extend(new.iter().cloned());
        let keep = self.fresh.len().saturating_sub(6);
        self.fresh.drain(..keep);
        self.log.extend(new);
        let keep = self.log.len().saturating_sub(100);
        self.log.drain(..keep);
        true
    }

    /// Badge à afficher dans la liste des spots
    pub fn badge(&mut self, s: &Spot, qsos: &[Qso], r: &Rules) -> Option<Why> {
        self.worked(qsos, r.confirm);
        classify(s, &self.worked.as_ref().unwrap().1, r)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn spot(call: &str, khz: f64, comment: &str) -> Spot {
        Spot { source: "DX", call: call.into(), hz: (khz * 1000.0) as u64, comment: comment.into(), ..Default::default() }
    }
    #[test]
    fn alertes() {
        assert_eq!(iota_in("QRV from EU-005 tnx").as_deref(), Some("EU-005"));
        assert_eq!(iota_in("iota oc001").as_deref(), Some("OC-001"));
        assert_eq!(iota_in("SEU-0051"), None);
        assert_eq!(iota_in("ÎLE D'YEU ÊTRE EU-064 Ê"), Some("EU-064".into()));
        assert_eq!(iota_in("TNX ÊÊ"), None);
        let mut log = vec![];
        for (c, b, ex) in [("DL1ABC", "20m", ""), ("DL2XY", "40m", "Y"), ("G4ABC", "20m", "")] {
            let mut q = Qso { call: c.into(), band: b.into(), mode: "SSB".into(), ..Default::default() };
            if !ex.is_empty() {
                q.extra.insert("QSL_RCVD".into(), ex.into());
            }
            log.push(q);
        }
        let r = Rules { new_entity: true, new_band: true, unconfirmed: true, iota: true, bands: vec![], confirm: Confirm::default() };
        let w = Worked::build(&log, r.confirm);
        assert_eq!(classify(&spot("JA1AAA", 14025.0, ""), &w, &r), Some(Why::NewEntity));
        assert_eq!(classify(&spot("DL5ZZ", 21025.0, ""), &w, &r), Some(Why::NewBand));
        assert_eq!(classify(&spot("DL5ZZ", 14025.0, ""), &w, &r), None, "DL confirmé sur 40 m");
        assert_eq!(classify(&spot("G3XYZ", 14025.0, ""), &w, &r), Some(Why::Unconfirmed));
        assert_eq!(classify(&spot("G3XYZ", 14025.0, "IOTA EU-011"), &w, &r), Some(Why::Unconfirmed));
        assert_eq!(classify(&spot("DL5ZZ", 7025.0, "EU-057 island"), &w, &r), Some(Why::NewIota));
        let only40 = Rules { bands: vec!["40m".into()], ..r.clone() };
        assert_eq!(classify(&spot("JA1AAA", 14025.0, ""), &w, &only40), None);
        let mut a = DxAlerts::default();
        let t = chrono::Utc::now().format("%H:%M").to_string();
        let s = Spot { time: t, ..spot("JA1AAA", 14025.0, "") };
        assert!(a.scan(&[s.clone()], &log, &r));
        a.last_scan = None;
        assert!(!a.scan(&[s], &log, &r), "pas deux fois la même alerte");
        assert_eq!(a.fresh.len(), 1);
        // 40 m seulement : l'alerte du 20 m n'est plus montrée, mais elle revient avec « toutes »
        assert!(r.shows(&a.log[0]) && !only40.shows(&a.log[0]));
        assert!(!Rules { new_entity: false, ..r.clone() }.shows(&a.log[0]));
        // un spot écarté par le choix des bandes est signalé quand on ajoute sa bande
        let now = chrono::Utc::now().format("%H:%M").to_string();
        let l = [Spot { time: now.clone(), ..spot("JA1AAA", 14025.0, "") }, Spot { time: now, ..spot("JA2BBB", 21025.0, "") }];
        a.last_scan = None;
        assert!(!a.scan(&l, &log, &only40));
        assert!(a.fresh.is_empty());
        a.last_scan = None;
        assert!(a.scan(&l, &log, &r));
        assert_eq!(a.log.len(), 2, "JA2BBB ajouté, JA1AAA pas répété");
    }
}

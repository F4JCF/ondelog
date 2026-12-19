//! Carnet du matériel : postes, antennes, amplificateurs, boîtes d'accord… avec leur journal (achats, réglages,
//! réparations), le matériel en service sur ce PC (noté dans chaque QSO) et la comparaison des antennes et des postes.
use crate::db::Qso;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq, Hash)]
pub enum Kind {
    #[default]
    Rig,
    Antenna,
    Amp,
    Tuner,
    Other,
}

impl Kind {
    pub const ALL: [Kind; 5] = [Kind::Rig, Kind::Antenna, Kind::Amp, Kind::Tuner, Kind::Other];
    pub fn name(self) -> &'static str {
        match self {
            Kind::Rig => "Poste",
            Kind::Antenna => "Antenne",
            Kind::Amp => "Amplificateur",
            Kind::Tuner => "Boîte d'accord",
            Kind::Other => "Autre",
        }
    }
    pub fn icon(self) -> &'static str {
        match self {
            Kind::Rig => "📻",
            Kind::Antenna => "📡",
            Kind::Amp => "⚡",
            Kind::Tuner => "🔧",
            Kind::Other => "📦",
        }
    }
    pub fn order(self) -> u8 {
        self as u8
    }
}

/// Une ligne du journal d'un appareil
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Entry {
    /// AAAA-MM-JJ
    pub date: String,
    pub text: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Gear {
    pub uuid: String,
    pub kind: Kind,
    /// nom court, écrit dans les QSO (MY_RIG, MY_ANTENNA) : « FT-991A », « Dipôle 40-20 m »
    pub name: String,
    /// marque, modèle, numéro de série…
    pub model: String,
    /// antennes : bandes couvertes (« 40m,20m,15m ») ; vide = toutes
    pub bands: String,
    /// réglage par bande (boîte d'accord, longueur du fouet…), recopié dans le QSO
    pub band_notes: BTreeMap<String, String>,
    pub notes: String,
    pub journal: Vec<Entry>,
    /// plus utilisé (vendu, démonté) : reste dans les statistiques
    pub retired: bool,
    pub updated_at: i64,
    pub deleted: bool,
}

impl Gear {
    pub fn covers(&self, band: &str) -> bool {
        let b = band.trim();
        self.bands.trim().is_empty() || self.bands.split([',', ' ', ';']).any(|x| x.trim().eq_ignore_ascii_case(b))
    }
}

/// Matériel en service sur ce PC (dans les Paramètres, par PC)
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct InUse {
    pub on: bool,
    pub rig: String,
    pub amp: String,
    pub tuner: String,
    /// antennes branchées, par ordre de préférence ; celle du QSO = la première qui couvre la bande
    pub antennas: Vec<String>,
    /// antenne imposée (« commutateur ») : prioritaire sur le choix par bande
    pub forced: String,
    /// réglages généraux, recopiés dans chaque QSO
    pub setup: String,
}

/// Antenne choisie pour une bande
pub fn antenna_for<'a>(u: &InUse, gear: &'a [Gear], band: &str) -> Option<&'a Gear> {
    let find = |id: &str| gear.iter().find(|g| g.uuid == id && !g.deleted);
    if !u.forced.is_empty() {
        if let Some(g) = find(&u.forced) {
            return Some(g);
        }
    }
    u.antennas.iter().filter_map(|id| find(id)).find(|g| g.covers(band)).or_else(|| u.antennas.iter().filter_map(|id| find(id)).next())
}

/// Recopie le matériel en service dans un nouveau QSO
pub fn apply(u: &InUse, gear: &[Gear], q: &mut Qso) {
    if !u.on {
        return;
    }
    let find = |id: &str| gear.iter().find(|g| g.uuid == id && !g.deleted && !id.is_empty());
    let mut setup: Vec<String> = vec![];
    if let Some(r) = find(&u.rig) {
        q.extra.insert("MY_RIG".into(), r.name.clone());
    }
    if let Some(a) = antenna_for(u, gear, &q.band) {
        q.extra.insert("MY_ANTENNA".into(), a.name.clone());
        if let Some(n) = a.band_notes.get(&q.band.to_lowercase()).filter(|n| !n.trim().is_empty()) {
            setup.push(n.trim().to_string());
        }
    }
    if let Some(a) = find(&u.amp) {
        q.extra.insert("APP_ONDELOG_AMP".into(), a.name.clone());
    }
    if let Some(t) = find(&u.tuner) {
        let note = t.band_notes.get(&q.band.to_lowercase()).map(|n| n.trim()).filter(|n| !n.is_empty());
        setup.push(match note {
            Some(n) => format!("{} : {n}", t.name),
            None => t.name.clone(),
        });
    }
    if !u.setup.trim().is_empty() {
        setup.push(u.setup.trim().to_string());
    }
    if !setup.is_empty() {
        q.extra.insert("APP_ONDELOG_SETUP".into(), setup.join(" · "));
    }
}

/// Statistiques d'un poste ou d'une antenne (d'après le nom noté dans les QSO)
#[derive(Clone, Debug, Default)]
pub struct Stat {
    pub name: String,
    pub qsos: usize,
    pub countries: usize,
    pub bands: Vec<String>,
    pub median_km: f64,
    pub best: Option<(String, f64)>,
    /// moyenne des reports reçus en FT8/FT4 (dB), et nombre de reports
    pub ft_db: Option<(f64, usize)>,
    pub first: String,
    pub last: String,
}

fn ex<'a>(q: &'a Qso, k: &str) -> &'a str {
    q.extra.get(k).map(|s| s.as_str()).unwrap_or("")
}

/// Entité DXCC du QSO (champ DXCC, sinon d'après l'indicatif)
fn dxcc_of(q: &Qso) -> Option<u32> {
    ex(q, "DXCC").parse().ok().or_else(|| crate::dxcc::lookup(&q.call).map(|e| e.dxcc))
}

/// Regroupe les QSO par valeur du champ (MY_ANTENNA ou MY_RIG), sur une bande ou toutes (band vide)
pub fn stats(qsos: &[Qso], field: &str, band: &str, home: Option<(f64, f64)>) -> Vec<Stat> {
    let mut groups: BTreeMap<String, Vec<&Qso>> = BTreeMap::new();
    for q in qsos.iter().filter(|q| !q.deleted && (band.is_empty() || q.band.eq_ignore_ascii_case(band))) {
        let v = ex(q, field).trim();
        if !v.is_empty() {
            groups.entry(v.to_string()).or_default().push(q);
        }
    }
    let mut out: Vec<Stat> = groups
        .into_iter()
        .map(|(name, list)| {
            let countries: BTreeSet<u32> = list.iter().filter_map(|q| dxcc_of(q)).collect();
            let bands: BTreeSet<String> = list.iter().map(|q| q.band.to_lowercase()).collect();
            let mut bands: Vec<String> = bands.into_iter().collect();
            bands.sort_by_key(|b| crate::bands::BANDS.iter().position(|x| x.0.eq_ignore_ascii_case(b)).unwrap_or(99));
            let mut dists: Vec<(f64, &str)> = vec![];
            if let Some(h) = home {
                for q in &list {
                    let pos = crate::solar::grid_to_latlon(&q.gridsquare)
                        .or_else(|| dxcc_of(q).and_then(crate::dxcc::position));
                    if let Some(p) = pos {
                        dists.push((crate::carte::distance_km(h, p), q.call.as_str()));
                    }
                }
            }
            dists.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
            let median_km = dists.get(dists.len() / 2).map(|d| d.0).unwrap_or(0.0);
            let best = dists.last().map(|d| (d.1.to_string(), d.0));
            let fts: Vec<f64> = list
                .iter()
                .filter(|q| matches!(q.mode.as_str(), "FT8" | "FT4" | "MFSK"))
                .filter_map(|q| q.rst_rcvd.trim().replace('+', "").parse::<f64>().ok())
                .filter(|v| (-40.0..=40.0).contains(v))
                .collect();
            let ft_db = if fts.is_empty() { None } else { Some((fts.iter().sum::<f64>() / fts.len() as f64, fts.len())) };
            let first = list.iter().map(|q| q.start.as_str()).min().unwrap_or("").get(..10).unwrap_or("").to_string();
            let last = list.iter().map(|q| q.start.as_str()).max().unwrap_or("").get(..10).unwrap_or("").to_string();
            Stat { name, qsos: list.len(), countries: countries.len(), bands, median_km, best, ft_db, first, last }
        })
        .collect();
    out.sort_by(|a, b| b.qsos.cmp(&a.qsos));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn g(kind: Kind, name: &str, bands: &str) -> Gear {
        Gear { uuid: name.into(), kind, name: name.into(), bands: bands.into(), ..Default::default() }
    }

    #[test]
    fn choix_par_bande_et_recopie() {
        let mut dip = g(Kind::Antenna, "Dipôle 40", "40m");
        dip.band_notes.insert("40m".into(), "brins 10,05 m".into());
        let mut tuner = g(Kind::Tuner, "MFJ-949", "");
        tuner.band_notes.insert("20m".into(), "T 3,5 / A 7".into());
        let gear = vec![g(Kind::Rig, "FT-991A", ""), dip, g(Kind::Antenna, "Verticale", "20m,15m,10m"), tuner];
        let mut u = InUse { on: true, rig: "FT-991A".into(), tuner: "MFJ-949".into(), antennas: vec!["Dipôle 40".into(), "Verticale".into()], setup: "100 W".into(), ..Default::default() };
        assert_eq!(antenna_for(&u, &gear, "20m").unwrap().name, "Verticale");
        assert_eq!(antenna_for(&u, &gear, "40m").unwrap().name, "Dipôle 40");
        // bande non couverte : la première antenne
        assert_eq!(antenna_for(&u, &gear, "80m").unwrap().name, "Dipôle 40");
        let mut q = Qso { band: "20m".into(), ..Default::default() };
        apply(&u, &gear, &mut q);
        assert_eq!(q.extra["MY_RIG"], "FT-991A");
        assert_eq!(q.extra["MY_ANTENNA"], "Verticale");
        assert_eq!(q.extra["APP_ONDELOG_SETUP"], "MFJ-949 : T 3,5 / A 7 · 100 W");
        let mut q = Qso { band: "40m".into(), ..Default::default() };
        apply(&u, &gear, &mut q);
        assert_eq!(q.extra["APP_ONDELOG_SETUP"], "brins 10,05 m · MFJ-949 · 100 W");
        u.forced = "Verticale".into();
        assert_eq!(antenna_for(&u, &gear, "40m").unwrap().name, "Verticale");
        u.on = false;
        let mut q = Qso::default();
        apply(&u, &gear, &mut q);
        assert!(q.extra.is_empty());
    }

    #[test]
    fn statistiques() {
        let mk = |call: &str, ant: &str, band: &str, grid: &str, mode: &str, r: &str| {
            let mut q = Qso { call: call.into(), band: band.into(), gridsquare: grid.into(), mode: mode.into(), rst_rcvd: r.into(), start: "2026-12-01 10:00:00".into(), ..Default::default() };
            q.extra.insert("MY_ANTENNA".into(), ant.into());
            q
        };
        let qs = vec![mk("JA1AA", "V", "20m", "PM95", "FT8", "-12"), mk("DL1AA", "V", "20m", "JO40", "FT8", "+02"), mk("G4AA", "D", "40m", "IO91", "SSB", "59")];
        let s = stats(&qs, "MY_ANTENNA", "", Some((43.7, 7.3)));
        assert_eq!(s[0].name, "V");
        assert_eq!(s[0].qsos, 2);
        assert_eq!(s[0].best.as_ref().unwrap().0, "JA1AA");
        assert_eq!(s[0].ft_db.unwrap().0, -5.0);
        assert!(s[1].ft_db.is_none());
        assert_eq!(stats(&qs, "MY_ANTENNA", "40m", None).len(), 1);
    }
}

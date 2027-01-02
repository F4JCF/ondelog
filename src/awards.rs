//! Suivi des diplômes (DXCC, WAS, IOTA, DDFM, départements) bande par bande : ce qui est contacté,
//! confirmé, et ce qui manque. Sert aussi aux alertes DX (entité manquante).
use crate::db::Qso;
use crate::dxcc;
use std::collections::BTreeMap;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Track {
    #[default]
    Dxcc,
    Was,
    Iota,
    Ddfm,
    Dep,
}

pub const TRACKS: [Track; 5] = [Track::Dxcc, Track::Was, Track::Iota, Track::Ddfm, Track::Dep];

impl Track {
    pub fn label(self) -> &'static str {
        match self {
            Track::Dxcc => "DXCC (entités)",
            Track::Was => "WAS (États des USA)",
            Track::Iota => "IOTA (îles)",
            Track::Ddfm => "DDFM (départements métropolitains)",
            Track::Dep => "Départements (métropole et outre-mer)",
        }
    }
    pub fn short(self) -> &'static str {
        match self {
            Track::Dxcc => "DXCC",
            Track::Was => "WAS",
            Track::Iota => "IOTA",
            Track::Ddfm => "DDFM",
            Track::Dep => "DEP",
        }
    }
}

/// Bandes suivies (colonnes), de la plus basse à la plus haute
pub const BANDS: &[&str] = &[
    "160m", "80m", "60m", "40m", "30m", "20m", "17m", "15m", "12m", "10m", "6m", "4m", "2m", "70cm", "23cm",
];

/// Familles de modes pour le filtre
pub const MODE_FILTERS: &[&str] = &["Tous modes", "CW", "Phonie", "Numérique"];

pub fn mode_family(m: &str) -> &'static str {
    match m.to_uppercase().as_str() {
        "CW" => "CW",
        "SSB" | "USB" | "LSB" | "FM" | "AM" | "DIGITALVOICE" | "DSTAR" | "C4FM" | "DMR" => "Phonie",
        _ => "Numérique",
    }
}

pub const US_STATES: &[(&str, &str)] = &[
    ("AL", "Alabama"), ("AK", "Alaska"), ("AZ", "Arizona"), ("AR", "Arkansas"), ("CA", "Californie"),
    ("CO", "Colorado"), ("CT", "Connecticut"), ("DE", "Delaware"), ("FL", "Floride"), ("GA", "Géorgie"),
    ("HI", "Hawaï"), ("ID", "Idaho"), ("IL", "Illinois"), ("IN", "Indiana"), ("IA", "Iowa"),
    ("KS", "Kansas"), ("KY", "Kentucky"), ("LA", "Louisiane"), ("ME", "Maine"), ("MD", "Maryland"),
    ("MA", "Massachusetts"), ("MI", "Michigan"), ("MN", "Minnesota"), ("MS", "Mississippi"), ("MO", "Missouri"),
    ("MT", "Montana"), ("NE", "Nebraska"), ("NV", "Nevada"), ("NH", "New Hampshire"), ("NJ", "New Jersey"),
    ("NM", "Nouveau-Mexique"), ("NY", "New York"), ("NC", "Caroline du Nord"), ("ND", "Dakota du Nord"), ("OH", "Ohio"),
    ("OK", "Oklahoma"), ("OR", "Oregon"), ("PA", "Pennsylvanie"), ("RI", "Rhode Island"), ("SC", "Caroline du Sud"),
    ("SD", "Dakota du Sud"), ("TN", "Tennessee"), ("TX", "Texas"), ("UT", "Utah"), ("VT", "Vermont"),
    ("VA", "Virginie"), ("WA", "Washington"), ("WV", "Virginie-Occidentale"), ("WI", "Wisconsin"), ("WY", "Wyoming"),
];

pub const DEPARTEMENTS: &[(&str, &str)] = &[
    ("01", "Ain"), ("02", "Aisne"), ("03", "Allier"), ("04", "Alpes-de-Haute-Provence"), ("05", "Hautes-Alpes"),
    ("06", "Alpes-Maritimes"), ("07", "Ardèche"), ("08", "Ardennes"), ("09", "Ariège"), ("10", "Aube"),
    ("11", "Aude"), ("12", "Aveyron"), ("13", "Bouches-du-Rhône"), ("14", "Calvados"), ("15", "Cantal"),
    ("16", "Charente"), ("17", "Charente-Maritime"), ("18", "Cher"), ("19", "Corrèze"), ("2A", "Corse-du-Sud"),
    ("2B", "Haute-Corse"), ("21", "Côte-d'Or"), ("22", "Côtes-d'Armor"), ("23", "Creuse"), ("24", "Dordogne"),
    ("25", "Doubs"), ("26", "Drôme"), ("27", "Eure"), ("28", "Eure-et-Loir"), ("29", "Finistère"),
    ("30", "Gard"), ("31", "Haute-Garonne"), ("32", "Gers"), ("33", "Gironde"), ("34", "Hérault"),
    ("35", "Ille-et-Vilaine"), ("36", "Indre"), ("37", "Indre-et-Loire"), ("38", "Isère"), ("39", "Jura"),
    ("40", "Landes"), ("41", "Loir-et-Cher"), ("42", "Loire"), ("43", "Haute-Loire"), ("44", "Loire-Atlantique"),
    ("45", "Loiret"), ("46", "Lot"), ("47", "Lot-et-Garonne"), ("48", "Lozère"), ("49", "Maine-et-Loire"),
    ("50", "Manche"), ("51", "Marne"), ("52", "Haute-Marne"), ("53", "Mayenne"), ("54", "Meurthe-et-Moselle"),
    ("55", "Meuse"), ("56", "Morbihan"), ("57", "Moselle"), ("58", "Nièvre"), ("59", "Nord"),
    ("60", "Oise"), ("61", "Orne"), ("62", "Pas-de-Calais"), ("63", "Puy-de-Dôme"), ("64", "Pyrénées-Atlantiques"),
    ("65", "Hautes-Pyrénées"), ("66", "Pyrénées-Orientales"), ("67", "Bas-Rhin"), ("68", "Haut-Rhin"), ("69", "Rhône"),
    ("70", "Haute-Saône"), ("71", "Saône-et-Loire"), ("72", "Sarthe"), ("73", "Savoie"), ("74", "Haute-Savoie"),
    ("75", "Paris"), ("76", "Seine-Maritime"), ("77", "Seine-et-Marne"), ("78", "Yvelines"), ("79", "Deux-Sèvres"),
    ("80", "Somme"), ("81", "Tarn"), ("82", "Tarn-et-Garonne"), ("83", "Var"), ("84", "Vaucluse"),
    ("85", "Vendée"), ("86", "Vienne"), ("87", "Haute-Vienne"), ("88", "Vosges"), ("89", "Yonne"),
    ("90", "Territoire de Belfort"), ("91", "Essonne"), ("92", "Hauts-de-Seine"), ("93", "Seine-Saint-Denis"),
    ("94", "Val-de-Marne"), ("95", "Val-d'Oise"),
];

pub const DOM: &[(&str, &str, u32)] = &[
    ("971", "Guadeloupe", 79),
    ("972", "Martinique", 84),
    ("973", "Guyane", 63),
    ("974", "La Réunion", 453),
    ("976", "Mayotte", 169),
];

/// Numéro DXCC du QSO : champ DXCC, sinon déduit de l'indicatif
pub fn qso_dxcc(q: &Qso) -> Option<u32> {
    q.extra
        .get("DXCC")
        .and_then(|d| d.trim().parse().ok())
        .filter(|&d| d > 0)
        .or_else(|| dxcc::lookup(&q.call).map(|e| e.dxcc))
}

/// Code département normalisé (« 6 » -> « 06 », « 2a » -> « 2A », « 20 » refusé : préciser 2A ou 2B)
pub fn norm_dep(s: &str) -> Option<String> {
    let s = s.trim().to_uppercase();
    let s = s.split(|c: char| c == ' ' || c == '-' || c == '/').next().unwrap_or("");
    if s == "2A" || s == "2B" {
        return Some(s.into());
    }
    let n: u32 = s.parse().ok()?;
    match n {
        1..=19 | 21..=95 => Some(format!("{n:02}")),
        971..=974 | 976 => Some(n.to_string()),
        _ => None,
    }
}

/// Département d'après un code postal français (Corse : 20000-20199 = 2A, 20200+ = 2B)
pub fn dep_from_zip(zip: &str) -> Option<String> {
    let z: String = zip.trim().chars().filter(|c| c.is_ascii_digit()).collect();
    if z.len() != 5 {
        return None;
    }
    if let Some(c) = z.strip_prefix("20") {
        return Some(if c.parse::<u32>().ok()? < 200 { "2A" } else { "2B" }.into());
    }
    if z.starts_with("97") {
        return norm_dep(&z[..3]);
    }
    norm_dep(&z[..2])
}

pub fn is_fr(d: u32) -> bool {
    d == 227 || d == 214 || DOM.iter().any(|x| x.2 == d)
}
pub fn is_us(d: u32) -> bool {
    d == 291 || d == 6 || d == 110
}

/// Subdivision (champ ADIF STATE) d'après une fiche de recherche : État pour les USA, département pour la France
pub fn subdivision(dxcc: u32, state: &str, zip: &str) -> Option<String> {
    if is_us(dxcc) {
        let s = state.trim().to_uppercase();
        return US_STATES.iter().any(|(c, _)| *c == s).then_some(s);
    }
    if is_fr(dxcc) {
        if let Some((d, _, _)) = DOM.iter().find(|x| x.2 == dxcc) {
            return Some(d.to_string());
        }
        return dep_from_zip(zip).or_else(|| norm_dep(state));
    }
    None
}

/// Référence IOTA normalisée (« eu5 », « EU-5 » -> « EU-005 »)
pub fn norm_iota(s: &str) -> Option<String> {
    let s = s.trim().to_uppercase().replace([' ', '-'], "");
    if s.len() < 3 || !s.is_ascii() {
        return None;
    }
    let (c, n) = s.split_at(2);
    if !["AF", "AN", "AS", "EU", "NA", "OC", "SA"].contains(&c) {
        return None;
    }
    let n: u32 = n.parse().ok()?;
    Some(format!("{c}-{n:03}"))
}

/// Clé du diplôme pour ce QSO (entité, État, île, département)
pub fn key(t: Track, q: &Qso) -> Option<String> {
    let g = |k: &str| q.extra.get(k).map(|s| s.as_str()).unwrap_or("");
    match t {
        Track::Dxcc => qso_dxcc(q).map(|d| d.to_string()),
        Track::Was => {
            let d = qso_dxcc(q)?;
            subdivision(d, g("STATE"), "").filter(|_| is_us(d))
        }
        Track::Iota => norm_iota(g("IOTA")),
        Track::Ddfm | Track::Dep => {
            let d = qso_dxcc(q)?;
            if !is_fr(d) {
                return None;
            }
            let dep = DOM
                .iter()
                .find(|x| x.2 == d)
                .map(|x| x.0.to_string())
                .or_else(|| norm_dep(g("STATE")))
                .or_else(|| norm_dep(g("CNTY")))?;
            (t == Track::Dep || dep.len() == 2).then_some(dep)
        }
    }
}

/// Confirmations prises en compte
#[derive(Clone, Copy, PartialEq)]
pub struct Confirm {
    pub paper: bool,
    pub lotw: bool,
    pub eqsl: bool,
}

impl Default for Confirm {
    fn default() -> Self {
        Confirm { paper: true, lotw: true, eqsl: false }
    }
}

pub fn confirmed(q: &Qso, c: Confirm) -> bool {
    let y = |k: &str| matches!(q.extra.get(k).map(|s| s.as_str()), Some("Y") | Some("V"));
    (c.paper && y("QSL_RCVD")) || (c.lotw && y("LOTW_QSL_RCVD")) || (c.eqsl && y("EQSL_QSL_RCVD"))
}

/// 0 = rien, 1 = contacté, 2 = confirmé
pub type Status = u8;

#[derive(Default)]
pub struct Matrix {
    /// clé -> bande -> état ; la bande "" = toutes bandes
    pub cells: BTreeMap<String, BTreeMap<String, Status>>,
}

impl Matrix {
    pub fn get(&self, key: &str, band: &str) -> Status {
        self.cells.get(key).and_then(|m| m.get(band)).copied().unwrap_or(0)
    }
    /// (contactés, confirmés) sur une bande ("" = toutes)
    pub fn totals(&self, band: &str) -> (usize, usize) {
        let mut w = 0;
        let mut c = 0;
        for m in self.cells.values() {
            match m.get(band).copied().unwrap_or(0) {
                2 => {
                    w += 1;
                    c += 1
                }
                1 => w += 1,
                _ => {}
            }
        }
        (w, c)
    }
}

pub fn compute(t: Track, qsos: &[Qso], mode: &str, c: Confirm) -> Matrix {
    let mut m = Matrix::default();
    for q in qsos.iter().filter(|q| !q.deleted) {
        if mode != MODE_FILTERS[0] && mode_family(&q.mode) != mode {
            continue;
        }
        let Some(k) = key(t, q) else { continue };
        let st: Status = if confirmed(q, c) { 2 } else { 1 };
        let row = m.cells.entry(k).or_default();
        for b in [q.band.to_lowercase(), String::new()] {
            let e = row.entry(b).or_insert(0);
            *e = (*e).max(st);
        }
    }
    m
}

/// Liste de référence (clé, nom) ; IOTA : îles connues de la base de références si elle est téléchargée
pub fn universe(t: Track, iota: &[(String, String)]) -> Vec<(String, String)> {
    match t {
        Track::Dxcc => {
            let mut v: Vec<_> = dxcc::entities().map(|e| (e.dxcc.to_string(), e.name.clone())).collect();
            v.sort_by(|a, b| a.1.cmp(&b.1));
            v
        }
        Track::Was => US_STATES.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect(),
        Track::Iota => iota.to_vec(),
        Track::Ddfm => DEPARTEMENTS.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect(),
        Track::Dep => DEPARTEMENTS
            .iter()
            .map(|(a, b)| (a.to_string(), b.to_string()))
            .chain(DOM.iter().map(|(a, b, _)| (a.to_string(), b.to_string())))
            .collect(),
    }
}

/// Nom affiché pour une clé absente de la liste de référence
pub fn name_of(t: Track, k: &str) -> String {
    match t {
        Track::Dxcc => k.parse().ok().and_then(dxcc::by_number).map(|e| e.name.clone()).unwrap_or_default(),
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn q(call: &str, band: &str, mode: &str, extra: &[(&str, &str)]) -> Qso {
        let mut q = Qso { call: call.into(), band: band.into(), mode: mode.into(), ..Default::default() };
        for (k, v) in extra {
            q.extra.insert(k.to_string(), v.to_string());
        }
        q
    }
    #[test]
    fn suivi() {
        assert_eq!(dep_from_zip("06000").as_deref(), Some("06"));
        assert_eq!(dep_from_zip("20090").as_deref(), Some("2A"));
        assert_eq!(dep_from_zip("20200").as_deref(), Some("2B"));
        assert_eq!(dep_from_zip("97400").as_deref(), Some("974"));
        assert_eq!(norm_dep("6").as_deref(), Some("06"));
        assert_eq!(norm_dep("20"), None);
        assert_eq!(norm_iota("eu5").as_deref(), Some("EU-005"));
        assert_eq!(norm_iota("NA-110").as_deref(), Some("NA-110"));
        assert_eq!(subdivision(291, "ca", "").as_deref(), Some("CA"));
        assert_eq!(subdivision(79, "", "").as_deref(), Some("971"));
        let log = vec![
            q("F5ABC", "40m", "SSB", &[("STATE", "06"), ("QSL_RCVD", "Y")]),
            q("F6XYZ", "20m", "CW", &[("STATE", "06")]),
            q("FG5AB", "20m", "FT8", &[]),
            q("K1ABC", "20m", "SSB", &[("STATE", "MA"), ("LOTW_QSL_RCVD", "Y")]),
            q("TK5XX", "20m", "SSB", &[("STATE", "2B"), ("IOTA", "eu14")]),
        ];
        let m = compute(Track::Ddfm, &log, "Tous modes", Confirm::default());
        assert_eq!(m.get("06", "40m"), 2);
        assert_eq!(m.get("06", "20m"), 1);
        assert_eq!(m.get("06", ""), 2);
        assert_eq!(m.get("2B", "20m"), 1);
        assert_eq!(m.totals(""), (2, 1));
        assert_eq!(compute(Track::Dep, &log, "Tous modes", Confirm::default()).totals("20m"), (3, 0));
        assert_eq!(compute(Track::Was, &log, "Tous modes", Confirm::default()).get("MA", "20m"), 2);
        assert_eq!(compute(Track::Iota, &log, "Tous modes", Confirm::default()).get("EU-014", "20m"), 1);
        assert_eq!(compute(Track::Dxcc, &log, "CW", Confirm::default()).totals(""), (1, 0));
        assert_eq!(universe(Track::Ddfm, &[]).len(), 96);
        assert_eq!(universe(Track::Dep, &[]).len(), 101);
        assert_eq!(universe(Track::Was, &[]).len(), 50);
    }
}

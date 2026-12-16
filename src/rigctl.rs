//! Commandes de façade du poste réglables par le CAT (gain BF, HF, squelch, filtres, DSP, CW, coupleur…)
//! et menus EX des Yaesu (tableau du FT-991 / FT-991A).

/// Façon de régler une commande
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    /// curseur entre deux bornes
    Level(i32, i32),
    /// marche / arrêt
    Switch,
    /// liste de choix (valeur, libellé)
    Choice(&'static [(i32, &'static str)]),
    /// bouton : un ordre sans état
    Button,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Hash)]
pub enum Ctl {
    Af,
    Rf,
    Sql,
    Preamp,
    Att,
    Agc,
    Nb,
    NbLvl,
    Nr,
    NrLvl,
    Dnf,
    Notch,
    NotchFreq,
    Contour,
    ContourFreq,
    Apf,
    Width,
    Shift,
    Narrow,
    KeySpeed,
    Pitch,
    Keyer,
    BreakIn,
    Tuner,
    TuneStart,
    Lock,
    Rit,
    Xit,
    ClarClear,
    AeqB,
    Swap,
    MemToVfo,
    VfoToMem,
}

const PREAMP_Y: &[(i32, &str)] = &[(0, "IPO (aucun)"), (1, "AMP 1"), (2, "AMP 2")];
const PREAMP_I: &[(i32, &str)] = &[(0, "aucun"), (1, "P.AMP 1"), (2, "P.AMP 2")];
const AGC_Y: &[(i32, &str)] = &[(0, "arrêt"), (1, "rapide"), (2, "moyen"), (3, "lent"), (4, "auto")];
const AGC_I: &[(i32, &str)] = &[(1, "rapide"), (2, "moyen"), (3, "lent")];
const BKIN_I: &[(i32, &str)] = &[(0, "arrêt"), (1, "semi"), (2, "total (QSK)")];

/// Yaesu (texte) : lecture « read », réponse commençant par read sans « ; », écriture prefix + valeur sur
/// `digits` caractères (signe compris si signed) ; digits 0 : ordre fixe (prefix seul)
pub struct YSpec {
    pub read: Option<&'static str>,
    pub prefix: &'static str,
    pub digits: usize,
    pub signed: bool,
}

const fn y(read: &'static str, prefix: &'static str, digits: usize) -> Option<YSpec> {
    Some(YSpec { read: Some(read), prefix, digits, signed: false })
}
const fn yb(cmd: &'static str) -> Option<YSpec> {
    Some(YSpec { read: None, prefix: cmd, digits: 0, signed: false })
}

/// Icom (CI-V)
pub enum ISpec {
    /// 14 xx : niveau 0-255 en BCD
    Level(u8),
    /// 16 xx : fonction (valeur sur un octet)
    Func(u8),
    /// 11 : atténuateur (00 ou 20 dB)
    Att,
    /// 1C 01 : coupleur (0 arrêt, 1 marche, 2 accord)
    Tuner,
    /// ordre fixe
    Fixed(&'static [u8]),
}

impl Ctl {
    pub const ALL: [Ctl; 33] = [
        Ctl::Af,
        Ctl::Rf,
        Ctl::Sql,
        Ctl::Preamp,
        Ctl::Att,
        Ctl::Agc,
        Ctl::Nb,
        Ctl::NbLvl,
        Ctl::Nr,
        Ctl::NrLvl,
        Ctl::Dnf,
        Ctl::Notch,
        Ctl::NotchFreq,
        Ctl::Contour,
        Ctl::ContourFreq,
        Ctl::Apf,
        Ctl::Width,
        Ctl::Shift,
        Ctl::Narrow,
        Ctl::KeySpeed,
        Ctl::Pitch,
        Ctl::Keyer,
        Ctl::BreakIn,
        Ctl::Tuner,
        Ctl::TuneStart,
        Ctl::Lock,
        Ctl::Rit,
        Ctl::Xit,
        Ctl::ClarClear,
        Ctl::AeqB,
        Ctl::Swap,
        Ctl::MemToVfo,
        Ctl::VfoToMem,
    ];

    pub fn key(self) -> String {
        format!("{self:?}").to_lowercase()
    }
    pub fn from_key(k: &str) -> Option<Ctl> {
        Ctl::ALL.iter().copied().find(|c| c.key() == k)
    }

    pub fn label(self) -> &'static str {
        match self {
            Ctl::Af => "Volume (gain BF)",
            Ctl::Rf => "Gain HF",
            Ctl::Sql => "Squelch",
            Ctl::Preamp => "Préampli",
            Ctl::Att => "Atténuateur",
            Ctl::Agc => "AGC",
            Ctl::Nb => "Noise blanker (NB)",
            Ctl::NbLvl => "Niveau du NB",
            Ctl::Nr => "Réducteur de bruit (DNR)",
            Ctl::NrLvl => "Niveau du DNR",
            Ctl::Dnf => "Notch automatique (DNF)",
            Ctl::Notch => "Notch manuel",
            Ctl::NotchFreq => "Fréquence du notch",
            Ctl::Contour => "Contour",
            Ctl::ContourFreq => "Fréquence du contour",
            Ctl::Apf => "Filtre audio de crête (APF)",
            Ctl::Width => "Largeur du filtre",
            Ctl::Shift => "Décalage FI (shift)",
            Ctl::Narrow => "Filtre étroit (NAR)",
            Ctl::KeySpeed => "Vitesse du manipulateur",
            Ctl::Pitch => "Tonalité CW",
            Ctl::Keyer => "Manipulateur électronique",
            Ctl::BreakIn => "Break-in",
            Ctl::Tuner => "Coupleur d'antenne",
            Ctl::TuneStart => "Lancer l'accord du coupleur",
            Ctl::Lock => "Verrouillage du bouton",
            Ctl::Rit => "Clarifier RX (RIT)",
            Ctl::Xit => "Clarifier TX (XIT)",
            Ctl::ClarClear => "Remettre le clarifier à zéro",
            Ctl::AeqB => "VFO A → VFO B",
            Ctl::Swap => "Échanger VFO A et B",
            Ctl::MemToVfo => "Mémoire → VFO",
            Ctl::VfoToMem => "VFO → mémoire en cours",
        }
    }

    pub fn group(self) -> &'static str {
        match self {
            Ctl::Af | Ctl::Rf | Ctl::Sql | Ctl::Preamp | Ctl::Att | Ctl::Agc => "Réception",
            Ctl::Nb | Ctl::NbLvl | Ctl::Nr | Ctl::NrLvl | Ctl::Dnf | Ctl::Notch | Ctl::NotchFreq => "Réduction du bruit",
            Ctl::Contour | Ctl::ContourFreq | Ctl::Apf | Ctl::Width | Ctl::Shift | Ctl::Narrow => "Filtres",
            Ctl::KeySpeed | Ctl::Pitch | Ctl::Keyer | Ctl::BreakIn => "CW",
            _ => "Coupleur, clarifier et VFO",
        }
    }

    pub fn kind(self, icom: bool) -> Kind {
        match self {
            Ctl::Af | Ctl::Rf => Kind::Level(0, 255),
            Ctl::Sql => Kind::Level(0, if icom { 255 } else { 100 }),
            Ctl::Preamp => Kind::Choice(if icom { PREAMP_I } else { PREAMP_Y }),
            Ctl::Agc => Kind::Choice(if icom { AGC_I } else { AGC_Y }),
            Ctl::NbLvl => Kind::Level(0, if icom { 255 } else { 10 }),
            Ctl::NrLvl => Kind::Level(if icom { 0 } else { 1 }, if icom { 255 } else { 15 }),
            Ctl::NotchFreq => Kind::Level(1, 320),
            Ctl::ContourFreq => Kind::Level(10, 3200),
            Ctl::Width => Kind::Level(0, 21),
            Ctl::Shift => Kind::Level(-1200, 1200),
            Ctl::KeySpeed => Kind::Level(if icom { 0 } else { 4 }, if icom { 255 } else { 60 }),
            Ctl::Pitch => Kind::Level(0, if icom { 255 } else { 75 }),
            Ctl::BreakIn if icom => Kind::Choice(BKIN_I),
            Ctl::TuneStart | Ctl::ClarClear | Ctl::AeqB | Ctl::Swap | Ctl::MemToVfo | Ctl::VfoToMem => Kind::Button,
            _ => Kind::Switch,
        }
    }

    /// Valeur affichée à côté du curseur
    pub fn show(self, v: i32, icom: bool) -> String {
        match self {
            Ctl::NotchFreq => format!("{} Hz", v * 10),
            Ctl::ContourFreq => format!("{v} Hz"),
            Ctl::Shift => format!("{v:+} Hz"),
            Ctl::KeySpeed if !icom => format!("{v} wpm"),
            Ctl::Pitch if !icom => format!("{} Hz", 300 + v * 10),
            Ctl::Af | Ctl::Rf => format!("{} %", (v * 100 + 127) / 255),
            _ if icom && matches!(self.kind(true), Kind::Level(0, 255)) => format!("{} %", (v * 100 + 127) / 255),
            _ => v.to_string(),
        }
    }

    /// Yaesu récents (FT-991A ; la plupart valent aussi pour FT-891, FTDX10, FTDX101, FT-710)
    pub fn yaesu(self) -> Option<YSpec> {
        match self {
            Ctl::Af => y("AG0;", "AG0", 3),
            Ctl::Rf => y("RG0;", "RG0", 3),
            Ctl::Sql => y("SQ0;", "SQ0", 3),
            Ctl::Preamp => y("PA0;", "PA0", 1),
            Ctl::Att => y("RA0;", "RA0", 1),
            Ctl::Agc => y("GT0;", "GT0", 1),
            Ctl::Nb => y("NB0;", "NB0", 1),
            Ctl::NbLvl => y("EX025;", "EX025", 2),
            Ctl::Nr => y("NR0;", "NR0", 1),
            Ctl::NrLvl => y("RL0;", "RL0", 2),
            Ctl::Dnf => y("BC0;", "BC0", 1),
            Ctl::Notch => y("BP00;", "BP00", 3),
            Ctl::NotchFreq => y("BP01;", "BP01", 3),
            Ctl::Contour => y("CO00;", "CO00", 4),
            Ctl::ContourFreq => y("CO01;", "CO01", 4),
            Ctl::Apf => y("CO02;", "CO02", 4),
            Ctl::Width => y("SH0;", "SH0", 2),
            Ctl::Shift => Some(YSpec { read: Some("IS0;"), prefix: "IS0", digits: 5, signed: true }),
            Ctl::Narrow => y("NA0;", "NA0", 1),
            Ctl::KeySpeed => y("KS;", "KS", 3),
            Ctl::Pitch => y("KP;", "KP", 2),
            Ctl::Keyer => y("KR;", "KR", 1),
            Ctl::BreakIn => y("BI;", "BI", 1),
            Ctl::Tuner => y("AC;", "AC00", 1),
            Ctl::TuneStart => yb("AC002;"),
            Ctl::Lock => y("LK;", "LK", 1),
            Ctl::Rit => y("RT;", "RT", 1),
            Ctl::Xit => y("XT;", "XT", 1),
            Ctl::ClarClear => yb("RC;"),
            Ctl::AeqB => yb("AB;"),
            Ctl::Swap => yb("SV;"),
            Ctl::MemToVfo => yb("MA;"),
            Ctl::VfoToMem => yb("AM;"),
        }
    }

    /// Icom (IC-7300, IC-705, IC-9700… : commandes communes)
    pub fn icom(self) -> Option<ISpec> {
        match self {
            Ctl::Af => Some(ISpec::Level(0x01)),
            Ctl::Rf => Some(ISpec::Level(0x02)),
            Ctl::Sql => Some(ISpec::Level(0x03)),
            Ctl::NrLvl => Some(ISpec::Level(0x06)),
            Ctl::Pitch => Some(ISpec::Level(0x09)),
            Ctl::KeySpeed => Some(ISpec::Level(0x0C)),
            Ctl::NbLvl => Some(ISpec::Level(0x12)),
            Ctl::Preamp => Some(ISpec::Func(0x02)),
            Ctl::Agc => Some(ISpec::Func(0x12)),
            Ctl::Nb => Some(ISpec::Func(0x22)),
            Ctl::Nr => Some(ISpec::Func(0x40)),
            Ctl::Dnf => Some(ISpec::Func(0x41)),
            Ctl::BreakIn => Some(ISpec::Func(0x47)),
            Ctl::Notch => Some(ISpec::Func(0x48)),
            Ctl::Lock => Some(ISpec::Func(0x50)),
            Ctl::Att => Some(ISpec::Att),
            Ctl::Tuner => Some(ISpec::Tuner),
            Ctl::TuneStart => Some(ISpec::Fixed(&[0x1C, 0x01, 0x02])),
            Ctl::AeqB => Some(ISpec::Fixed(&[0x07, 0xA0])),
            Ctl::Swap => Some(ISpec::Fixed(&[0x07, 0xB0])),
            Ctl::MemToVfo => Some(ISpec::Fixed(&[0x0A])),
            Ctl::VfoToMem => Some(ISpec::Fixed(&[0x09])),
            _ => None,
        }
    }

    /// rigctld : (niveau ou fonction Hamlib, est une fonction) ; niveaux ramenés à 0-255
    pub fn hamlib(self) -> Option<(&'static str, bool)> {
        match self {
            Ctl::Af => Some(("AF", false)),
            Ctl::Rf => Some(("RF", false)),
            Ctl::Nb => Some(("NB", true)),
            Ctl::Nr => Some(("NR", true)),
            Ctl::Dnf => Some(("ANF", true)),
            Ctl::Lock => Some(("LOCK", true)),
            Ctl::Tuner => Some(("TUNER", true)),
            _ => None,
        }
    }
}

/// Valeur Yaesu formatée sur `digits` caractères
pub fn yfmt(v: i32, digits: usize, signed: bool) -> String {
    if signed {
        let s = if v < 0 { '-' } else { '+' };
        format!("{s}{:0w$}", v.unsigned_abs(), w = digits.saturating_sub(1))
    } else {
        format!("{:0w$}", v.max(0), w = digits)
    }
}

/// Valeur lue dans une réponse Yaesu « AG0123 » après « AG0 »
pub fn yparse(reply: &str, prefix: &str, digits: usize) -> Option<i32> {
    let t = reply.strip_prefix(prefix)?;
    let t: String = t.chars().take(digits.max(1)).collect();
    t.trim().trim_start_matches('+').parse().ok()
}

// ------------------------------------------------------------------ menus EX

#[derive(Clone, Debug, PartialEq)]
pub enum MKind {
    Choice(Vec<(String, String)>),
    Num { lo: i64, hi: i64, step: i64, unit: String, div: i64 },
    Text,
    ReadOnly,
}

#[derive(Clone, Debug)]
pub struct MenuItem {
    pub num: u16,
    pub digits: usize,
    pub signed: bool,
    pub name: String,
    pub group: String,
    pub fr: String,
    pub kind: MKind,
}

impl MenuItem {
    /// Valeur brute (telle qu'envoyée au poste) d'un nombre
    pub fn raw_of(&self, v: i64) -> String {
        if self.signed {
            yfmt(v as i32, self.digits, true)
        } else {
            format!("{:0w$}", v.max(0), w = self.digits)
        }
    }
    pub fn num_of(&self, raw: &str) -> Option<i64> {
        raw.trim().trim_start_matches('+').parse().ok()
    }
    /// Valeur lisible
    pub fn show(&self, raw: &str) -> String {
        match &self.kind {
            MKind::Choice(o) => o.iter().find(|(k, _)| k == raw).map(|(_, l)| l.clone()).unwrap_or_else(|| format!("? ({raw})")),
            MKind::Num { unit, div, .. } => match self.num_of(raw) {
                Some(v) if *div > 1 => format!("{} {unit}", format!("{:.1}", v as f64 / *div as f64).replace('.', crate::i18n::comma())).trim().to_string(),
                Some(v) => format!("{v} {unit}").trim().to_string(),
                None => raw.to_string(),
            },
            _ => raw.to_string(),
        }
    }
}

/// Menus EX d'un modèle (vide : pas de tableau pour ce poste)
pub fn menus(model: &str) -> &'static [MenuItem] {
    static FT991: std::sync::OnceLock<Vec<MenuItem>> = std::sync::OnceLock::new();
    match model {
        "ft991" => FT991.get_or_init(|| parse_menu(include_str!("../assets/ft991_menu.tsv"))),
        _ => &[],
    }
}

fn parse_menu(src: &str) -> Vec<MenuItem> {
    let mut v = vec![];
    for l in src.lines() {
        if l.starts_with('#') || l.trim().is_empty() {
            continue;
        }
        let f: Vec<&str> = l.split('\t').collect();
        if f.len() < 7 {
            continue;
        }
        let num = f[0].parse().unwrap_or(0);
        let digits = f[1].parse().unwrap_or(0);
        let mut signed = false;
        let kind = match f[2] {
            "enum" => MKind::Choice(
                f[6].split('|').filter_map(|o| o.split_once('=')).map(|(a, b)| (a.to_string(), b.to_string())).collect(),
            ),
            "num" | "signed" => {
                signed = f[2] == "signed";
                let p: Vec<&str> = f[6].split('|').collect();
                let n = |i: usize, d: i64| p.get(i).and_then(|x| x.parse().ok()).unwrap_or(d);
                MKind::Num { lo: n(0, 0), hi: n(1, 100), step: n(2, 1).max(1), unit: p.get(3).unwrap_or(&"").to_string(), div: n(4, 1).max(1) }
            }
            "ro" => MKind::ReadOnly,
            _ => MKind::Text,
        };
        v.push(MenuItem { num, digits, signed, name: f[3].into(), group: f[4].into(), fr: f[5].into(), kind });
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn menu_ft991() {
        let m = menus("ft991");
        assert_eq!(m.len(), 153);
        assert!(m.iter().enumerate().all(|(i, x)| x.num as usize == i + 1));
        // 072 DATA PORT SELECT : choix
        let dp = &m[71];
        assert!(matches!(&dp.kind, MKind::Choice(o) if o.len() == 2));
        // 064 : signé sur 5 caractères
        assert_eq!(m[63].raw_of(-300), "-0300");
        assert_eq!(m[63].raw_of(250), "+0250");
        assert_eq!(m[0].raw_of(500), "0500");
        assert_eq!(m[13].show("30"), "3,0");
        assert_eq!(m[40].show("03"), "200 Hz");
        // toutes les valeurs de choix ont la bonne largeur
        for x in m {
            if let MKind::Choice(o) = &x.kind {
                assert!(o.iter().all(|(k, _)| k.len() == x.digits), "menu {}", x.num);
            }
        }
    }
    #[test]
    fn y_format() {
        assert_eq!(yfmt(-120, 5, true), "-0120");
        assert_eq!(yfmt(5, 3, false), "005");
        assert_eq!(yparse("IS0+0100", "IS0", 5), Some(100));
        assert_eq!(yparse("IS0-0020", "IS0", 5), Some(-20));
        assert_eq!(yparse("CO000001", "CO00", 4), Some(1));
        assert_eq!(yparse("AC001", "AC", 3), Some(1));
    }
}

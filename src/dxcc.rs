//! Pays DXCC à partir de l'indicatif (préfixe le plus long) et drapeaux.
use std::collections::HashMap;
use std::sync::OnceLock;

pub struct Entity {
    pub dxcc: u32,
    pub name: String,
    pub flag: i32,
    pub continent: String,
    pub cq: String,
}

struct Table {
    entities: Vec<Entity>,
    prefixes: HashMap<String, usize>,
    max_len: usize,
}

static TABLE: OnceLock<Table> = OnceLock::new();
pub const FLAGS_PNG: &[u8] = include_bytes!("../assets/flags.png");
pub const FLAG_W: f32 = 32.0;
pub const FLAG_H: f32 = 24.0;
const FLAG_COLS: usize = 16;

fn table() -> &'static Table {
    TABLE.get_or_init(|| {
        let mut entities = vec![];
        let mut prefixes = HashMap::new();
        let mut max_len = 0;
        for line in include_str!("../assets/dxcc.tsv").lines() {
            let f: Vec<&str> = line.split('\t').collect();
            if f.len() < 7 {
                continue;
            }
            let idx = entities.len();
            entities.push(Entity {
                dxcc: f[0].parse().unwrap_or(0),
                name: f[1].to_string(),
                flag: f[3].parse().unwrap_or(-1),
                continent: f[4].to_string(),
                cq: f[5].to_string(),
            });
            for p in f[6].split(',').filter(|p| !p.is_empty()) {
                max_len = max_len.max(p.len());
                prefixes.entry(p.to_string()).or_insert(idx);
            }
        }
        Table {
            entities,
            prefixes,
            max_len,
        }
    })
}

/// Partie de l'indicatif qui détermine le pays : "EA/F4ABC" -> "EA", "F4ABC/P" -> "F4ABC", "F4ABC/EA8" -> "EA8"
fn base_call(call: &str) -> Option<String> {
    let c = call.trim().to_uppercase();
    let parts: Vec<&str> = c.split('/').filter(|p| !p.is_empty()).collect();
    let ignore = |p: &str| {
        matches!(p, "P" | "M" | "A" | "B" | "QRP" | "LH" | "J" | "R")
            || (p.len() == 1 && p.chars().all(|x| x.is_ascii_digit()))
    };
    match parts.as_slice() {
        [] => None,
        [a] => Some(a.to_string()),
        [.., last] if *last == "MM" || *last == "AM" => None,
        [a, b, ..] => {
            let (a, b) = (*a, *b);
            if ignore(b) {
                Some(a.to_string())
            } else if ignore(a) {
                Some(b.to_string())
            } else if a.len() <= b.len() {
                Some(a.to_string())
            } else {
                Some(b.to_string())
            }
        }
    }
}

pub fn lookup(call: &str) -> Option<&'static Entity> {
    let t = table();
    let base = base_call(call)?;
    let n = base.len().min(t.max_len);
    for l in (1..=n).rev() {
        if let Some(&i) = base.get(..l).and_then(|b| t.prefixes.get(b)) {
            return Some(&t.entities[i]);
        }
    }
    None
}

/// Position approximative (latitude, longitude) d'une entité DXCC (centre du pays, d'après cty.dat)
pub fn position(dxcc: u32) -> Option<(f64, f64)> {
    static POS: OnceLock<HashMap<u32, (f64, f64)>> = OnceLock::new();
    POS.get_or_init(|| {
        include_str!("../assets/dxcc_pos.tsv")
            .lines()
            .filter_map(|l| {
                let mut f = l.split('\t');
                Some((f.next()?.parse().ok()?, (f.next()?.parse().ok()?, f.next()?.parse().ok()?)))
            })
            .collect()
    })
    .get(&dxcc)
    .copied()
}

/// Coordonnées UV du drapeau dans l'atlas (largeur, hauteur de l'atlas en pixels)
pub fn flag_uv(slot: i32, atlas_w: f32, atlas_h: f32) -> Option<eframe::egui::Rect> {
    if slot < 0 {
        return None;
    }
    let s = slot as usize;
    let x = (s % FLAG_COLS) as f32 * FLAG_W;
    let y = (s / FLAG_COLS) as f32 * FLAG_H;
    Some(eframe::egui::Rect::from_min_max(
        eframe::egui::pos2(x / atlas_w, y / atlas_h),
        eframe::egui::pos2((x + FLAG_W) / atlas_w, (y + FLAG_H) / atlas_h),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn prefixes() {
        let n = |c: &str| lookup(c).map(|e| e.name.clone()).unwrap_or_default();
        assert_eq!(n("F4JCF"), "France");
        assert_eq!(n("F4JCF/P"), "France");
        assert_eq!(n("EA/F4JCF"), "Spain");
        assert_eq!(n("EA8ABC"), "Canary Islands");
        assert_eq!(n("TK5XX"), "Corsica");
        assert_eq!(n("FG5AB"), "Guadeloupe");
        assert_eq!(n("DL1ABC"), "Germany");
        assert_eq!(n("K1ABC"), "United States of America");
        assert_eq!(n("KH6XX"), "Hawaii");
        assert_eq!(n("GM3ABC"), "Scotland");
        assert_eq!(n("JA1XYZ"), "Japan");
        assert!(lookup("F4JCF/MM").is_none());
        assert!(lookup("F4JCF").unwrap().flag >= 0);
    }
}

pub fn count() -> usize {
    table().entities.len()
}

/// Toutes les entités DXCC connues (liste de référence du suivi des diplômes)
pub fn entities() -> impl Iterator<Item = &'static Entity> {
    table().entities.iter()
}

/// Code ISO du pays (minuscules) d'une entité DXCC, d'après la table des drapeaux
pub fn iso(n: u32) -> Option<&'static str> {
    static ISO: OnceLock<HashMap<u32, &'static str>> = OnceLock::new();
    ISO.get_or_init(|| {
        include_str!("../assets/dxcc.tsv")
            .lines()
            .filter_map(|l| {
                let f: Vec<&'static str> = l.split('\t').collect();
                Some((f.first()?.parse().ok()?, *f.get(2)?))
            })
            .filter(|x: &(u32, &str)| !x.1.is_empty())
            .collect()
    })
    .get(&n)
    .copied()
}

/// Entité principale d'un code ISO (celle qui a le plus de préfixes : 291 États-Unis plutôt que l'Alaska)
pub fn main_of_iso(iso: &str) -> Option<u32> {
    static MAIN: OnceLock<HashMap<&'static str, (u32, usize)>> = OnceLock::new();
    MAIN.get_or_init(|| {
        let mut m: HashMap<&'static str, (u32, usize)> = HashMap::new();
        for l in include_str!("../assets/dxcc.tsv").lines() {
            let f: Vec<&'static str> = l.split('\t').collect();
            let (Some(n), Some(iso), Some(p)) = (f.first().and_then(|x| x.parse::<u32>().ok()), f.get(2), f.get(6)) else { continue };
            let c = p.split(',').count();
            if !iso.is_empty() && m.get(iso).map(|x| c > x.1).unwrap_or(true) {
                m.insert(iso, (n, c));
            }
        }
        m
    })
    .get(iso)
    .map(|x| x.0)
}

/// Entité par son numéro DXCC
pub fn by_number(n: u32) -> Option<&'static Entity> {
    table().entities.iter().find(|e| e.dxcc == n)
}

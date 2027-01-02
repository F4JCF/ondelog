//! Programmes d'activation (POTA, WWFF, SOTA…) : listes de références hors ligne, saisie abrégée,
//! champs ADIF. Les listes et leurs sources reprennent celles de JCF Portable (F4JCF).
use rusqlite::{params, Connection};
use std::io::Read;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

pub struct Program {
    pub key: &'static str,
    pub label: &'static str,
    /// liste CSV téléchargeable (vide : saisie manuelle ou import CSV)
    pub url: &'static str,
    pub skip_lines: usize,
    /// nombre de QSO pour valider une activation (0 : pas de seuil)
    pub threshold: u32,
    pub kind: &'static str,
    pub example: &'static str,
    pub width: usize,
    pub note: &'static str,
}

const fn p(
    key: &'static str,
    label: &'static str,
    url: &'static str,
    skip_lines: usize,
    threshold: u32,
    kind: &'static str,
    example: &'static str,
    width: usize,
    note: &'static str,
) -> Program {
    Program {
        key,
        label,
        url,
        skip_lines,
        threshold,
        kind,
        example,
        width,
        note,
    }
}

pub const PROGRAMS: &[Program] = &[
    p(
        "POTA",
        "POTA — Parks On The Air",
        "https://pota.app/all_parks_ext.csv",
        0,
        10,
        "Parc",
        "FR-0123",
        4,
        "",
    ),
    p(
        "WWFF",
        "WWFF — World Wide Flora & Fauna",
        "https://wwff.co/wwff-data/wwff_directory.csv",
        0,
        44,
        "Parc",
        "FFF-0123",
        4,
        "",
    ),
    p(
        "SOTA",
        "SOTA — Summits On The Air",
        "https://www.sotadata.org.uk/summitslist.csv",
        1,
        4,
        "Sommet",
        "F/AM-468",
        3,
        "",
    ),
    p(
        "GMA",
        "GMA — Global Mountain Activity",
        "https://www.cqgma.org/download/summits.csv",
        1,
        4,
        "Référence",
        "F/AM-468",
        3,
        "",
    ),
    p(
        "WWBOTA",
        "WWBOTA — World Wide Bunkers On The Air",
        "https://api.wwbota.org/bunkers/?format=CSV",
        0,
        10,
        "Bunker",
        "B/F-0001",
        4,
        "",
    ),
    p(
        "PARC",
        "PARC — Protected Area Radio Community",
        "parc",
        0,
        10,
        "Parc",
        "FR-0001",
        4,
        "clé API personnelle (parc-community.com)",
    ),
    p(
        "DFCF",
        "DFCF — Diplôme des Forts et Châteaux de France",
        "",
        0,
        100,
        "Château",
        "06-001",
        3,
        "100 QSO en HF pour une 1re activation (50 ensuite), 25 en VHF ; 500 m autour du château",
    ),
    p(
        "DMF",
        "DMF — Diplôme des Moulins de France",
        "",
        0,
        100,
        "Moulin",
        "06-001",
        3,
        "100 QSO en HF pour une 1re activation (50 ensuite), 25 en VHF ; 500 m autour du moulin",
    ),
    p(
        "DPLF",
        "DPLF — Diplôme des phares de France (WLOTA)",
        "",
        0,
        0,
        "Phare",
        "référence DPLF",
        3,
        "",
    ),
    p(
        "IOTA",
        "IOTA — Islands On The Air",
        "",
        0,
        0,
        "Île",
        "EU-005",
        3,
        "",
    ),
    p(
        "ARLHS",
        "ARLHS — Amateur Radio Lighthouse Society",
        "",
        0,
        0,
        "Phare",
        "FRA-001",
        3,
        "",
    ),
    p(
        "WCA",
        "WCA — World Castles Award (COTA)",
        "",
        0,
        50,
        "Château",
        "F-06170",
        5,
        "50 QSO ; 1000 m autour du château",
    ),
];

pub fn program(key: &str) -> Option<&'static Program> {
    PROGRAMS.iter().find(|p| p.key == key)
}

#[derive(Clone, Debug, Default)]
pub struct RefInfo {
    #[allow(dead_code)]
    pub program: String,
    pub reference: String,
    pub name: String,
    pub grid: String,
    pub lat: Option<f64>,
    pub lon: Option<f64>,
}

impl RefInfo {
    pub fn label(&self) -> String {
        if self.name.is_empty() {
            self.reference.clone()
        } else {
            format!("{} — {}", self.reference, self.name)
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Base locale des références (fichier à part, non synchronisé : il se retélécharge)
// ---------------------------------------------------------------------------------------------

pub struct RefDb {
    conn: Connection,
}

pub fn db_path() -> PathBuf {
    crate::settings::data_dir().join("references.sqlite")
}

/// minuscules sans accents, pour chercher dans les noms
fn fold(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .map(|c| match c {
            'à' | 'â' | 'ä' | 'á' | 'ã' | 'å' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'î' | 'ï' | 'í' | 'ì' => 'i',
            'ô' | 'ö' | 'ó' | 'ò' | 'õ' => 'o',
            'û' | 'ü' | 'ú' | 'ù' => 'u',
            'ç' => 'c',
            'ñ' => 'n',
            'ÿ' => 'y',
            c => c,
        })
        .collect()
}

fn norm(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect::<String>()
        .to_uppercase()
}

impl RefDb {
    pub fn open() -> rusqlite::Result<RefDb> {
        Self::open_at(&db_path())
    }
    pub fn open_at(path: &std::path::Path) -> rusqlite::Result<RefDb> {
        let conn = Connection::open(path)?;
        conn.busy_timeout(std::time::Duration::from_secs(10))?;
        conn.execute_batch(
            "PRAGMA journal_mode=WAL;
             CREATE TABLE IF NOT EXISTS refs (
                program TEXT NOT NULL, ref TEXT NOT NULL, norm TEXT NOT NULL, name TEXT NOT NULL DEFAULT '',
                grid TEXT NOT NULL DEFAULT '', lat REAL, lon REAL, fold TEXT NOT NULL DEFAULT '', PRIMARY KEY(program, ref));
             CREATE INDEX IF NOT EXISTS refs_norm ON refs(program, norm);
             CREATE TABLE IF NOT EXISTS meta (k TEXT PRIMARY KEY, v TEXT NOT NULL);",
        )?;
        Ok(RefDb { conn })
    }

    pub fn count(&self, program: &str) -> usize {
        self.conn
            .query_row(
                "SELECT COUNT(*) FROM refs WHERE program=?1",
                [program],
                |r| r.get::<_, i64>(0),
            )
            .unwrap_or(0) as usize
    }

    pub fn updated(&self, program: &str) -> Option<String> {
        self.conn
            .query_row(
                "SELECT v FROM meta WHERE k=?1",
                [format!("updated_{program}")],
                |r| r.get(0),
            )
            .ok()
    }

    pub fn replace(
        &mut self,
        program: &str,
        rows: impl Iterator<Item = RefInfo>,
    ) -> rusqlite::Result<usize> {
        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM refs WHERE program=?1", [program])?;
        let mut n = 0;
        {
            let mut st = tx.prepare("INSERT OR REPLACE INTO refs(program,ref,norm,name,grid,lat,lon,fold) VALUES(?1,?2,?3,?4,?5,?6,?7,?8)")?;
            for r in rows {
                st.execute(params![
                    program,
                    r.reference,
                    norm(&r.reference),
                    r.name,
                    r.grid,
                    r.lat,
                    r.lon,
                    fold(&r.name)
                ])?;
                n += 1;
            }
        }
        tx.execute(
            "INSERT OR REPLACE INTO meta(k,v) VALUES(?1,?2)",
            params![
                format!("updated_{program}"),
                chrono::Local::now().format("%d/%m/%Y %H:%M").to_string()
            ],
        )?;
        tx.commit()?;
        Ok(n)
    }

    fn row(r: &rusqlite::Row) -> rusqlite::Result<RefInfo> {
        Ok(RefInfo {
            program: r.get(0)?,
            reference: r.get(1)?,
            name: r.get(2)?,
            grid: r.get(3)?,
            lat: r.get(4)?,
            lon: r.get(5)?,
        })
    }

    pub fn find(&self, program: &str, reference: &str) -> Option<RefInfo> {
        self.conn
            .query_row(
                "SELECT program,ref,name,grid,lat,lon FROM refs WHERE program=?1 AND norm=?2",
                params![program, norm(reference)],
                Self::row,
            )
            .ok()
    }

    /// Références les plus proches d'un point (programmes à activation : POTA, SOTA, WWFF…), avec la distance en km.
    /// Cherche d'abord à ±0,5° puis élargit jusqu'à ±3°.
    pub fn nearest(&self, lat: f64, lon: f64, limit: usize) -> Vec<(RefInfo, f64)> {
        let progs: Vec<&str> = PROGRAMS.iter().filter(|p| p.threshold > 0).map(|p| p.key).collect();
        for span in [0.5, 1.5, 3.0] {
            let dlon = span / lat.to_radians().cos().abs().max(0.2);
            let mut st = match self.conn.prepare(
                "SELECT program,ref,name,grid,lat,lon FROM refs WHERE lat BETWEEN ?1 AND ?2 AND lon BETWEEN ?3 AND ?4",
            ) {
                Ok(s) => s,
                Err(_) => return vec![],
            };
            let rows = st.query_map(params![lat - span, lat + span, lon - dlon, lon + dlon], Self::row);
            let mut v: Vec<(RefInfo, f64)> = rows
                .map(|it| it.flatten().collect::<Vec<_>>())
                .unwrap_or_default()
                .into_iter()
                .filter(|r| progs.contains(&r.program.as_str()))
                .filter_map(|r| {
                    let (la, lo) = (r.lat?, r.lon?);
                    let d = crate::carte::distance_km((lat, lon), (la, lo));
                    Some((r, d))
                })
                .collect();
            if v.len() >= limit.min(3) || span >= 3.0 {
                v.sort_by(|a, b| a.1.total_cmp(&b.1));
                v.truncate(limit);
                return v;
            }
        }
        vec![]
    }

    /// Recherche par début de référence (sans tirets) ou par mot du nom
    /// Toutes les références d'un programme (référence, nom), triées
    pub fn all(&self, program: &str) -> Vec<(String, String)> {
        let Ok(mut st) = self.conn.prepare("SELECT ref,name FROM refs WHERE program=?1 ORDER BY ref") else {
            return vec![];
        };
        st.query_map(params![program], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
            .map(|it| it.filter_map(|r| r.ok()).collect())
            .unwrap_or_default()
    }

    pub fn search(&self, program: &str, q: &str, limit: usize) -> Vec<RefInfo> {
        let q = q.trim();
        if q.len() < 2 {
            return vec![];
        }
        let n = norm(q);
        let mut st = match self.conn.prepare(
            "SELECT program,ref,name,grid,lat,lon FROM refs WHERE program=?1 AND (norm LIKE ?2 OR fold LIKE ?3) ORDER BY (norm LIKE ?2) DESC, ref LIMIT ?4",
        ) {
            Ok(s) => s,
            Err(_) => return vec![],
        };
        st.query_map(
            params![
                program,
                format!("{n}%"),
                format!("%{}%", fold(q)),
                limit as i64
            ],
            Self::row,
        )
        .map(|it| it.filter_map(|r| r.ok()).collect())
        .unwrap_or_default()
    }

    /// Références d'un préfixe donné portant ce numéro (« FR » + 2477 -> FR-2477)
    fn with_number(&self, program: &str, prefix: &str, num: u32) -> Option<RefInfo> {
        let mut st = self
            .conn
            .prepare(
                "SELECT program,ref,name,grid,lat,lon FROM refs WHERE program=?1 AND norm LIKE ?2",
            )
            .ok()?;
        let rows: Vec<RefInfo> = st
            .query_map(params![program, format!("{}%", norm(prefix))], Self::row)
            .ok()?
            .filter_map(|r| r.ok())
            .collect();
        rows.into_iter().find(|r| {
            r.reference
                .rsplit('-')
                .next()
                .and_then(|d| d.parse::<u32>().ok())
                == Some(num)
        })
    }

    /// Saisie abrégée : « 2477 » (avec le préfixe par défaut), « FR2477 », « fr-2477 », « eu5 »…
    pub fn expand(
        &self,
        program: &str,
        text: &str,
        default_prefix: &str,
    ) -> (String, Option<RefInfo>) {
        let t: String = text
            .trim()
            .to_uppercase()
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect();
        if t.is_empty() {
            return (t, None);
        }
        if let Some(hit) = self.find(program, &t) {
            return (hit.reference.clone(), Some(hit));
        }
        let width = program_width(program);
        if t.chars().all(|c| c.is_ascii_digit()) && t.len() <= 6 && !default_prefix.is_empty() {
            let num: u32 = t.parse().unwrap_or(0);
            if let Some(h) = self.with_number(program, default_prefix, num) {
                return (h.reference.clone(), Some(h));
            }
            return (
                format!(
                    "{}-{:0width$}",
                    default_prefix.to_uppercase(),
                    num,
                    width = width
                ),
                None,
            );
        }
        // préfixe + chiffres : FR2477
        let split = t.find(|c: char| c.is_ascii_digit()).unwrap_or(t.len());
        let (pre, digits) = t.split_at(split);
        let pre = pre.trim_end_matches('-');
        if !pre.is_empty()
            && !digits.is_empty()
            && digits.chars().all(|c| c.is_ascii_digit())
            && !pre.contains('/')
        {
            let num: u32 = digits.parse().unwrap_or(0);
            if let Some(h) = self.with_number(program, pre, num) {
                return (h.reference.clone(), Some(h));
            }
            let built = match program {
                "IOTA" | "ARLHS" => format!("{pre}-{num:03}"),
                "WCA" => format!("{pre}-{num:05}"),
                "DFCF" | "DMF" => format!("{pre}-{num:03}"),
                _ => format!("{pre}-{num:0width$}", width = width),
            };
            if let Some(h) = self.find(program, &built) {
                return (h.reference.clone(), Some(h));
            }
            return (built, None);
        }
        // DFCF / DMF : « 06001 » -> « 06-001 »
        if matches!(program, "DFCF" | "DMF")
            && t.len() == 5
            && t.chars().all(|c| c.is_ascii_alphanumeric())
        {
            let built = format!("{}-{}", &t[..2], &t[2..]);
            let hit = self.find(program, &built);
            return (
                hit.as_ref().map(|h| h.reference.clone()).unwrap_or(built),
                hit,
            );
        }
        (t, None)
    }
}

fn program_width(key: &str) -> usize {
    program(key).map(|p| p.width).unwrap_or(4)
}

// ---------------------------------------------------------------------------------------------
// Lecture des listes
// ---------------------------------------------------------------------------------------------

fn f(v: &str) -> Option<f64> {
    v.trim()
        .replace(',', ".")
        .parse::<f64>()
        .ok()
        .filter(|x| x.is_finite())
}

pub fn latlon_to_grid(lat: f64, lon: f64) -> String {
    let lon = (lon + 180.0).clamp(0.0, 359.9999);
    let lat = (lat + 90.0).clamp(0.0, 179.9999);
    let a = |v: u8| (b'A' + v) as char;
    let l = |v: u8| (b'a' + v) as char;
    let mut s = String::new();
    s.push(a((lon / 20.0) as u8));
    s.push(a((lat / 10.0) as u8));
    s.push(((lon % 20.0 / 2.0) as u8 + b'0') as char);
    s.push(((lat % 10.0) as u8 + b'0') as char);
    s.push(l(((lon % 2.0) * 12.0) as u8));
    s.push(l(((lat % 1.0) * 24.0) as u8));
    s
}

fn grid(given: &str, lat: Option<f64>, lon: Option<f64>) -> String {
    let g = given.trim();
    if g.len() >= 4 {
        let a: String = g.chars().take(4).collect();
        let b: String = g.chars().skip(4).collect();
        return format!("{}{}", a.to_uppercase(), b.to_lowercase());
    }
    match (lat, lon) {
        (Some(la), Some(lo)) if la != 0.0 || lo != 0.0 => latlon_to_grid(la, lo),
        _ => String::new(),
    }
}

/// Analyse le CSV téléchargé d'un programme
pub fn parse_program(program: &str, text: &str) -> Vec<RefInfo> {
    let skip = crate::refs::program(program)
        .map(|p| p.skip_lines)
        .unwrap_or(0);
    let body: String = text
        .trim_start_matches('\u{feff}')
        .lines()
        .skip(skip)
        .collect::<Vec<_>>()
        .join("\n");
    let mut rd = csv::ReaderBuilder::new()
        .flexible(true)
        .from_reader(body.as_bytes());
    let head: Vec<String> = match rd.headers() {
        Ok(h) => h
            .iter()
            .map(|s| s.trim().trim_start_matches('\u{feff}').to_string())
            .collect(),
        Err(_) => return vec![],
    };
    let col = |name: &str| head.iter().position(|h| h.eq_ignore_ascii_case(name));
    let today = chrono::Local::now().date_naive();
    let mut out = vec![];
    for rec in rd.records().filter_map(|r| r.ok()) {
        let get = |name: &str| {
            col(name)
                .and_then(|i| rec.get(i))
                .unwrap_or("")
                .trim()
                .to_string()
        };
        let (r, name, g, lat, lon) = match program {
            "POTA" => {
                let a = get("active");
                if !(a.is_empty() || a == "1" || a.eq_ignore_ascii_case("true")) {
                    continue;
                }
                (
                    get("reference"),
                    get("name"),
                    get("grid"),
                    f(&get("latitude")),
                    f(&get("longitude")),
                )
            }
            "WWFF" => {
                let st = get("status");
                if !st.is_empty() && st != "active" {
                    continue;
                }
                (
                    get("reference").to_uppercase(),
                    get("name"),
                    get("iaruLocator"),
                    f(&get("latitude")),
                    f(&get("longitude")),
                )
            }
            "SOTA" => {
                let valid = get("ValidTo");
                let parts: Vec<&str> = valid.split('/').collect();
                if parts.len() == 3 {
                    if let (Ok(d), Ok(m), Ok(y)) =
                        (parts[0].parse(), parts[1].parse(), parts[2].parse::<i32>())
                    {
                        if let Some(dt) = chrono::NaiveDate::from_ymd_opt(y, m, d) {
                            if dt < today {
                                continue;
                            }
                        }
                    }
                }
                (
                    get("SummitCode").to_uppercase(),
                    get("SummitName"),
                    String::new(),
                    f(&get("Latitude")),
                    f(&get("Longitude")),
                )
            }
            "GMA" => (
                get("Reference").to_uppercase(),
                get("Name"),
                get("Maidenhead Locator"),
                f(&get("Latitude")),
                f(&get("Longitude")),
            ),
            "WWBOTA" => {
                let g = {
                    let a = get("Maidenhead");
                    if a.is_empty() {
                        get("Locator")
                    } else {
                        a
                    }
                };
                (
                    get("Reference").to_uppercase(),
                    get("Name"),
                    g,
                    f(&get("Lat")),
                    f(&get("Long")),
                )
            }
            _ => continue,
        };
        if r.is_empty() {
            continue;
        }
        out.push(RefInfo {
            program: program.into(),
            reference: r,
            name,
            grid: grid(&g, lat, lon),
            lat,
            lon,
        });
    }
    out
}

/// Liste fournie par l'utilisateur : CSV séparé par , ; ou tabulation ; colonnes reconnues par leur titre
pub fn parse_user_csv(program: &str, raw: &[u8]) -> Vec<RefInfo> {
    let text = match std::str::from_utf8(raw) {
        Ok(t) => t.trim_start_matches('\u{feff}').to_string(),
        Err(_) => raw.iter().map(|&b| b as char).collect(), // latin-1 / cp1252 approché
    };
    let first = text.lines().next().unwrap_or("");
    let delim = [b';', b'\t', b',']
        .into_iter()
        .max_by_key(|d| first.matches(*d as char).count())
        .unwrap_or(b',');
    let mut rd = csv::ReaderBuilder::new()
        .delimiter(delim)
        .has_headers(false)
        .flexible(true)
        .from_reader(text.as_bytes());
    let rows: Vec<csv::StringRecord> = rd.records().filter_map(|r| r.ok()).collect();
    if rows.is_empty() {
        return vec![];
    }
    let head: Vec<String> = rows[0].iter().map(|h| h.trim().to_lowercase()).collect();
    let find = |names: &[&str]| head.iter().position(|h| names.contains(&h.as_str()));
    let iref = find(&[
        "reference",
        "référence",
        "ref",
        "ref.",
        "code",
        "numero",
        "numéro",
        "id",
    ]);
    let (iref, iname, ilat, ilon, igrid, body) = match iref {
        Some(i) => (
            i,
            find(&[
                "name",
                "nom",
                "designation",
                "désignation",
                "libelle",
                "libellé",
                "site",
            ]),
            find(&["lat", "latitude"]),
            find(&["lon", "lng", "long", "longitude"]),
            find(&["grid", "locator", "locateur", "qra", "maidenhead"]),
            &rows[1..],
        ),
        None => (0, Some(1), None, None, None, &rows[..]),
    };
    let cell = |r: &csv::StringRecord, i: Option<usize>| {
        i.and_then(|i| r.get(i)).unwrap_or("").trim().to_string()
    };
    body.iter()
        .filter_map(|r| {
            let reference = cell(r, Some(iref)).to_uppercase();
            if reference.is_empty() {
                return None;
            }
            let (lat, lon) = (f(&cell(r, ilat)), f(&cell(r, ilon)));
            Some(RefInfo {
                program: program.into(),
                reference,
                name: cell(r, iname),
                grid: grid(&cell(r, igrid), lat, lon),
                lat,
                lon,
            })
        })
        .collect()
}

// ---------------------------------------------------------------------------------------------
// Téléchargement en arrière-plan
// ---------------------------------------------------------------------------------------------

#[derive(Default)]
pub struct Job {
    pub running: bool,
    pub msg: String,
    pub queue: Vec<String>,
    /// incrémenté à chaque liste terminée (l'interface rafraîchit les compteurs)
    pub done: u64,
}

fn fetch(
    agent: &ureq::Agent,
    url: &str,
    job: &Arc<Mutex<Job>>,
    key: &str,
) -> Result<String, String> {
    let resp = agent.get(url).call().map_err(|e| e.to_string())?;
    let total: usize = resp
        .header("Content-Length")
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    let mut rd = resp.into_reader().take(300_000_000);
    let mut buf = Vec::new();
    let mut chunk = vec![0u8; 256 * 1024];
    loop {
        let n = rd.read(&mut chunk).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..n]);
        job.lock().unwrap().msg = if total > 0 {
            format!(
                "{key} : {} %  ({} Ko)",
                buf.len() * 100 / total,
                buf.len() / 1024
            )
        } else {
            format!("{key} : {} Ko reçus", buf.len() / 1024)
        };
    }
    Ok(String::from_utf8_lossy(&buf).to_string())
}

fn parc_rows(v: &serde_json::Value) -> Vec<RefInfo> {
    let items = v.as_array().cloned().or_else(|| {
        ["parks", "data", "results", "items"]
            .iter()
            .find_map(|k| v.get(*k).and_then(|x| x.as_array()).cloned())
    });
    let first = |it: &serde_json::Value, ks: &[&str]| -> String {
        ks.iter()
            .find_map(|k| {
                it.get(*k).filter(|x| !x.is_null()).map(|x| {
                    x.as_str()
                        .map(|s| s.to_string())
                        .unwrap_or_else(|| x.to_string())
                })
            })
            .unwrap_or_default()
    };
    items
        .unwrap_or_default()
        .iter()
        .filter_map(|it| {
            let reference = first(
                it,
                &[
                    "reference",
                    "park_reference",
                    "parc_reference",
                    "ref",
                    "code",
                ],
            )
            .trim()
            .to_uppercase();
            if reference.is_empty() {
                return None;
            }
            let lat = f(&first(it, &["latitude", "lat", "center_lat"]));
            let lon = f(&first(it, &["longitude", "lon", "lng", "center_lon"]));
            Some(RefInfo {
                program: "PARC".into(),
                reference,
                name: first(it, &["name", "park_name", "title"]),
                grid: grid(&first(it, &["locator", "grid", "gridsquare"]), lat, lon),
                lat,
                lon,
            })
        })
        .collect()
}

fn download_one(
    agent: &ureq::Agent,
    key: &str,
    parc_key: &str,
    job: &Arc<Mutex<Job>>,
) -> Result<usize, String> {
    let prog = program(key).ok_or("programme inconnu")?;
    let rows = if key == "PARC" {
        if parc_key.is_empty() {
            return Err("clé API PARC manquante (Paramètres › Recherche ; à demander sur parc-community.com)".into());
        }
        let mut all = vec![];
        let mut offset = 0;
        loop {
            let url = format!(
                "https://parc-community.com/api/public-api/v1/parks?limit=10000&offset={offset}"
            );
            let r = agent
                .get(&url)
                .set("X-API-Key", parc_key)
                .set("Accept", "application/json")
                .call()
                .map_err(|e| e.to_string())?;
            let v: serde_json::Value =
                serde_json::from_str(&r.into_string().map_err(|e| e.to_string())?)
                    .map_err(|e| e.to_string())?;
            let rows = parc_rows(&v);
            let n = rows.len();
            all.extend(rows);
            job.lock().unwrap().msg = format!("PARC : {} parcs reçus", all.len());
            if n < 10000 {
                break;
            }
            offset += 10000;
        }
        all
    } else if prog.url.is_empty() {
        return Err(format!(
            "{key} : pas de liste téléchargeable, importez un fichier CSV"
        ));
    } else {
        let text = fetch(agent, prog.url, job, key)?;
        job.lock().unwrap().msg = format!("{key} : enregistrement…");
        parse_program(key, &text)
    };
    if rows.is_empty() {
        return Err(format!(
            "aucune référence {key} trouvée dans le fichier reçu"
        ));
    }
    let mut db = RefDb::open().map_err(|e| e.to_string())?;
    db.replace(key, rows.into_iter()).map_err(|e| e.to_string())
}

/// Lance le téléchargement des programmes demandés (un à la fois, en arrière-plan)
pub fn download(
    job: Arc<Mutex<Job>>,
    keys: Vec<String>,
    parc_key: String,
    ctx: eframe::egui::Context,
) {
    {
        let mut j = job.lock().unwrap();
        for k in keys {
            if !j.queue.contains(&k) {
                j.queue.push(k);
            }
        }
        if j.running {
            return;
        }
        j.running = true;
    }
    std::thread::spawn(move || {
        let agent = ureq::AgentBuilder::new()
            .timeout_connect(std::time::Duration::from_secs(20))
            .timeout_read(std::time::Duration::from_secs(120))
            .user_agent(crate::lookup::AGENT)
            .build();
        let mut report = vec![];
        loop {
            let next = {
                let mut j = job.lock().unwrap();
                if j.queue.is_empty() {
                    j.running = false;
                    j.msg = report.join(" · ");
                    break;
                }
                j.queue.remove(0)
            };
            let r = download_one(&agent, &next, &parc_key, &job);
            report.push(match r {
                Ok(n) => format!("{next} : {n} références"),
                Err(e) => format!("{next} : erreur ({e})"),
            });
            job.lock().unwrap().done += 1;
            ctx.request_repaint();
        }
        ctx.request_repaint();
    });
}

// ---------------------------------------------------------------------------------------------
// Champs ADIF
// ---------------------------------------------------------------------------------------------

/// Champs ADIF de l'activation (référence(s) de ma station)
pub fn my_fields(program: &str, refs: &str) -> Vec<(&'static str, String)> {
    let refs = refs
        .split(',')
        .map(|r| r.trim().to_uppercase())
        .filter(|r| !r.is_empty())
        .collect::<Vec<_>>()
        .join(",");
    if program.is_empty() || refs.is_empty() {
        return vec![];
    }
    let first = refs.split(',').next().unwrap_or("").trim().to_string();
    match program {
        "POTA" => vec![
            ("MY_SIG", "POTA".into()),
            ("MY_SIG_INFO", first),
            ("MY_POTA_REF", refs),
        ],
        "WWFF" => vec![
            ("MY_SIG", "WWFF".into()),
            ("MY_SIG_INFO", first.clone()),
            ("MY_WWFF_REF", first),
        ],
        "SOTA" => vec![("MY_SOTA_REF", first)],
        "IOTA" => vec![("MY_IOTA", first)],
        "CONTEST" => vec![("CONTEST_ID", first)],
        _ => vec![("MY_SIG", program.into()), ("MY_SIG_INFO", first)],
    }
}

/// Champs ADIF de la référence de la station contactée (point à point)
pub fn their_fields(program: &str, refs: &str) -> Vec<(&'static str, String)> {
    let refs = refs
        .split(',')
        .map(|r| r.trim().to_uppercase())
        .filter(|r| !r.is_empty())
        .collect::<Vec<_>>()
        .join(",");
    if program.is_empty() || refs.is_empty() {
        return vec![];
    }
    let first = refs.split(',').next().unwrap_or("").trim().to_string();
    match program {
        "POTA" => vec![
            ("SIG", "POTA".into()),
            ("SIG_INFO", first),
            ("POTA_REF", refs),
        ],
        "WWFF" => vec![
            ("SIG", "WWFF".into()),
            ("SIG_INFO", first.clone()),
            ("WWFF_REF", first),
        ],
        "SOTA" => vec![("SOTA_REF", first)],
        "IOTA" => vec![("IOTA", first)],
        _ => vec![("SIG", program.into()), ("SIG_INFO", first)],
    }
}

pub const MY_KEYS: &[&str] = &[
    "MY_SIG",
    "MY_SIG_INFO",
    "MY_POTA_REF",
    "MY_WWFF_REF",
    "MY_SOTA_REF",
    "MY_IOTA",
    "CONTEST_ID",
];
pub const THEIR_KEYS: &[&str] = &[
    "SIG", "SIG_INFO", "POTA_REF", "WWFF_REF", "SOTA_REF", "IOTA",
];

/// Retrouve (programme, référence) que j'activais à partir des champs ADIF d'un QSO
pub fn my_ref(extra: &std::collections::BTreeMap<String, String>) -> Option<(String, String)> {
    let g = |k: &str| extra.get(k).filter(|v| !v.trim().is_empty()).cloned();
    if let Some(r) = g("MY_POTA_REF") {
        return Some(("POTA".into(), r));
    }
    if let Some(r) = g("MY_WWFF_REF") {
        return Some(("WWFF".into(), r));
    }
    if let Some(r) = g("MY_SOTA_REF") {
        return Some(("SOTA".into(), r));
    }
    if let (Some(s), Some(i)) = (g("MY_SIG"), g("MY_SIG_INFO")) {
        return Some((s, i));
    }
    g("MY_IOTA").map(|r| ("IOTA".into(), r))
}

/// Texte d'une référence pour la liste : « POTA FR-2477 »
pub fn ref_label(r: Option<(String, String)>) -> String {
    r.map(|(p, x)| format!("{} {}", p.to_uppercase(), x.to_uppercase())).unwrap_or_default()
}

/// Retrouve (programme, référence) contactés à partir des champs ADIF d'un QSO
pub fn their_ref(extra: &std::collections::BTreeMap<String, String>) -> Option<(String, String)> {
    let g = |k: &str| extra.get(k).filter(|v| !v.is_empty()).cloned();
    if let Some(r) = g("POTA_REF") {
        return Some(("POTA".into(), r));
    }
    if let Some(r) = g("WWFF_REF") {
        return Some(("WWFF".into(), r));
    }
    if let Some(r) = g("SOTA_REF") {
        return Some(("SOTA".into(), r));
    }
    if let (Some(s), Some(i)) = (g("SIG"), g("SIG_INFO")) {
        return Some((s, i));
    }
    g("IOTA").map(|r| ("IOTA".into(), r))
}

/// Clé de comparaison d'une référence contactée : majuscules, sans le lieu POTA (« US-4567@US-CA »)
pub fn worked_key(program: &str, reference: &str) -> (String, String) {
    let r = reference.trim().split('@').next().unwrap_or("").trim();
    (program.trim().to_uppercase(), r.to_uppercase())
}

/// Toutes les références contactées d'un QSO : un même QSO peut compter pour plusieurs programmes
/// (POTA et WWFF) et pour plusieurs références d'un programme (« FR-2477,FR-7086 »)
pub fn their_keys(extra: &std::collections::BTreeMap<String, String>) -> Vec<(String, String)> {
    let g = |k: &str| extra.get(k).map(|v| v.as_str()).unwrap_or("");
    let mut out = Vec::new();
    for (p, v) in [
        ("POTA", g("POTA_REF")),
        ("WWFF", g("WWFF_REF")),
        ("SOTA", g("SOTA_REF")),
        ("IOTA", g("IOTA")),
        (g("SIG"), g("SIG_INFO")),
    ] {
        for r in v.split(|c: char| matches!(c, ',' | ';') || c.is_whitespace()) {
            let k = worked_key(p, r);
            if !k.0.is_empty() && !k.1.is_empty() && !out.contains(&k) {
                out.push(k);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn references_contactees() {
        let x = |v: &[(&str, &str)]| {
            their_keys(&v.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect())
        };
        let k = |p: &str, r: &str| (p.to_string(), r.to_string());
        // saisie d'OndeLog : SIG et WWFF_REF donnent une seule référence
        assert_eq!(
            x(&[("SIG", "WWFF"), ("SIG_INFO", "dlff-0671"), ("WWFF_REF", "DLFF-0671")]),
            vec![k("WWFF", "DLFF-0671")]
        );
        // un QSO pour deux programmes, et deux parcs POTA avec leur lieu
        assert_eq!(
            x(&[("POTA_REF", "US-0001@US-CA, US-0002"), ("WWFF_REF", "KFF-0784")]),
            vec![k("POTA", "US-0001"), k("POTA", "US-0002"), k("WWFF", "KFF-0784")]
        );
        assert_eq!(x(&[("SIG", "WWBOTA"), ("SIG_INFO", "B/G-0001")]), vec![k("WWBOTA", "B/G-0001")]);
        // ma propre activation ne compte pas comme une référence contactée
        assert!(x(&[("MY_WWFF_REF", "FFF-1234"), ("SIG", "WWFF")]).is_empty());
    }

    #[test]
    fn parse_expand() {
        let pota = "reference,name,active,entityId,locationDesc,latitude,longitude,grid\n\
FR-2477,\"Parc du Paradou Nature Reserve\",1,227,FR-PAC,43.70,7.20,JN33nq\n\
FR-0001,\"Old park\",0,227,FR-PAC,45,6,\n\
FR-0012,Parc national des Écrins,1,227,FR-ARA,44.9,6.3,\n";
        let rows = parse_program("POTA", pota);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[1].grid, "JN34dv");
        let sota = "SOTA Summits List (Date=01/12/2026)\nSummitCode,AssociationName,RegionName,SummitName,AltM,AltFt,GridRef1,GridRef2,Longitude,Latitude,Points,BonusPoints,ValidFrom,ValidTo\n\
F/AM-468,France,Alpes-Maritimes,Mont Vial,1550,5085,7.1,43.9,7.1167,43.9,6,3,01/07/2005,31/12/2099\n\
F/AM-999,France,Alpes-Maritimes,Retiré,1,1,0,0,7,43,1,0,01/01/2000,01/01/2001\n";
        let s = parse_program("SOTA", sota);
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].name, "Mont Vial");

        let path = std::env::temp_dir().join("ondelog-refs-test.sqlite");
        let _ = std::fs::remove_file(&path);
        let mut db = RefDb::open_at(&path).unwrap();
        assert_eq!(db.replace("POTA", rows.into_iter()).unwrap(), 2);
        assert_eq!(db.count("POTA"), 2);
        assert_eq!(db.expand("POTA", "2477", "FR").0, "FR-2477");
        assert_eq!(db.expand("POTA", "fr12", "").0, "FR-0012");
        assert_eq!(
            db.expand("POTA", "fr2477", "").1.unwrap().name,
            "Parc du Paradou Nature Reserve"
        );
        assert_eq!(db.expand("POTA", "123", "FR").0, "FR-0123");
        assert_eq!(db.search("POTA", "écrins", 5).len(), 1);
        assert_eq!(db.expand("IOTA", "eu5", "").0, "EU-005");
        assert_eq!(db.expand("DFCF", "06001", "").0, "06-001");

        let csv = "Référence;Nom;Latitude;Longitude\n06-001;Château de Nice;43,695;7,28\n";
        let u = parse_user_csv("DFCF", csv.as_bytes());
        assert_eq!(u.len(), 1);
        assert_eq!(u[0].grid, "JN33pq");

        assert_eq!(their_fields("POTA", "fr-2477").len(), 3);
        let o = crate::db::Operation {
            uuid: "u1".into(),
            program: "POTA".into(),
            refs: "FR-2477, FR-7086".into(),
            station_callsign: "f4jcf/p".into(),
            ..Default::default()
        };
        let mut q = crate::db::Qso::default();
        o.apply(&mut q);
        assert_eq!(q.station_callsign, "F4JCF/P");
        assert_eq!(q.extra["MY_SIG_INFO"], "FR-2477");
        assert_eq!(q.extra["MY_POTA_REF"], "FR-2477,FR-7086");
        assert_eq!(q.extra["APP_ONDELOG_OP"], "u1");
        assert_eq!(
            my_fields("SOTA", "F/AM-468"),
            vec![("MY_SOTA_REF", "F/AM-468".to_string())]
        );
    }
}

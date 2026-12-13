//! Mémoires du poste : banque de canaux sur le PC, lecture et écriture dans le poste
//! (Yaesu récents par MT, Icom par 1A 00), import et export CSV.
use serde::{Deserialize, Serialize};

/// Modes de mémoire, dans la notation affichée par les postes
pub const MODES: &[&str] = &[
    "USB", "LSB", "CW", "CW-R", "AM", "AM-N", "FM", "FM-N", "C4FM", "DATA-U", "DATA-L", "DATA-FM",
    "RTTY-L", "RTTY-U", "DV",
];

/// Tonalités CTCSS normalisées
pub const CTCSS: &[f32] = &[
    67.0, 69.3, 71.9, 74.4, 77.0, 79.7, 82.5, 85.4, 88.5, 91.5, 94.8, 97.4, 100.0, 103.5, 107.2,
    110.9, 114.8, 118.8, 123.0, 127.3, 131.8, 136.5, 141.3, 146.2, 151.4, 156.7, 159.8, 162.2,
    165.5, 167.9, 171.3, 173.8, 177.3, 179.9, 183.5, 186.2, 189.9, 192.8, 196.6, 199.5, 203.5,
    206.5, 210.7, 218.1, 225.7, 229.1, 233.6, 241.8, 250.3, 254.1,
];

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Mem {
    pub ch: u32,
    pub name: String,
    pub hz: u64,
    pub mode: String,
    /// relais : "" (simplex), "+" ou "-"
    pub shift: String,
    /// décalage relais en Hz
    pub offset: u64,
    /// "" (aucune), "Tone" (émission), "TSQ" (émission et réception), "DCS"
    pub tone_mode: String,
    pub tone: f32,
    /// canal tel que lu sur le poste (gardé pour réécrire les réglages qu'OndeLog ne connaît pas)
    pub raw: String,
    /// modifié depuis la dernière lecture ou écriture
    pub dirty: bool,
}

impl Mem {
    /// Mode Hamlib pour rappeler la mémoire par le CAT
    pub fn rig_mode(&self) -> &'static str {
        match self.mode.as_str() {
            "LSB" => "LSB",
            "CW" => "CW",
            "CW-R" => "CWR",
            "AM" | "AM-N" => "AM",
            "FM" | "FM-N" | "C4FM" | "DV" => "FM",
            "DATA-U" => "PKTUSB",
            "DATA-L" => "PKTLSB",
            "DATA-FM" => "PKTFM",
            "RTTY-L" => "RTTY",
            "RTTY-U" => "RTTYR",
            _ => "USB",
        }
    }
}

/// Décalage relais usuel (Hz) : 600 kHz en 2 m, 1,6 MHz (France) ou 7,6 MHz en 70 cm, 100 kHz en 10 m
pub fn repeater_offset(hz: u64) -> u64 {
    match hz {
        144_000_000..=147_999_999 => 600_000,
        430_000_000..=430_999_999 => 1_600_000,
        431_000_000..=439_999_999 => 7_600_000,
        29_500_000..=29_699_999 => 100_000,
        _ => 0,
    }
}

/// "145,600.000" (MHz, kHz, Hz)
pub fn fmt_hz(hz: u64) -> String {
    format!(
        "{},{:03}.{:03}",
        hz / 1_000_000,
        (hz / 1000) % 1000,
        hz % 1000
    )
}

/// "145.6", "145,6", "145600" (kHz), "145,600.000" -> Hz
pub fn parse_hz(s: &str) -> Option<u64> {
    let t = s.trim().replace(' ', "");
    if t.is_empty() {
        return None;
    }
    let hz = if t.contains(',') && t.contains('.') {
        t.replace([',', '.'], "").parse::<u64>().ok()?
    } else {
        let v: f64 = t.replace(',', ".").parse().ok()?;
        (if v < 1000.0 {
            v * 1e6
        } else if v < 1e6 {
            v * 1e3
        } else {
            v
        })
        .round() as u64
    };
    (30_000..=10_500_000_000).contains(&hz).then_some(hz)
}

// --- stockage sur le PC ----------------------------------------------------------------

fn path() -> std::path::PathBuf {
    crate::settings::data_dir().join("memoires.json")
}

pub fn load() -> Vec<Mem> {
    std::fs::read(path())
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

pub fn save(m: &[Mem]) {
    if let Ok(b) = serde_json::to_vec_pretty(m) {
        let _ = std::fs::write(path(), b);
    }
}

// --- CSV --------------------------------------------------------------------------------

pub const CSV_HEADER: [&str; 8] = [
    "Canal",
    "Nom",
    "Fréquence (MHz)",
    "Mode",
    "Relais",
    "Décalage (kHz)",
    "Tonalité",
    "CTCSS (Hz)",
];

pub fn to_csv(m: &[Mem]) -> Result<Vec<u8>, String> {
    let mut w = csv::WriterBuilder::new()
        .delimiter(b';')
        .from_writer(vec![]);
    w.write_record(CSV_HEADER).map_err(|e| e.to_string())?;
    for x in m {
        w.write_record([
            x.ch.to_string(),
            x.name.clone(),
            format!("{:.6}", x.hz as f64 / 1e6),
            x.mode.clone(),
            x.shift.clone(),
            if x.shift.is_empty() {
                String::new()
            } else {
                format!("{}", x.offset / 1000)
            },
            x.tone_mode.clone(),
            if x.tone_mode.is_empty() {
                String::new()
            } else {
                format!("{:.1}", x.tone)
            },
        ])
        .map_err(|e| e.to_string())?;
    }
    w.into_inner().map_err(|e| e.to_string())
}

/// Lit un CSV (séparateur ; ou ,) : colonnes reconnues par leur titre, sinon dans l'ordre d'export
pub fn from_csv(data: &[u8]) -> Result<Vec<Mem>, String> {
    let text = String::from_utf8_lossy(data)
        .trim_start_matches('\u{feff}')
        .to_string();
    let first = text.lines().next().unwrap_or("");
    let delim = if first.matches(';').count() >= first.matches(',').count() {
        b';'
    } else {
        b','
    };
    let mut r = csv::ReaderBuilder::new()
        .delimiter(delim)
        .flexible(true)
        .has_headers(true)
        .from_reader(text.as_bytes());
    let heads: Vec<String> = r
        .headers()
        .map_err(|e| e.to_string())?
        .iter()
        .map(|h| h.to_lowercase())
        .collect();
    let col = |keys: &[&str], def: usize| {
        heads
            .iter()
            .position(|h| keys.iter().any(|k| h.contains(k)))
            .unwrap_or(def)
    };
    let (c_ch, c_name, c_f, c_mode, c_sh, c_off, c_tm, c_t) = (
        col(&["canal", "chan", "ch", "location"], 0),
        col(&["nom", "name", "tag"], 1),
        col(&["fréq", "freq"], 2),
        col(&["mode"], 3),
        col(&["relais", "shift", "duplex"], 4),
        col(&["décal", "offset"], 5),
        col(&["tonalit", "tone mode", "tmode"], 6),
        col(&["ctcss", "rtone"], 7),
    );
    let mut out = vec![];
    for (i, rec) in r.records().enumerate() {
        let rec = rec.map_err(|e| e.to_string())?;
        let g = |c: usize| rec.get(c).unwrap_or("").trim().to_string();
        let Some(hz) = parse_hz(&g(c_f)) else {
            continue;
        };
        let mode_in = g(c_mode).to_uppercase();
        let mode = match mode_in.as_str() {
            "NFM" => "FM-N".to_string(),
            "CWR" => "CW-R".into(),
            "PKTUSB" | "USB-D" | "DIG" => "DATA-U".into(),
            "PKTLSB" | "LSB-D" => "DATA-L".into(),
            m if MODES.contains(&m) => m.to_string(),
            _ => if hz >= 29_000_000 {
                "FM"
            } else if hz < 10_000_000 {
                "LSB"
            } else {
                "USB"
            }
            .into(),
        };
        let shift = match g(c_sh).as_str() {
            "+" => "+",
            "-" | "−" => "-",
            _ => "",
        }
        .to_string();
        let offset = g(c_off)
            .replace(',', ".")
            .parse::<f64>()
            .ok()
            .map(|k| if k < 100.0 { k * 1e6 } else { k * 1e3 } as u64);
        let tone_mode = match g(c_tm).to_uppercase().as_str() {
            "TONE" => "Tone",
            "TSQ" | "TSQL" => "TSQ",
            "DCS" | "DTCS" => "DCS",
            _ => "",
        }
        .to_string();
        let tone = g(c_t).replace(',', ".").parse::<f32>().unwrap_or(88.5);
        out.push(Mem {
            ch: g(c_ch).parse().unwrap_or(i as u32 + 1),
            name: g(c_name),
            hz,
            mode,
            offset: offset.unwrap_or_else(|| repeater_offset(hz)),
            shift,
            tone_mode,
            tone,
            raw: String::new(),
            dirty: true,
        });
    }
    Ok(out)
}

/// Nom de mémoire en ASCII (les postes n'affichent pas les accents)
pub fn clean_tag(s: &str, len: usize) -> String {
    s.chars()
        .map(|c| match c {
            'à' | 'â' | 'ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'î' | 'ï' => 'i',
            'ô' | 'ö' => 'o',
            'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            'À' | 'Â' => 'A',
            'É' | 'È' | 'Ê' => 'E',
            c if c.is_ascii() && !c.is_ascii_control() => c,
            _ => '_',
        })
        .take(len)
        .collect()
}

// --- Yaesu (FT-991A, FT-891, FTdx…) : MT ----------------------------------------------------
// corps MT : canal(3) fréq(9) clarifieur(5) rx-clar(1) tx-clar(1) mode(1) VFO/mém(1) tonalité(1) 00 relais(1) 0 nom(12)

const Y_MODES: &[(&str, char)] = &[
    ("LSB", '1'),
    ("USB", '2'),
    ("CW", '3'),
    ("FM", '4'),
    ("AM", '5'),
    ("RTTY-L", '6'),
    ("CW-R", '7'),
    ("DATA-L", '8'),
    ("RTTY-U", '9'),
    ("DATA-FM", 'A'),
    ("FM-N", 'B'),
    ("DATA-U", 'C'),
    ("AM-N", 'D'),
    ("C4FM", 'E'),
];

pub fn yaesu_parse(body: &str) -> Option<Mem> {
    let b: Vec<char> = body.chars().collect();
    if b.len() < 26 {
        return None;
    }
    let s = |a: usize, z: usize| b[a..z.min(b.len())].iter().collect::<String>();
    let ch = s(0, 3).parse().ok()?;
    let hz = s(3, 12).parse().ok()?;
    let mode = Y_MODES
        .iter()
        .find(|(_, c)| *c == b[19])
        .map(|(m, _)| *m)
        .unwrap_or("FM")
        .to_string();
    let tone_mode = match b[21] {
        '1' => "TSQ",
        '2' => "Tone",
        '3' => "DCS",
        _ => "",
    }
    .to_string();
    let shift = match b[24] {
        '1' => "+",
        '2' => "-",
        _ => "",
    }
    .to_string();
    Some(Mem {
        ch,
        hz,
        mode,
        offset: repeater_offset(hz),
        shift,
        tone_mode,
        tone: 88.5,
        name: if b.len() > 26 {
            s(26, b.len()).trim().to_string()
        } else {
            String::new()
        },
        raw: body.to_string(),
        dirty: false,
    })
}

pub fn yaesu_build(m: &Mem) -> String {
    let tpl = if m.raw.chars().count() >= 26 {
        m.raw.clone()
    } else {
        "001014074000+00000021000000".into()
    };
    let mut t: Vec<char> = tpl.chars().collect();
    t.resize(38, ' ');
    let put = |t: &mut Vec<char>, a: usize, s: &str| {
        for (i, c) in s.chars().enumerate() {
            t[a + i] = c;
        }
    };
    put(&mut t, 0, &format!("{:03}", m.ch));
    put(&mut t, 3, &format!("{:09}", m.hz));
    t[19] = Y_MODES
        .iter()
        .find(|(x, _)| *x == m.mode)
        .map(|(_, c)| *c)
        .unwrap_or('4');
    t[21] = match m.tone_mode.as_str() {
        "TSQ" => '1',
        "Tone" => '2',
        "DCS" => '3',
        _ => '0',
    };
    t[24] = match m.shift.as_str() {
        "+" => '1',
        "-" => '2',
        _ => '0',
    };
    put(&mut t, 26, &format!("{:<12}", clean_tag(&m.name, 12)));
    t.into_iter().collect()
}

// --- Icom : 1A 00 ---------------------------------------------------------------------------
// réponse (après le numéro de canal) : sélection(1) puis 1 ou 2 blocs, puis le nom.
// bloc court (IC-7300…) : fréq(5) mode filtre data+tonalité tonalité-relais(3) tsql(3)
// bloc long (IC-705, IC-9700, IC-905) : fréq(5) mode filtre data duplex+tonalité dsql tonalité(3) tsql(3)
//   dtcs(3) dv(1) décalage(3) UR(8) R1(8) R2(8)

const SHORT: usize = 14;
const LONG: usize = 47;

fn layout(len: usize) -> Option<(usize, usize, usize)> {
    // (taille de bloc, nombre de blocs, longueur du nom)
    for (blk, nb, tag) in [
        (SHORT, 2, 10),
        (SHORT, 1, 16),
        (SHORT, 1, 10),
        (SHORT, 2, 16),
        (LONG, 2, 16),
        (LONG, 1, 16),
    ] {
        if 1 + blk * nb + tag == len {
            return Some((blk, nb, tag));
        }
    }
    None
}

fn unbcd_le(b: &[u8]) -> u64 {
    b.iter()
        .rev()
        .fold(0u64, |a, x| a * 100 + ((x >> 4) * 10 + (x & 15)) as u64)
}

fn bcd_le(mut v: u64, n: usize) -> Vec<u8> {
    (0..n)
        .map(|_| {
            let d = v % 100;
            v /= 100;
            (((d / 10) << 4) | (d % 10)) as u8
        })
        .collect()
}

fn tone_of(b: &[u8]) -> f32 {
    // 3 octets BCD gros-boutiste : 00 08 85 = 88,5 Hz
    let v = b
        .iter()
        .fold(0u32, |a, x| a * 100 + ((x >> 4) * 10 + (x & 15)) as u32);
    v as f32 / 10.0
}

fn tone_bytes(t: f32) -> [u8; 3] {
    let v = (t * 10.0).round() as u32;
    let d = |n: u32| (((n / 10) << 4) | (n % 10)) as u8;
    [d(v / 10000 % 100), d(v / 100 % 100), d(v % 100)]
}

const I_MODES: &[(&str, u8)] = &[
    ("LSB", 0),
    ("USB", 1),
    ("AM", 2),
    ("CW", 3),
    ("RTTY", 4),
    ("FM", 5),
    ("CW-R", 7),
    ("RTTY-R", 8),
    ("DV", 0x17),
];

pub fn icom_parse(ch: u32, body: &[u8]) -> Option<Mem> {
    if body.is_empty() || body[0] == 0xFF {
        return None;
    }
    let (blk, _nb, tag) = layout(body.len())?;
    let b = &body[1..1 + blk];
    let hz = unbcd_le(&b[0..5]);
    let base = I_MODES
        .iter()
        .find(|(_, c)| *c == b[5])
        .map(|(m, _)| *m)
        .unwrap_or("USB");
    let narrow = b[6] >= 2;
    let (data, dup, tone) = if blk == SHORT {
        (b[7] >> 4 != 0, 0, b[7] & 15)
    } else {
        (b[7] != 0, b[8] >> 4, b[8] & 15)
    };
    let mode = match (base, data, narrow) {
        ("USB", true, _) => "DATA-U",
        ("LSB", true, _) => "DATA-L",
        ("FM", true, _) => "DATA-FM",
        ("FM", false, true) => "FM-N",
        ("AM", false, true) => "AM-N",
        ("RTTY", _, _) => "RTTY-L",
        ("RTTY-R", _, _) => "RTTY-U",
        (m, _, _) => m,
    }
    .to_string();
    let (rt, tsq) = if blk == SHORT {
        (&b[8..11], &b[11..14])
    } else {
        (&b[10..13], &b[13..16])
    };
    let (tone_mode, tone_hz) = match tone {
        1 => ("Tone", tone_of(rt)),
        2 => ("TSQ", tone_of(tsq)),
        3 => ("DCS", 0.0),
        _ => ("", tone_of(rt)),
    };
    let offset = if blk == LONG {
        unbcd_le(&b[20..23]) * 100
    } else {
        repeater_offset(hz)
    };
    Some(Mem {
        ch,
        name: String::from_utf8_lossy(&body[body.len() - tag..])
            .trim()
            .to_string(),
        hz,
        mode,
        shift: match dup {
            1 => "-",
            2 => "+",
            _ => "",
        }
        .to_string(),
        offset: if offset == 0 {
            repeater_offset(hz)
        } else {
            offset
        },
        tone_mode: tone_mode.to_string(),
        tone: if tone_hz > 60.0 { tone_hz } else { 88.5 },
        raw: body.iter().map(|x| format!("{x:02x}")).collect(),
        dirty: false,
    })
}

/// Corps d'écriture (sans le numéro de canal), à partir du canal lu ou d'un modèle lu sur le poste
pub fn icom_build(m: &Mem, template_hex: &str) -> Result<Vec<u8>, String> {
    let tpl = if m.raw.len() > 20 {
        &m.raw
    } else {
        template_hex
    };
    let mut d: Vec<u8> = (0..tpl.len() / 2)
        .filter_map(|i| u8::from_str_radix(&tpl[2 * i..2 * i + 2], 16).ok())
        .collect();
    let (blk, nb, tag) = layout(d.len())
        .ok_or("lisez d'abord les mémoires du poste : un canal programmé sert de modèle")?;
    d[0] = 0x00; // pas de sélection, pas de split
    let (base, data, narrow) = match m.mode.as_str() {
        "DATA-U" => ("USB", true, false),
        "DATA-L" => ("LSB", true, false),
        "DATA-FM" => ("FM", true, false),
        "FM-N" => ("FM", false, true),
        "AM-N" => ("AM", false, true),
        "RTTY-L" => ("RTTY", false, false),
        "RTTY-U" => ("RTTY-R", false, false),
        "C4FM" => ("FM", false, false),
        m => (m, false, false),
    };
    let code = I_MODES
        .iter()
        .find(|(x, _)| *x == base)
        .map(|(_, c)| *c)
        .unwrap_or(1);
    let tone = match m.tone_mode.as_str() {
        "Tone" => 1,
        "TSQ" => 2,
        "DCS" if blk == LONG => 3,
        _ => 0,
    };
    let dup = match m.shift.as_str() {
        "-" => 1,
        "+" => 2,
        _ => 0,
    };
    for k in 0..nb {
        let o = 1 + k * blk;
        d[o..o + 5].copy_from_slice(&bcd_le(m.hz, 5));
        d[o + 5] = code;
        d[o + 6] = if narrow { 2 } else { 1 };
        if blk == SHORT {
            d[o + 7] = ((data as u8) << 4) | tone;
            if tone > 0 {
                d[o + 8..o + 11].copy_from_slice(&tone_bytes(m.tone));
                d[o + 11..o + 14].copy_from_slice(&tone_bytes(m.tone));
            }
        } else {
            d[o + 7] = data as u8;
            d[o + 8] = (dup << 4) | tone;
            if tone > 0 {
                d[o + 10..o + 13].copy_from_slice(&tone_bytes(m.tone));
                d[o + 13..o + 16].copy_from_slice(&tone_bytes(m.tone));
            }
            if dup > 0 {
                d[o + 20..o + 23].copy_from_slice(&bcd_le(m.offset / 100, 3));
            }
        }
    }
    let n = d.len();
    let name = format!("{:<w$}", clean_tag(&m.name, tag), w = tag);
    d[n - tag..].copy_from_slice(name.as_bytes());
    Ok(d)
}

/// Adressage d'un canal Icom : groupe (IC-705, IC-905) ou bande (IC-9700) devant le numéro
pub fn icom_payload(model: &str, group: u32, ch: u32) -> Vec<u8> {
    let b2 = |v: u32| {
        [
            (((v / 1000 % 10) << 4) | (v / 100 % 10)) as u8,
            (((v / 10 % 10) << 4) | (v % 10)) as u8,
        ]
    };
    let mut out = vec![];
    match model {
        "ic705" | "ic905" => out.extend_from_slice(&b2(group)),
        "ic9700" => out.push((group.clamp(1, 3)) as u8),
        _ => {}
    }
    out.extend_from_slice(&b2(ch));
    out
}

/// Plage de canaux lus selon le poste
pub fn channel_range(model: &str) -> (u32, u32) {
    match model {
        "ft991a" | "ft991" => (1, 117),
        m if m.starts_with("ft") => (1, 99),
        _ => (1, 99),
    }
}

/// Ce poste sait-il lire et écrire ses mémoires par OndeLog ?
pub fn rig_supported(proto: crate::cat::Proto) -> bool {
    matches!(proto, crate::cat::Proto::Icom | crate::cat::Proto::YaesuNew)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn yaesu_roundtrip() {
        let body = format!(
            "{}{}{}{}{}{}{}",
            "005145600000+0000", "00", "4", "0", "0", "00", "20REL F5ZZZ   "
        );
        let m = yaesu_parse(&body).unwrap();
        assert_eq!(
            (
                m.ch,
                m.hz,
                m.mode.as_str(),
                m.shift.as_str(),
                m.name.as_str()
            ),
            (5, 145_600_000, "FM", "-", "REL F5ZZZ")
        );
        let mut m2 = m.clone();
        m2.name = "Relais Nice é".into();
        m2.mode = "FM-N".into();
        let b = yaesu_build(&m2);
        assert_eq!(b.len(), 38);
        let back = yaesu_parse(&b).unwrap();
        assert_eq!(
            (back.name.as_str(), back.mode.as_str()),
            ("Relais Nice", "FM-N")
        );
        assert_eq!(
            yaesu_build(&Mem {
                ch: 7,
                hz: 7_074_000,
                mode: "DATA-U".into(),
                ..Default::default()
            })
            .len(),
            38
        );
    }

    #[test]
    fn icom_roundtrip() {
        // IC-7300 : sélection + 2 blocs courts + nom de 10
        let mut body = vec![0u8];
        for _ in 0..2 {
            body.extend_from_slice(&bcd_le(14_074_000, 5));
            body.extend_from_slice(&[1, 1, 0x10, 0, 0x08, 0x85, 0, 0x08, 0x85]);
        }
        body.extend_from_slice(b"FT8 20m   ");
        let m = icom_parse(12, &body).unwrap();
        assert_eq!(
            (m.hz, m.mode.as_str(), m.name.as_str()),
            (14_074_000, "DATA-U", "FT8 20m")
        );
        let mut m2 = m.clone();
        m2.hz = 145_500_000;
        m2.mode = "FM".into();
        m2.tone_mode = "Tone".into();
        m2.tone = 67.0;
        let d = icom_build(&m2, "").unwrap();
        let back = icom_parse(12, &d).unwrap();
        assert_eq!(
            (
                back.hz,
                back.mode.as_str(),
                back.tone_mode.as_str(),
                back.tone
            ),
            (145_500_000, "FM", "Tone", 67.0)
        );
        assert_eq!(icom_payload("ic7300", 0, 12), vec![0x00, 0x12]);
        assert_eq!(icom_payload("ic705", 3, 99), vec![0x00, 0x03, 0x00, 0x99]);
    }

    #[test]
    fn csv_roundtrip() {
        let m = vec![Mem {
            ch: 1,
            name: "R7".into(),
            hz: 145_775_000,
            mode: "FM".into(),
            shift: "-".into(),
            offset: 600_000,
            tone_mode: "Tone".into(),
            tone: 88.5,
            ..Default::default()
        }];
        let c = to_csv(&m).unwrap();
        let back = from_csv(&c).unwrap();
        assert_eq!(
            (
                back[0].hz,
                back[0].shift.as_str(),
                back[0].offset,
                back[0].tone
            ),
            (145_775_000, "-", 600_000, 88.5)
        );
        assert_eq!(parse_hz("145,600.000"), Some(145_600_000));
        assert_eq!(parse_hz("7074"), Some(7_074_000));
        assert_eq!(fmt_hz(145_600_000), "145,600.000");
    }
}

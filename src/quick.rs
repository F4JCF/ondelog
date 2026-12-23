//! Saisie rapide d'un QSO sur une seule ligne, dans la case Indicatif :
//! « F4ABC 57 55 #012 Jean » puis Entrée.
//!
//! Le premier mot est l'indicatif. Les autres sont reconnus à leur forme, dans n'importe quel ordre :
//! reports (le premier envoyé, le second reçu), #numéro reçu en concours, locator, fréquence en MHz
//! (14.074) ou en kHz (7074k), bande (40m), mode (CW, SSB, FT8…), puissance (100w), heure UTC (1432z),
//! référence POTA / WWFF / SOTA / IOTA. Les mots restants : le premier est le prénom, la suite va
//! dans le commentaire.

#[derive(Debug, Default, PartialEq)]
pub struct Quick {
    pub call: String,
    pub rst_sent: Option<String>,
    pub rst_rcvd: Option<String>,
    pub srx: Option<String>,
    pub grid: Option<String>,
    /// MHz
    pub freq: Option<f64>,
    pub band: Option<String>,
    pub mode: Option<String>,
    pub pwr: Option<String>,
    /// HH:MM
    pub time: Option<String>,
    /// (programme, référence)
    pub reference: Option<(String, String)>,
    /// contact par le satellite QO-100
    pub qo100: bool,
    pub name: Option<String>,
    pub comment: Option<String>,
}

/// Une ligne contient-elle plus qu'un indicatif ?
pub fn is_line(text: &str) -> bool {
    text.split_whitespace().count() > 1
}

/// L'indicatif seul (premier mot), pour la recherche et les doublons pendant la frappe
pub fn first_word(text: &str) -> String {
    text.split_whitespace().next().unwrap_or("").to_uppercase()
}

/// Met l'indicatif en majuscules sans toucher au reste de la ligne (prénom, commentaire)
pub fn upper_call(text: &str) -> String {
    let start = text.len() - text.trim_start().len();
    let rest = &text[start..];
    match rest.find(char::is_whitespace) {
        Some(i) => format!("{}{}{}", &text[..start], rest[..i].to_uppercase(), &rest[i..]),
        None => text.to_uppercase(),
    }
}

fn all(s: &str, f: impl Fn(char) -> bool) -> bool {
    !s.is_empty() && s.chars().all(f)
}

fn is_rst(t: &str) -> bool {
    let d = t.strip_prefix(['-', '+']).unwrap_or(t);
    let u = d.to_uppercase();
    // 59, 599, 5NN (CW abrégé), -12 (FT8)
    (all(d, |c| c.is_ascii_digit()) && d.len() <= 3)
        || (u.len() == 3 && u.starts_with('5') && u.ends_with("NN"))
        || (u.len() == 3 && u.starts_with('5') && u.get(1..2).is_some_and(|c| c.chars().all(|c| c.is_ascii_digit())) && u.ends_with('N'))
}

fn is_grid(t: &str) -> bool {
    let c: Vec<char> = t.to_uppercase().chars().collect();
    let pair = |a: char, b: char, lo: char, hi: char| (lo..=hi).contains(&a) && (lo..=hi).contains(&b);
    (c.len() == 4 || c.len() == 6 || c.len() == 8)
        && pair(c[0], c[1], 'A', 'R')
        && c[2].is_ascii_digit()
        && c[3].is_ascii_digit()
        && (c.len() < 6 || pair(c[4], c[5], 'A', 'X'))
        && (c.len() < 8 || (c[6].is_ascii_digit() && c[7].is_ascii_digit()))
}

fn freq_of(t: &str) -> Option<f64> {
    let l = t.to_lowercase().replace(',', ".");
    if let Some(k) = l.strip_suffix("khz").or_else(|| l.strip_suffix('k')) {
        return k.parse::<f64>().ok().filter(|v| *v >= 100.0).map(|v| v / 1000.0);
    }
    let m = l.strip_suffix("mhz").unwrap_or(&l);
    if !m.contains('.') {
        return None;
    }
    m.parse::<f64>().ok().filter(|v| (0.1..=250_000.0).contains(v))
}

fn band_of(t: &str) -> Option<String> {
    let l = t.to_lowercase();
    crate::bands::BANDS.iter().find(|b| b.0 == l).map(|b| b.0.to_string())
}

fn mode_of(t: &str) -> Option<String> {
    let u = t.to_uppercase();
    let m = match u.as_str() {
        "USB" | "LSB" | "BLU" | "PHONE" | "SSB" => "SSB",
        "PSK31" => "PSK",
        "DV" => "DIGITALVOICE",
        _ => u.as_str(),
    };
    crate::bands::MODES.iter().find(|x| **x == m).map(|x| x.to_string())
}

fn pwr_of(t: &str) -> Option<String> {
    let l = t.to_lowercase().replace(',', ".");
    let w = l.strip_suffix('w')?;
    w.parse::<f64>().ok().filter(|v| *v > 0.0).map(|_| w.to_string())
}

fn time_of(t: &str) -> Option<String> {
    let l = t.to_lowercase();
    let (h, m) = if let Some(z) = l.strip_suffix('z') {
        if z.len() != 4 || !all(z, |c| c.is_ascii_digit()) {
            return None;
        }
        (z.get(0..2)?.to_string(), z.get(2..4)?.to_string())
    } else {
        let (h, m) = l.split_once(['h', ':'])?;
        if !all(h, |c| c.is_ascii_digit()) || h.len() > 2 || m.len() != 2 || !all(m, |c| c.is_ascii_digit()) {
            return None;
        }
        (format!("{h:0>2}"), m.to_string())
    };
    let (hh, mm): (u32, u32) = (h.parse().ok()?, m.parse().ok()?);
    (hh < 24 && mm < 60).then(|| format!("{hh:02}:{mm:02}"))
}

fn ref_of(t: &str) -> Option<(String, String)> {
    let u = t.to_uppercase();
    let (pre, num) = u.split_once('-')?;
    if !all(num, |c| c.is_ascii_digit()) {
        return None;
    }
    let alnum = |s: &str| all(s, |c| c.is_ascii_alphanumeric());
    // SOTA : F/AB-123
    if let Some((a, r)) = pre.split_once('/') {
        if alnum(a) && a.len() <= 3 && r.len() == 2 && all(r, |c| c.is_ascii_alphabetic()) && num.len() == 3 {
            return Some(("SOTA".into(), u));
        }
        return None;
    }
    if !alnum(pre) {
        return None;
    }
    if ["AF", "AN", "AS", "EU", "NA", "OC", "SA"].contains(&pre) && num.len() == 3 {
        return Some(("IOTA".into(), u));
    }
    if pre.len() >= 3 && pre.len() <= 5 && pre.ends_with("FF") && num.len() == 4 {
        return Some(("WWFF".into(), u));
    }
    if (1..=4).contains(&pre.len()) && (4..=5).contains(&num.len()) {
        return Some(("POTA".into(), u));
    }
    None
}

pub fn parse(line: &str) -> Quick {
    let mut q = Quick::default();
    let mut words = line.split_whitespace();
    q.call = words.next().unwrap_or("").to_uppercase();
    let mut rest: Vec<&str> = vec![];
    for w in words {
        if !q.qo100 && (w.eq_ignore_ascii_case("QO-100") || w.eq_ignore_ascii_case("QO100")) {
            q.qo100 = true;
            continue;
        }
        if let Some(n) = w.strip_prefix('#') {
            if !n.is_empty() {
                q.srx = Some(n.to_uppercase());
                continue;
            }
        }
        if rest.is_empty() && q.rst_rcvd.is_none() && is_rst(w) {
            let v = w.to_uppercase();
            if q.rst_sent.is_none() {
                q.rst_sent = Some(v);
            } else {
                q.rst_rcvd = Some(v);
            }
        } else if q.grid.is_none() && is_grid(w) {
            q.grid = Some(w.to_uppercase());
        } else if let Some(f) = freq_of(w).filter(|_| q.freq.is_none()) {
            q.freq = Some(f);
        } else if let Some(b) = band_of(w).filter(|_| q.band.is_none()) {
            q.band = Some(b);
        } else if let Some(m) = mode_of(w).filter(|_| q.mode.is_none() && rest.is_empty()) {
            q.mode = Some(m);
        } else if let Some(p) = pwr_of(w).filter(|_| q.pwr.is_none()) {
            q.pwr = Some(p);
        } else if let Some(t) = time_of(w).filter(|_| q.time.is_none()) {
            q.time = Some(t);
        } else if let Some(r) = ref_of(w).filter(|_| q.reference.is_none()) {
            q.reference = Some(r);
        } else {
            rest.push(w);
        }
    }
    if let Some((first, more)) = rest.split_first() {
        q.name = Some(first.to_string());
        if !more.is_empty() {
            q.comment = Some(more.join(" "));
        }
    }
    q
}

/// Ce qui sera noté, pour l'aperçu sous la case Indicatif
pub fn summary(q: &Quick) -> String {
    let mut v: Vec<String> = vec![q.call.clone()];
    if q.rst_sent.is_some() || q.rst_rcvd.is_some() {
        v.push(format!("RST {} / {}", q.rst_sent.as_deref().unwrap_or("–"), q.rst_rcvd.as_deref().unwrap_or("–")));
    }
    if let Some(x) = &q.srx {
        v.push(format!("n° reçu {x}"));
    }
    if let Some(x) = &q.mode {
        v.push(x.clone());
    }
    if q.qo100 {
        v.push(crate::qo100::NAME.into());
    }
    if let Some(x) = q.freq {
        v.push(format!("{x:.4} MHz").replace('.', crate::i18n::comma()));
    }
    if let Some(x) = &q.band {
        v.push(x.clone());
    }
    if let Some(x) = &q.grid {
        v.push(x.clone());
    }
    if let Some((p, r)) = &q.reference {
        v.push(format!("{p} {r}"));
    }
    if let Some(x) = &q.time {
        v.push(format!("{x} UTC"));
    }
    if let Some(x) = &q.pwr {
        v.push(format!("{x} W"));
    }
    if let Some(x) = &q.name {
        v.push(format!("prénom {x}"));
    }
    if let Some(x) = &q.comment {
        v.push(format!("« {x} »"));
    }
    v.join(" · ")
}

impl crate::App {
    /// Remplit le formulaire d'après une ligne de saisie rapide (appelé à l'enregistrement)
    pub(crate) fn quick_apply(&mut self) {
        let p = parse(&self.form.q.call);
        if p.qo100 && self.form.editing {
            self.form.q.extra.insert("SAT_NAME".into(), crate::qo100::NAME.into());
        } else if p.qo100 && !self.qo100 {
            self.qo100_set(true);
            // fréquence du poste à travers le transverter, s'il y en a un
            let lo = self.shared.settings().qo100_lo;
            let rig = self.shared.status(|s| s.rig.as_ref().map(|r| r.freq));
            if let Some(up) = rig.and_then(|f| crate::qo100::from_rig(f, lo)) {
                self.form.freq = format!("{up:.4}");
            }
        }
        let f = &mut self.form;
        f.q.call = p.call;
        if let Some(m) = p.mode {
            if m != f.q.mode {
                f.q.rst_sent = crate::bands::default_rst(&m).into();
                f.q.rst_rcvd = crate::bands::default_rst(&m).into();
                f.q.mode = m;
            }
        }
        // « 5NN » : les chiffres en toutes lettres
        let rst = |s: String| s.replace('N', "9");
        if let Some(s) = p.rst_sent {
            f.q.rst_sent = rst(s);
        }
        if let Some(r) = p.rst_rcvd {
            f.q.rst_rcvd = rst(r);
        }
        if let Some(s) = p.srx {
            f.srx = s;
        }
        if let Some(g) = p.grid {
            f.q.gridsquare = g;
        }
        if let Some(fr) = p.freq {
            f.freq = format!("{fr:.4}");
            f.q.band = crate::bands::band_for(fr).unwrap_or("").to_string();
        }
        if let Some(b) = p.band {
            f.q.band = b;
            if p.freq.is_none() {
                // fréquence du poste d'une autre bande : on l'oublie plutôt que d'enregistrer une incohérence
                let fr: f64 = f.freq.trim().replace(',', ".").parse().unwrap_or(0.0);
                if crate::bands::band_for(fr) != Some(f.q.band.as_str()) {
                    f.freq.clear();
                }
            }
        }
        if let Some(w) = p.pwr {
            f.q.tx_pwr = w;
        }
        if let Some(t) = p.time {
            let now = chrono::Utc::now();
            let mut day = now.date_naive();
            // une heure « dans le futur » est celle d'hier (QSO noté après minuit)
            if t > now.format("%H:%M").to_string() {
                day = day.pred_opt().unwrap_or(day);
            }
            f.date = day.format("%Y-%m-%d").to_string();
            f.time = format!("{t}:00");
            f.auto_time = false;
        }
        if let Some((prog, r)) = p.reference {
            f.p2p_prog = prog;
            f.p2p_ref = r;
        }
        if let Some(n) = p.name {
            f.q.name = n;
        }
        if let Some(c) = p.comment {
            f.q.comment = if f.q.comment.trim().is_empty() { c } else { format!("{} {c}", f.q.comment.trim()) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exemple() {
        let q = parse("f4abc 57 55 #012 Jean");
        assert_eq!(q.call, "F4ABC");
        assert_eq!(q.rst_sent.as_deref(), Some("57"));
        assert_eq!(q.rst_rcvd.as_deref(), Some("55"));
        assert_eq!(q.srx.as_deref(), Some("012"));
        assert_eq!(q.name.as_deref(), Some("Jean"));
        assert_eq!(q.comment, None);
    }

    #[test]
    fn tout() {
        let q = parse("EA8AB/P 5nn 599 cw 7032k jn33mo fr-0012 1432z 5w Paco antenne verticale");
        assert_eq!(q.call, "EA8AB/P");
        assert_eq!(q.rst_sent.as_deref(), Some("5NN"));
        assert_eq!(q.rst_rcvd.as_deref(), Some("599"));
        assert_eq!(q.mode.as_deref(), Some("CW"));
        assert!((q.freq.unwrap() - 7.032).abs() < 1e-9);
        assert_eq!(q.grid.as_deref(), Some("JN33MO"));
        assert_eq!(q.reference, Some(("POTA".into(), "FR-0012".into())));
        assert_eq!(q.time.as_deref(), Some("14:32"));
        assert_eq!(q.pwr.as_deref(), Some("5"));
        assert_eq!(q.name.as_deref(), Some("Paco"));
        assert_eq!(q.comment.as_deref(), Some("antenne verticale"));
    }

    #[test]
    fn qo100() {
        let q = parse("F4ABC 59 57 qo-100 10489.68 Jean");
        assert!(q.qo100 && !parse("F4ABC 59 57 Jean").qo100);
        assert_eq!((q.freq, q.name.as_deref()), (Some(10489.68), Some("Jean")));
        assert_eq!(q.reference, None);
    }

    #[test]
    fn references_et_ft8() {
        assert_eq!(parse("X ffff-0123").reference, Some(("WWFF".into(), "FFFF-0123".into())));
        assert_eq!(parse("X f/am-001").reference, Some(("SOTA".into(), "F/AM-001".into())));
        assert_eq!(parse("X eu-005").reference, Some(("IOTA".into(), "EU-005".into())));
        let q = parse("K1ABC -12 +03 ft8 14.074 40m 9h05");
        assert_eq!((q.rst_sent.as_deref(), q.rst_rcvd.as_deref()), (Some("-12"), Some("+03")));
        assert_eq!(q.mode.as_deref(), Some("FT8"));
        assert_eq!(q.band.as_deref(), Some("40m"));
        assert_eq!(q.time.as_deref(), Some("09:05"));
        assert_eq!(upper_call("f4abc jean des bois"), "F4ABC jean des bois");
        assert!(!is_line("F4ABC "));
    }
}

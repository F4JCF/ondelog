//! Langue de l'interface. Le logiciel est écrit en français ; en anglais, les textes sont traduits au moment
//! où ils s'affichent (tr), d'après la table i18n_en.tsv : « français<TAB>anglais » par ligne. Une entrée qui
//! contient {} est un modèle : « Poste non connecté : {} » traduit aussi « Poste non connecté : port absent »,
//! et la partie variable est traduite à son tour.
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;

pub const LANGS: &[(&str, &str)] = &[("fr", "Français"), ("en", "English")];

static EN: AtomicBool = AtomicBool::new(false);

pub fn set_lang(code: &str) {
    EN.store(code == "en", Ordering::SeqCst);
    CACHE.with(|c| c.borrow_mut().clear());
}

pub fn en() -> bool {
    EN.load(Ordering::Relaxed)
}

/// Séparateur décimal de la langue : virgule en français, point en anglais
pub fn comma() -> &'static str {
    if en() {
        "."
    } else {
        ","
    }
}

struct Table {
    exact: HashMap<&'static str, &'static str>,
    /// (morceaux fixes du modèle, traduction avec {})
    templates: Vec<(Vec<&'static str>, &'static str)>,
}

fn table() -> &'static Table {
    static T: OnceLock<Table> = OnceLock::new();
    T.get_or_init(|| {
        let mut exact = HashMap::new();
        let mut templates = vec![];
        for line in include_str!("i18n_en.tsv").lines() {
            let Some((fr, en)) = line.split_once('\t') else { continue };
            if fr.is_empty() || fr.starts_with('#') {
                continue;
            }
            if fr.contains("{}") {
                templates.push((fr.split("{}").collect::<Vec<_>>(), en));
            } else {
                exact.insert(fr, en);
            }
        }
        // les modèles les plus précis d'abord
        templates.sort_by_key(|t: &(Vec<&str>, &str)| std::cmp::Reverse(t.0.iter().map(|p| p.len()).sum::<usize>()));
        Table { exact, templates }
    })
}

thread_local! {
    static CACHE: RefCell<HashMap<String, String>> = RefCell::new(HashMap::new());
}

/// Fait correspondre un texte à un modèle découpé en morceaux fixes ; renvoie les parties variables
fn matches<'a>(parts: &[&str], s: &'a str) -> Option<Vec<&'a str>> {
    let first = parts.first()?;
    let mut rest = s.strip_prefix(first)?;
    let mut caps = vec![];
    for (i, p) in parts.iter().enumerate().skip(1) {
        let last = i == parts.len() - 1;
        if last {
            if p.is_empty() {
                caps.push(rest);
                rest = "";
            } else {
                let cap = rest.strip_suffix(p)?;
                caps.push(cap);
                rest = "";
            }
        } else {
            if p.is_empty() {
                return None; // deux {} collés : ambigu
            }
            let at = rest.find(p)?;
            caps.push(&rest[..at]);
            rest = &rest[at + p.len()..];
        }
    }
    rest.is_empty().then_some(caps)
}

fn translate(s: &str, depth: u8) -> String {
    let t = table();
    if let Some(e) = t.exact.get(s) {
        return e.to_string();
    }
    if depth < 3 && s.len() < 2000 {
        for (parts, en) in &t.templates {
            if let Some(caps) = matches(parts, s) {
                let mut out = String::new();
                let mut it = en.split("{}");
                if let Some(f) = it.next() {
                    out.push_str(f);
                }
                for (i, piece) in it.enumerate() {
                    let c = caps.get(i).copied().unwrap_or("");
                    out.push_str(&translate(c, depth + 1));
                    out.push_str(piece);
                }
                return out;
            }
        }
        // texte en plusieurs lignes : chaque ligne à part
        if s.contains('\n') {
            return s.split('\n').map(|l| translate(l, depth + 1)).collect::<Vec<_>>().join("\n");
        }
    }
    s.to_string()
}

/// Traduit un texte pour l'affichage (en français : le texte tel quel)
pub fn tr<S: AsRef<str>>(s: S) -> String {
    let s = s.as_ref();
    if !en() || s.is_empty() {
        return s.to_string();
    }
    CACHE.with(|c| {
        if let Some(v) = c.borrow().get(s) {
            return v.clone();
        }
        let v = translate(s, 0);
        let mut c = c.borrow_mut();
        if c.len() > 20_000 {
            c.clear();
        }
        c.insert(s.to_string(), v.clone());
        v
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modeles() {
        assert_eq!(matches(&["Poste non connecté : ", ""], "Poste non connecté : port absent"), Some(vec!["port absent"]));
        assert_eq!(matches(&["", " QSO"], "12 QSO"), Some(vec!["12"]));
        assert_eq!(matches(&["A ", " B ", ""], "A 1 B 2"), Some(vec!["1", "2"]));
        assert_eq!(matches(&["A ", " B"], "A 1 C"), None);
        // chaque ligne de la table : deux colonnes, mêmes {} des deux côtés
        for (n, line) in include_str!("i18n_en.tsv").lines().enumerate() {
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let (fr, en) = line.split_once('\t').unwrap_or_else(|| panic!("ligne {} sans tabulation : {line}", n + 1));
            assert!(!en.is_empty() && !en.contains('\t'), "ligne {} : {line}", n + 1);
            assert_eq!(fr.matches("{}").count(), en.matches("{}").count(), "ligne {} : {line}", n + 1);
        }
        set_lang("en");
        assert_eq!(tr("Enregistrer"), "Save");
        set_lang("fr");
        assert_eq!(tr("Enregistrer"), "Enregistrer");
    }
}

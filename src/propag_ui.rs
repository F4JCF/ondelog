//! Fenêtre « Prévision de propagation » : vers un pays (ou un indicatif, un locator), heure par heure et bande par bande.
use crate::propag::{self, Forecast, Mode, BANDS};
use crate::theme;
use chrono::{Duration, Local, NaiveDate, TimeZone, Timelike, Utc};
use eframe::egui::{self, Color32, RichText};

#[derive(Default)]
pub struct PropagUi {
    pub open: bool,
    /// texte saisi : pays, indicatif, préfixe ou locator
    pub query: String,
    /// jour (0 = aujourd'hui)
    day: i64,
    mode: Option<Mode>,
    /// flux solaire choisi à la main (sinon celui du jour)
    sfi: Option<f64>,
    cache: Option<(String, Target, Forecast)>,
}

#[derive(Clone)]
pub struct Target {
    pub label: String,
    pub dxcc: u32,
    pub flag: i32,
    pub pos: (f64, f64),
}

fn fold(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            'é' | 'è' | 'ê' | 'ë' | 'É' | 'È' => 'e',
            'à' | 'â' | 'ä' => 'a',
            'î' | 'ï' => 'i',
            'ô' | 'ö' => 'o',
            'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            c => c.to_ascii_lowercase(),
        })
        .collect()
}

/// Noms français des pays les plus courants (code ISO -> nom), pour la recherche
const FR_NAMES: &[(&str, &str)] = &[
    ("us", "États-Unis|USA"),
    ("jp", "Japon"),
    ("au", "Australie"),
    ("de", "Allemagne"),
    ("es", "Espagne"),
    ("it", "Italie"),
    ("gb", "Angleterre|Royaume-Uni"),
    ("ie", "Irlande"),
    ("be", "Belgique"),
    ("nl", "Pays-Bas"),
    ("ch", "Suisse"),
    ("at", "Autriche"),
    ("pt", "Portugal"),
    ("br", "Brésil"),
    ("ar", "Argentine"),
    ("cl", "Chili"),
    ("mx", "Mexique"),
    ("ca", "Canada"),
    ("cn", "Chine"),
    ("in", "Inde"),
    ("ru", "Russie"),
    ("za", "Afrique du Sud"),
    ("nz", "Nouvelle-Zélande"),
    ("gr", "Grèce"),
    ("tr", "Turquie"),
    ("ma", "Maroc"),
    ("dz", "Algérie"),
    ("tn", "Tunisie"),
    ("eg", "Égypte"),
    ("sn", "Sénégal"),
    ("ci", "Côte d'Ivoire"),
    ("cm", "Cameroun"),
    ("ml", "Mali"),
    ("ne", "Niger"),
    ("td", "Tchad"),
    ("mg", "Madagascar"),
    ("re", "La Réunion"),
    ("mq", "Martinique"),
    ("gp", "Guadeloupe"),
    ("gf", "Guyane"),
    ("nc", "Nouvelle-Calédonie"),
    ("pf", "Polynésie française"),
    ("pm", "Saint-Pierre-et-Miquelon"),
    ("yt", "Mayotte"),
    ("se", "Suède"),
    ("no", "Norvège"),
    ("fi", "Finlande"),
    ("dk", "Danemark"),
    ("is", "Islande"),
    ("pl", "Pologne"),
    ("cz", "Tchéquie"),
    ("sk", "Slovaquie"),
    ("hu", "Hongrie"),
    ("ro", "Roumanie"),
    ("bg", "Bulgarie"),
    ("hr", "Croatie"),
    ("si", "Slovénie"),
    ("rs", "Serbie"),
    ("ua", "Ukraine"),
    ("by", "Biélorussie"),
    ("lt", "Lituanie"),
    ("lv", "Lettonie"),
    ("ee", "Estonie"),
    ("kr", "Corée du Sud"),
    ("th", "Thaïlande"),
    ("id", "Indonésie"),
    ("ph", "Philippines"),
    ("vn", "Viêt Nam"),
    ("sg", "Singapour"),
    ("my", "Malaisie"),
    ("il", "Israël"),
    ("sa", "Arabie saoudite"),
    ("ae", "Émirats arabes unis"),
    ("cu", "Cuba"),
    ("ve", "Venezuela"),
    ("co", "Colombie"),
    ("pe", "Pérou"),
    ("uy", "Uruguay"),
    ("py", "Paraguay"),
    ("bo", "Bolivie"),
    ("ec", "Équateur"),
    ("lu", "Luxembourg"),
    ("mc", "Monaco"),
    ("ad", "Andorre"),
    ("mt", "Malte"),
    ("cy", "Chypre"),
];

/// Noms français (et surnoms comme « USA ») de l'entité, séparés par |
fn fr_names(e: &crate::dxcc::Entity) -> Option<&'static str> {
    let iso = crate::dxcc::iso(e.dxcc)?;
    if crate::dxcc::main_of_iso(iso) != Some(e.dxcc) {
        return None;
    }
    FR_NAMES.iter().find(|x| x.0 == iso).map(|x| x.1)
}

/// Nom français de l'entité s'il est connu
pub fn fr_name(e: &crate::dxcc::Entity) -> Option<&'static str> {
    fr_names(e).and_then(|n| n.split('|').next())
}

/// Pays dont le nom contient le texte (les noms commençant par le texte d'abord)
pub fn countries(q: &str) -> Vec<&'static crate::dxcc::Entity> {
    let f = fold(q.trim());
    if f.len() < 2 {
        return vec![];
    }
    let names = |e: &crate::dxcc::Entity| -> Vec<String> { std::iter::once(fold(&e.name)).chain(fr_names(e).into_iter().flat_map(|n| n.split('|')).map(fold)).collect() };
    let mut v: Vec<&crate::dxcc::Entity> = crate::dxcc::entities().filter(|e| names(e).iter().any(|n| n.contains(&f)) && crate::dxcc::position(e.dxcc).is_some()).collect();
    v.sort_by_key(|e| (!names(e).iter().any(|n| n.starts_with(&f)), e.name.len()));
    v.truncate(12);
    v
}

/// Comprend « Japan », « JA1ABC », « VK », « FN31pr »…
pub fn resolve(q: &str) -> Option<Target> {
    let q = q.trim();
    if q.is_empty() {
        return None;
    }
    let up = q.to_uppercase();
    let looks_grid = up.len() >= 4 && up.len() % 2 == 0 && {
        let c: Vec<char> = up.chars().collect();
        c[0].is_ascii_alphabetic() && c[1].is_ascii_alphabetic() && c[2].is_ascii_digit() && c[3].is_ascii_digit() && c[0] <= 'R' && c[1] <= 'R'
    };
    if looks_grid {
        if let Some(p) = crate::solar::grid_to_latlon(&up) {
            return Some(Target { label: format!("Locator {up}"), dxcc: 0, flag: -1, pos: p });
        }
    }
    // nom de pays exact ou unique
    let list = countries(q);
    if let Some(e) = list.iter().find(|e| fold(&e.name) == fold(q) || fr_names(e).map(|n| n.split('|').any(|x| fold(x) == fold(q))).unwrap_or(false)).or(if list.len() == 1 { list.first() } else { None }) {
        return Some(Target { label: e.name.clone(), dxcc: e.dxcc, flag: e.flag, pos: crate::dxcc::position(e.dxcc)? });
    }
    if up.chars().all(|c| c.is_ascii_alphanumeric() || c == '/') {
        if let Some(e) = crate::dxcc::lookup(&up) {
            if let Some(p) = crate::dxcc::position(e.dxcc) {
                let label = if up.len() > 3 { format!("{} ({up})", e.name) } else { e.name.clone() };
                return Some(Target { label, dxcc: e.dxcc, flag: e.flag, pos: p });
            }
        }
    }
    list.first().and_then(|e| Some(Target { label: e.name.clone(), dxcc: e.dxcc, flag: e.flag, pos: crate::dxcc::position(e.dxcc)? }))
}

pub fn cell_color(p: f64) -> Color32 {
    if p >= 0.7 {
        Color32::from_rgb(40, 160, 70)
    } else if p >= 0.35 {
        Color32::from_rgb(200, 160, 40)
    } else if p >= 0.15 {
        Color32::from_rgb(95, 70, 45)
    } else {
        Color32::from_rgb(28, 36, 52)
    }
}

impl super::App {
    /// Ouvre la fenêtre, préremplie avec l'indicatif en cours de saisie s'il y en a un
    pub(crate) fn propag_open(&mut self) {
        self.propag.open = true;
        let c = crate::quick::first_word(&self.form.q.call);
        if !c.is_empty() {
            self.propag.query = c;
        } else if let (true, Ok(q)) = (self.propag.query.is_empty(), std::env::var("ONDELOG_PROPAG")) {
            // essai sans clavier
            self.propag.query = q;
        }
    }

    pub(crate) fn propag_window(&mut self, ctx: &egui::Context) {
        if !self.propag.open {
            return;
        }
        let home = self.carte_home();
        let sol = self.shared.status.lock().unwrap().solar.clone();
        let sfi_today: f64 = sol.as_ref().and_then(|s| s.sfi.trim().parse().ok()).unwrap_or(0.0);
        let k: f64 = sol.as_ref().and_then(|s| s.k.trim().parse().ok()).unwrap_or(2.0);
        let mut pu = std::mem::take(&mut self.propag);
        let mode = *pu.mode.get_or_insert(Mode::Ssb);
        let sfi = pu.sfi.unwrap_or(if sfi_today > 0.0 { sfi_today } else { 120.0 });
        let date: NaiveDate = Utc::now().date_naive() + Duration::days(pu.day);
        let start = Utc.from_utc_datetime(&date.and_hms_opt(0, 0, 0).unwrap());
        let key = format!("{}|{}|{:?}|{sfi}|{k}|{:?}", pu.query.trim().to_uppercase(), date, mode, home);
        if pu.cache.as_ref().map(|c| c.0 != key).unwrap_or(true) {
            pu.cache = match (resolve(&pu.query), home) {
                (Some(t), Some(h)) => {
                    let fc = propag::forecast(h, t.pos, start, sfi, k, mode);
                    Some((key, t, fc))
                }
                _ => None,
            };
        }
        // nombre de QSO du carnet avec ce pays, par bande et par heure UTC
        let mut log = vec![[0u32; 24]; BANDS.len()];
        if let Some((_, t, _)) = &pu.cache {
            if t.dxcc != 0 {
                let id = t.dxcc.to_string();
                for q in self.qsos.iter().filter(|q| !q.deleted && q.extra.get("DXCC") == Some(&id)) {
                    let h: usize = q.start.get(11..13).and_then(|h| h.parse().ok()).unwrap_or(99);
                    if let (Some(b), true) = (BANDS.iter().position(|x| x.0.eq_ignore_ascii_case(&q.band)), h < 24) {
                        log[b][h] += 1;
                    }
                }
            }
        }
        let flags = (self.flags.id(), self.flags.size_vec2());
        let mut open = true;
        egui::Window::new(crate::i18n::tr("📡 Prévision de propagation"))
            .id(egui::Id::new("propag_win"))
            .open(&mut open)
            .default_size([880.0, 560.0])
            .resizable(true)
            .default_rect(crate::theme::full_rect()).show(ctx, |ui| {
            ui.set_min_height(crate::theme::full_rect().height() - 70.0);
                ui.horizontal(|ui| {
                    ui.label(crate::i18n::tr("Vers"));
                    ui.add_sized(
                        [220.0, 22.0],
                        egui::TextEdit::singleline(&mut pu.query).hint_text(RichText::new(crate::i18n::tr("pays, indicatif ou locator")).italics().color(Color32::from_gray(110))),
                    );
                    ui.separator();
                    ui.label(crate::i18n::tr("Jour"));
                    let dl = |d: i64| -> String {
                        match d {
                            0 => crate::i18n::tr("Aujourd'hui").to_string(),
                            1 => crate::i18n::tr("Demain").to_string(),
                            d => (Utc::now().date_naive() + Duration::days(d)).format("%d/%m/%Y").to_string(),
                        }
                    };
                    egui::ComboBox::from_id_salt("propag_day").selected_text(dl(pu.day)).show_ui(ui, |ui| {
                        for d in [0, 1, 2, 3, 7, 14, 30, 60, 90, 180] {
                            ui.selectable_value(&mut pu.day, d, dl(d));
                        }
                    });
                    ui.separator();
                    let mut m = mode;
                    egui::ComboBox::from_id_salt("propag_mode").selected_text(crate::i18n::tr(m.name())).show_ui(ui, |ui| {
                        for x in [Mode::Ssb, Mode::Cw, Mode::Digi] {
                            ui.selectable_value(&mut m, x, crate::i18n::tr(x.name()));
                        }
                    });
                    pu.mode = Some(m);
                    ui.separator();
                    ui.label(crate::i18n::tr("Flux solaire"));
                    let mut v = sfi;
                    if ui.add(egui::DragValue::new(&mut v).range(60.0..=300.0).speed(1.0)).on_hover_text(crate::i18n::tr("Flux solaire 10,7 cm du jour (hamqsl.com). Changez-le pour voir ce que donnerait un soleil plus ou moins actif.")).changed() {
                        pu.sfi = Some(v);
                    }
                    if pu.sfi.is_some() && sfi_today > 0.0 && ui.small_button(crate::i18n::tr("du jour")).clicked() {
                        pu.sfi = None;
                    }
                });
                // suggestions de pays pendant la frappe
                if pu.cache.as_ref().map(|c| fold(&c.1.label) != fold(&pu.query)).unwrap_or(true) {
                    let list = countries(&pu.query);
                    if list.len() > 1 {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new(crate::i18n::tr("Pays :")).small().color(theme::MUTED()));
                            for e in list {
                                if ui.small_button(crate::i18n::tr(&e.name)).clicked() {
                                    pu.query = e.name.clone();
                                }
                            }
                        });
                    }
                }
                if home.is_none() {
                    ui.colored_label(theme::ORANGE(), crate::i18n::tr("Indiquez le locator de votre station dans le profil (menu Station) pour calculer les trajets."));
                    return;
                }
                let Some((_, t, fc)) = &pu.cache else {
                    ui.add_space(8.0);
                    ui.label(RichText::new(crate::i18n::tr("Tapez un pays (« Japon », « Japan »), un préfixe (JA, VK, W6), un indicatif ou un locator.")).color(theme::MUTED()));
                    return;
                };
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    if t.flag >= 0 {
                        super::draw_flag(ui, flags, t.flag, 18.0);
                    }
                    let name = crate::dxcc::by_number(t.dxcc).and_then(fr_name).filter(|n| fold(n) != fold(&t.label)).map(|n| format!("{} · {n}", t.label)).unwrap_or_else(|| t.label.clone());
                    ui.label(RichText::new(crate::i18n::tr(name)).size(17.0).strong());
                    ui.label(RichText::new(crate::i18n::tr(format!(
                        "{} km · azimut {:.0}° (long chemin {:.0}°) · {} bond(s) · flux {:.0}, K {:.0}",
                        fc.dist_km.round() as i64,
                        fc.azimuth,
                        (fc.azimuth + 180.0) % 360.0,
                        fc.hops,
                        sfi,
                        k
                    )))
                    .color(theme::MUTED()));
                });
                ui.add_space(4.0);
                // grille : bandes en lignes, heures UTC en colonnes
                let now_h = if pu.day == 0 { Some(Utc::now().hour() as usize) } else { None };
                let cw = ((ui.available_width() - 60.0) / 24.0).clamp(22.0, 40.0);
                egui::Grid::new("propag_grid").spacing([2.0, 2.0]).show(ui, |ui| {
                    ui.label(RichText::new(crate::i18n::tr("UTC")).small().color(theme::MUTED()));
                    for h in 0..24 {
                        let txt = RichText::new(format!("{h:02}")).small().monospace();
                        ui.add_sized([cw, 14.0], egui::Label::new(if Some(h) == now_h { txt.strong().color(theme::CYAN()) } else { txt.color(theme::MUTED()) }));
                    }
                    ui.end_row();
                    ui.label(RichText::new(crate::i18n::tr("locale")).small().color(theme::MUTED()));
                    for h in 0..24 {
                        let lh = Local.from_utc_datetime(&(fc.hours[h].t.naive_utc())).hour();
                        ui.add_sized([cw, 14.0], egui::Label::new(RichText::new(format!("{lh:02}")).small().monospace().color(theme::MUTED())));
                    }
                    ui.end_row();
                    for (j, (b, _)) in BANDS.iter().enumerate() {
                        ui.label(RichText::new(*b).monospace().strong());
                        for h in 0..24 {
                            let hr = &fc.hours[h];
                            let p = hr.p[j];
                            let (rect, resp) = ui.allocate_exact_size(egui::vec2(cw, 18.0), egui::Sense::hover());
                            ui.painter().rect_filled(rect, 2.0, cell_color(p));
                            if Some(h) == now_h {
                                ui.painter().rect_stroke(rect, 2.0, egui::Stroke::new(1.5_f32, theme::CYAN()), egui::StrokeKind::Inside);
                            }
                            let n = log[j][h];
                            if n > 0 {
                                ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, n.to_string(), egui::FontId::proportional(10.0), Color32::WHITE);
                            }
                            resp.on_hover_text(crate::i18n::tr(format!(
                                "{b} à {h:02} h UTC : {:.0} % de chances d'ouverture\nMUF du trajet {:.1} MHz · LUF {:.1} MHz{}",
                                p * 100.0,
                                hr.muf,
                                hr.luf,
                                if n > 0 { format!("\n{n} QSO de votre carnet avec ce pays sur cette bande à cette heure") } else { String::new() }
                            )));
                        }
                        ui.end_row();
                    }
                });
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    for (p, l) in [(0.8, "bonne"), (0.5, "possible"), (0.2, "difficile"), (0.0, "fermée")] {
                        let (r, _) = ui.allocate_exact_size(egui::vec2(14.0, 14.0), egui::Sense::hover());
                        ui.painter().rect_filled(r, 2.0, cell_color(p));
                        ui.label(RichText::new(crate::i18n::tr(l)).small());
                        ui.add_space(6.0);
                    }
                    ui.label(RichText::new(crate::i18n::tr("· chiffre = QSO déjà faits avec ce pays à cette heure")).small().color(theme::MUTED()));
                });
                ui.add_space(6.0);
                theme::section(ui, "Meilleurs créneaux (heure UTC)");
                egui::Grid::new("propag_best").num_columns(2).spacing([14.0, 3.0]).show(ui, |ui| {
                    for (j, (b, _)) in BANDS.iter().enumerate() {
                        let w = propag::windows(fc, j, 0.5);
                        if w.is_empty() {
                            continue;
                        }
                        ui.label(RichText::new(*b).monospace().strong());
                        let txt: Vec<String> = w
                            .iter()
                            .map(|(a, z)| if a == z { crate::i18n::tr("toute la journée").to_string() } else { format!("{a:02} h – {z:02} h") })
                            .collect();
                        ui.label(txt.join(", "));
                        ui.end_row();
                    }
                });
                if fc.hours.iter().all(|h| h.p[BANDS.len() - 1] < 0.35) {
                    ui.label(RichText::new(crate::i18n::tr("6 m : pas d'ouverture F2 prévue ; les ouvertures en sporadique E (surtout de mai à août) ne se prévoient pas.")).small().color(theme::MUTED()));
                }
                ui.add_space(4.0);
                ui.label(RichText::new(crate::i18n::tr("Estimation simplifiée calculée par OndeLog d'après le flux solaire, l'indice K et la position du soleil le long du trajet (chemin court, antennes ordinaires). Ce n'est pas VOACAP : servez-vous-en pour choisir la bande et l'heure, pas comme une garantie.")).small().color(theme::MUTED()));
            });
        pu.open = open;
        self.propag = pu;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cibles() {
        assert_eq!(resolve("Japan").map(|t| t.dxcc), Some(339));
        assert_eq!(resolve("japon").map(|t| t.dxcc), Some(339));
        assert_eq!(resolve("Etats-Unis").map(|t| t.dxcc), Some(291));
        assert_eq!(resolve("USA").map(|t| t.dxcc), Some(291));
        assert_eq!(resolve("UR5ABC").map(|t| t.dxcc), Some(288));
        assert_eq!(resolve("JA1ABC").map(|t| t.dxcc), Some(339));
        assert_eq!(resolve("vk").map(|t| t.dxcc), Some(150));
        assert!(resolve("FN31pr").map(|t| t.dxcc == 0).unwrap_or(false));
        assert!(resolve("").is_none());
    }
}

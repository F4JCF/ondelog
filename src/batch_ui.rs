//! Recherche et correction en lot : trouver des QSO d'après plusieurs critères (ou prendre la sélection du
//! tableau), puis changer un champ sur tous à la fois (bande, mode, locator, indicatif station, puissance…),
//! avec aperçu avant / après et annulation de la dernière correction.
use super::{theme, App};
use crate::db::{Profile, Qso};
use eframe::egui::{self, RichText};
use egui_extras::{Column, TableBuilder};

/// Champs modifiables : (clé, libellé)
pub const FIELDS: &[(&str, &str)] = &[
    ("BAND", "Bande"),
    ("MODE", "Mode"),
    ("FREQ", "Fréquence (MHz)"),
    ("GRIDSQUARE", "Locator du correspondant"),
    ("MY_GRIDSQUARE", "Mon locator"),
    ("STATION_CALLSIGN", "Mon indicatif (station)"),
    ("CALL", "Indicatif du correspondant"),
    ("TX_PWR", "Puissance (W)"),
    ("RST_SENT", "RST envoyé"),
    ("RST_RCVD", "RST reçu"),
    ("NAME", "Nom"),
    ("QTH", "QTH"),
    ("COMMENT", "Commentaire"),
    ("TIME", "Date et heure (décalage)"),
    ("PROFILE", "Profil de station"),
    ("ADIF", "Autre champ ADIF…"),
];

#[derive(Clone, Copy, PartialEq, Default)]
pub enum Action {
    /// remplacer la valeur entière
    #[default]
    Set,
    /// remplacer un morceau de texte
    Replace,
    /// vider le champ
    Clear,
}

#[derive(Default)]
pub struct BatchUi {
    pub open: bool,
    /// true : on part de la sélection du tableau
    pub use_sel: bool,
    // critères
    pub call: String,
    pub band: String,
    pub mode: String,
    pub from: String,
    pub to: String,
    pub grid: String,
    pub no_grid: bool,
    pub comment: String,
    pub station: String,
    // correction
    pub field: usize,
    pub adif_name: String,
    pub action: Action,
    pub value: String,
    pub find: String,
    pub minutes: i64,
    pub confirm: bool,
    /// QSO affichés dans le carnet au moment d'ouvrir la fenêtre par le titre d'une colonne
    pub view: Vec<String>,
    pub use_view: bool,
    /// profils de station au moment de l'affichage (champ « Profil de station »)
    pub profiles: Vec<Profile>,
    /// QSO tels qu'ils étaient avant la dernière correction
    pub undo: Vec<Qso>,
}

fn get(q: &Qso, key: &str, adif: &str) -> String {
    match key {
        "BAND" => q.band.clone(),
        "MODE" => q.mode.clone(),
        "FREQ" => {
            if q.freq > 0.0 {
                format!("{:.4}", q.freq)
            } else {
                String::new()
            }
        }
        "GRIDSQUARE" => q.gridsquare.clone(),
        "MY_GRIDSQUARE" => q.my_gridsquare.clone(),
        "STATION_CALLSIGN" => q.station_callsign.clone(),
        "CALL" => q.call.clone(),
        "TX_PWR" => q.tx_pwr.clone(),
        "RST_SENT" => q.rst_sent.clone(),
        "RST_RCVD" => q.rst_rcvd.clone(),
        "NAME" => q.name.clone(),
        "QTH" => q.qth.clone(),
        "COMMENT" => q.comment.clone(),
        "TIME" => q.start.clone(),
        "PROFILE" => match q.extra.get("APP_ONDELOG_PROFILE") {
            Some(p) => format!("{p} ({})", q.station_callsign),
            None => q.station_callsign.clone(),
        },
        _ => q.extra.get(&adif.trim().to_uppercase()).cloned().unwrap_or_default(),
    }
}

/// Valeur normalisée pour le champ (majuscules pour indicatifs et locators, bande en minuscules…)
fn norm(key: &str, v: &str) -> String {
    let v = v.trim();
    match key {
        "CALL" | "STATION_CALLSIGN" | "MODE" => v.to_uppercase(),
        "BAND" => v.to_lowercase(),
        "GRIDSQUARE" | "MY_GRIDSQUARE" => {
            // AA00aa : 2 lettres majuscules, 2 chiffres, 2 lettres minuscules (usage ADIF courant : tout en majuscules)
            v.to_uppercase()
        }
        _ => v.to_string(),
    }
}

/// Vérifie une valeur avant de l'appliquer ; Err : message pour l'utilisateur
pub fn check(key: &str, v: &str) -> Result<(), String> {
    let v = v.trim();
    match key {
        "BAND" if !v.is_empty() && !crate::bands::BANDS.iter().any(|b| b.0.eq_ignore_ascii_case(v)) => Err(format!("bande inconnue : {v}")),
        "FREQ" if !v.is_empty() && v.replace(',', ".").parse::<f64>().map(|f| f <= 0.0).unwrap_or(true) => Err("fréquence en MHz, par exemple 14.074".into()),
        "GRIDSQUARE" | "MY_GRIDSQUARE" if !v.is_empty() && !grid_ok(v) => Err("locator de 4, 6 ou 8 caractères, par exemple JN18 ou JN18EU".into()),
        _ => Ok(()),
    }
}

fn grid_ok(g: &str) -> bool {
    let c: Vec<char> = g.to_uppercase().chars().collect();
    if ![4, 6, 8].contains(&c.len()) {
        return false;
    }
    c.iter().enumerate().all(|(i, ch)| match i {
        0 | 1 => ('A'..='R').contains(ch),
        2 | 3 | 6 | 7 => ch.is_ascii_digit(),
        _ => ch.is_ascii_alphabetic(),
    })
}

/// Applique la correction à une copie du QSO
pub fn apply(b: &BatchUi, q: &Qso) -> Qso {
    let key = FIELDS[b.field.min(FIELDS.len() - 1)].0;
    let mut q = q.clone();
    if key == "TIME" {
        if let Ok(t) = chrono::NaiveDateTime::parse_from_str(&q.start, "%Y-%m-%d %H:%M:%S") {
            q.start = (t + chrono::Duration::minutes(b.minutes)).format("%Y-%m-%d %H:%M:%S").to_string();
        }
        return q;
    }
    if key == "PROFILE" {
        let cur = q.extra.get("APP_ONDELOG_PROFILE").cloned().unwrap_or_default();
        if let Some(p) = b.profiles.iter().find(|p| p.name == b.value && p.name != cur) {
            p.reassign(b.profiles.iter().find(|p| p.name == cur), &mut q);
        }
        return q;
    }
    let old = get(&q, key, &b.adif_name);
    let new = match b.action {
        Action::Set => norm(key, &b.value),
        Action::Clear => String::new(),
        Action::Replace if b.find.is_empty() => old.clone(),
        Action::Replace => norm(key, &old.replace(b.find.trim(), b.value.trim())),
    };
    match key {
        "BAND" => q.band = new,
        "MODE" => q.mode = new,
        "FREQ" => {
            q.freq = new.replace(',', ".").parse().unwrap_or(0.0);
            // la bande suit la fréquence
            if let Some(bd) = crate::bands::band_for(q.freq) {
                q.band = bd.to_string();
            }
        }
        "GRIDSQUARE" => q.gridsquare = new,
        "MY_GRIDSQUARE" => q.my_gridsquare = new,
        "STATION_CALLSIGN" => q.station_callsign = new,
        "CALL" => q.call = new,
        "TX_PWR" => q.tx_pwr = new,
        "RST_SENT" => q.rst_sent = new,
        "RST_RCVD" => q.rst_rcvd = new,
        "NAME" => q.name = new,
        "QTH" => q.qth = new,
        "COMMENT" => q.comment = new,
        _ => {
            let k = b.adif_name.trim().to_uppercase();
            if !k.is_empty() {
                if new.is_empty() {
                    q.extra.remove(&k);
                } else {
                    q.extra.insert(k, new);
                }
            }
        }
    }
    q
}

/// Le QSO répond-il aux critères ?
/// Champ modifiable derrière le titre d'une colonne du carnet
pub fn column_field(title: &str) -> Option<&'static str> {
    Some(match title {
        "Date UTC" => "TIME",
        "Indicatif" => "CALL",
        "Bande" => "BAND",
        "Fréq." => "FREQ",
        "Mode" => "MODE",
        "Env." => "RST_SENT",
        "Reçu" => "RST_RCVD",
        "Nom" => "NAME",
        "Locator" => "GRIDSQUARE",
        "Station" => "STATION_CALLSIGN",
        "Commentaire" => "COMMENT",
        _ => return None,
    })
}

pub fn matches(b: &BatchUi, q: &Qso) -> bool {
    let up = |s: &str| s.trim().to_uppercase();
    let has = |hay: &str, n: &str| n.trim().is_empty() || hay.to_uppercase().contains(&up(n));
    let day = q.start.get(..10).unwrap_or("");
    has(&q.call, &b.call)
        && (b.band.is_empty() || q.band.eq_ignore_ascii_case(&b.band))
        && (b.mode.is_empty() || q.mode.eq_ignore_ascii_case(&b.mode))
        && (b.from.trim().is_empty() || day >= b.from.trim())
        && (b.to.trim().is_empty() || day <= b.to.trim())
        && if b.no_grid { q.gridsquare.trim().is_empty() } else { has(&q.gridsquare, &b.grid) }
        && has(&q.comment, &b.comment)
        && has(&q.station_callsign, &b.station)
}

impl App {
    /// Titre de colonne cliqué : correction en lot de ce champ, sur la sélection ou sur les QSO affichés
    pub(crate) fn batch_column(&mut self, key: &str) {
        let b = &mut self.batch;
        b.open = true;
        b.field = FIELDS.iter().position(|f| f.0 == key).unwrap_or(0);
        b.action = Action::Set;
        b.value.clear();
        b.find.clear();
        b.minutes = 0;
        b.confirm = false;
        b.use_sel = !self.selected.is_empty();
        b.view = self.view.iter().filter_map(|&i| self.qsos.get(i)).map(|q| q.uuid.clone()).collect();
        b.use_view = !b.use_sel;
    }

    pub(crate) fn batch_window(&mut self, ctx: &egui::Context) {
        if !self.batch.open {
            return;
        }
        let use_sel = self.batch.use_sel && !self.selected.is_empty();
        let use_view = !use_sel && self.batch.use_view && !self.batch.view.is_empty();
        let found: Vec<Qso> = if use_sel {
            self.qsos.iter().filter(|q| self.selected.contains(&q.uuid)).cloned().collect()
        } else if use_view {
            let set: std::collections::HashSet<&String> = self.batch.view.iter().collect();
            self.qsos.iter().filter(|q| set.contains(&q.uuid)).cloned().collect()
        } else {
            self.qsos.iter().filter(|q| matches(&self.batch, q)).cloned().collect()
        };
        let key = FIELDS[self.batch.field.min(FIELDS.len() - 1)].0;
        if key == "PROFILE" {
            self.batch.profiles = self.profiles.clone();
        }
        let err = if key == "TIME" || key == "PROFILE" || self.batch.action == Action::Clear {
            Ok(())
        } else if key == "ADIF" && self.batch.adif_name.trim().is_empty() {
            Err("indiquez le nom du champ ADIF (par exemple SIG_INFO)".to_string())
        } else if self.batch.action == Action::Set && self.batch.value.trim().is_empty() {
            Err("indiquez la nouvelle valeur (pour effacer le champ : « Vider le champ »)".to_string())
        } else if self.batch.action == Action::Replace && self.batch.find.trim().is_empty() {
            Err("indiquez le texte à chercher".to_string())
        } else {
            check(key, &self.batch.value)
        };
        let changes: Vec<(Qso, Qso)> = found
            .iter()
            .filter(|_| err.is_ok())
            .map(|q| (q.clone(), apply(&self.batch, q)))
            .filter(|(a, b)| a != b)
            .collect();
        let mut open = true;
        let mut do_apply = false;
        let mut do_undo = false;
        let sel_n = self.selected.len();
        egui::Window::new(crate::i18n::tr("🔎 Rechercher et corriger en lot")).open(&mut open).default_size([900.0, 620.0]).resizable(true).default_rect(crate::theme::full_rect()).show(ctx, |ui| {
            ui.set_min_height(crate::theme::full_rect().height() - 70.0);
            let b = &mut self.batch;
            ui.label(RichText::new(crate::i18n::tr("1. QSO à corriger")).strong().color(theme::ORANGE()));
            ui.horizontal(|ui| {
                if ui.radio(!b.use_sel && !(b.use_view && !b.view.is_empty()), crate::i18n::tr("QSO qui répondent aux critères")).clicked() {
                    b.use_sel = false;
                    b.use_view = false;
                }
                ui.add_enabled_ui(sel_n > 0, |ui| {
                    if ui.radio(b.use_sel && sel_n > 0, crate::i18n::tr(format!("QSO sélectionnés dans le tableau ({sel_n})"))).clicked() {
                        b.use_sel = true;
                        b.use_view = false;
                    }
                });
                if !b.view.is_empty() && ui.radio(!b.use_sel && b.use_view, crate::i18n::tr(format!("QSO affichés dans le carnet ({})", b.view.len()))).clicked() {
                    b.use_sel = false;
                    b.use_view = true;
                }
            });
            ui.add_enabled_ui(!use_sel && !use_view, |ui| {
                egui::Grid::new("batch_crit").num_columns(6).spacing([10.0, 6.0]).show(ui, |ui| {
                    ui.label(crate::i18n::tr("Indicatif contient"));
                    ui.add_sized([120.0, 20.0], egui::TextEdit::singleline(&mut b.call));
                    ui.label(crate::i18n::tr("Bande"));
                    egui::ComboBox::from_id_salt("b_band").width(90.0).selected_text(crate::i18n::tr(if b.band.is_empty() { "toutes" } else { &b.band })).show_ui(ui, |ui| {
                        ui.selectable_value(&mut b.band, String::new(), crate::i18n::tr("toutes"));
                        for (bd, _, _) in crate::bands::BANDS {
                            ui.selectable_value(&mut b.band, bd.to_string(), *bd);
                        }
                    });
                    ui.label(crate::i18n::tr("Mode"));
                    egui::ComboBox::from_id_salt("b_mode").width(110.0).selected_text(crate::i18n::tr(if b.mode.is_empty() { "tous" } else { &b.mode })).show_ui(ui, |ui| {
                        ui.selectable_value(&mut b.mode, String::new(), crate::i18n::tr("tous"));
                        for m in crate::bands::MODES {
                            ui.selectable_value(&mut b.mode, m.to_string(), *m);
                        }
                    });
                    ui.end_row();
                    ui.label(crate::i18n::tr("Du (AAAA-MM-JJ)"));
                    ui.add_sized([120.0, 20.0], egui::TextEdit::singleline(&mut b.from).hint_text("2026-01-01"));
                    ui.label(crate::i18n::tr("Au"));
                    ui.add_sized([90.0, 20.0], egui::TextEdit::singleline(&mut b.to).hint_text("2026-12-31"));
                    ui.label(crate::i18n::tr("Mon indicatif"));
                    ui.add_sized([110.0, 20.0], egui::TextEdit::singleline(&mut b.station));
                    ui.end_row();
                    ui.label(crate::i18n::tr("Locator contient"));
                    ui.add_enabled_ui(!b.no_grid, |ui| ui.add_sized([120.0, 20.0], egui::TextEdit::singleline(&mut b.grid)));
                    ui.checkbox(&mut b.no_grid, crate::i18n::tr("sans locator"));
                    ui.label("");
                    ui.label(crate::i18n::tr("Commentaire contient"));
                    ui.add_sized([110.0, 20.0], egui::TextEdit::singleline(&mut b.comment));
                    ui.end_row();
                });
            });
            ui.label(RichText::new(crate::i18n::tr(format!("{} QSO trouvés", found.len()))).strong());
            ui.separator();
            ui.label(RichText::new(crate::i18n::tr("2. Correction")).strong().color(theme::ORANGE()));
            ui.horizontal(|ui| {
                ui.label(crate::i18n::tr("Champ"));
                egui::ComboBox::from_id_salt("b_field").width(220.0).selected_text(crate::i18n::tr(FIELDS[b.field].1)).show_ui(ui, |ui| {
                    for (i, (_, l)) in FIELDS.iter().enumerate() {
                        ui.selectable_value(&mut b.field, i, crate::i18n::tr(*l));
                    }
                });
                if key == "ADIF" {
                    ui.add_sized([120.0, 20.0], egui::TextEdit::singleline(&mut b.adif_name).hint_text("SIG_INFO"));
                }
            });
            if key == "TIME" {
                ui.horizontal(|ui| {
                    ui.label(crate::i18n::tr("Décaler l'heure de"));
                    ui.add(egui::DragValue::new(&mut b.minutes).range(-1440 * 3..=1440 * 3).suffix(" min"));
                    ui.label(RichText::new(crate::i18n::tr("(60 = une heure plus tard, -120 = deux heures plus tôt : pratique après une erreur de fuseau horaire)")).small().color(theme::MUTED()));
                });
            } else if key == "PROFILE" {
                ui.horizontal(|ui| {
                    ui.label(crate::i18n::tr("Nouveau profil"));
                    let cur = if b.profiles.iter().any(|p| p.name == b.value) { b.value.clone() } else { "—".to_string() };
                    egui::ComboBox::from_id_salt("b_prof").width(240.0).selected_text(cur).show_ui(ui, |ui| {
                        for p in &b.profiles {
                            ui.selectable_value(&mut b.value, p.name.clone(), format!("{} ({})", p.name, p.station_callsign));
                        }
                    });
                });
                ui.label(RichText::new(crate::i18n::tr("Change l'indicatif, le locator, le poste, l'antenne… de ces QSO pour ceux du profil choisi. Les références des activations sont gardées.")).small().color(theme::MUTED()));
            } else {
                ui.horizontal(|ui| {
                    ui.radio_value(&mut b.action, Action::Set, crate::i18n::tr("Remplacer par"));
                    ui.radio_value(&mut b.action, Action::Replace, crate::i18n::tr("Remplacer un morceau de texte"));
                    ui.radio_value(&mut b.action, Action::Clear, crate::i18n::tr("Vider le champ"));
                });
                ui.horizontal(|ui| match b.action {
                    Action::Set => {
                        if key == "BAND" {
                            egui::ComboBox::from_id_salt("b_val").width(110.0).selected_text(if b.value.is_empty() { "—".to_string() } else { b.value.clone() }).show_ui(ui, |ui| {
                                for (bd, _, _) in crate::bands::BANDS {
                                    ui.selectable_value(&mut b.value, bd.to_string(), *bd);
                                }
                            });
                        } else if key == "MODE" {
                            egui::ComboBox::from_id_salt("b_val").width(110.0).selected_text(if b.value.is_empty() { "—".to_string() } else { b.value.clone() }).show_ui(ui, |ui| {
                                for m in crate::bands::MODES {
                                    ui.selectable_value(&mut b.value, m.to_string(), *m);
                                }
                            });
                        } else {
                            ui.add_sized([220.0, 20.0], egui::TextEdit::singleline(&mut b.value));
                        }
                    }
                    Action::Replace => {
                        ui.label(crate::i18n::tr("Chercher"));
                        ui.add_sized([140.0, 20.0], egui::TextEdit::singleline(&mut b.find));
                        ui.label(crate::i18n::tr("remplacer par"));
                        ui.add_sized([140.0, 20.0], egui::TextEdit::singleline(&mut b.value));
                    }
                    Action::Clear => {}
                });
                if key == "FREQ" {
                    ui.label(RichText::new(crate::i18n::tr("La bande suit la nouvelle fréquence.")).small().color(theme::MUTED()));
                }
            }
            if let Err(e) = &err {
                ui.colored_label(theme::RED(), crate::i18n::tr(e));
            }
            ui.horizontal(|ui| {
                let ok = err.is_ok() && !changes.is_empty();
                if !b.confirm {
                    if ui.add_enabled(ok, theme::primary(&format!("Appliquer à {} QSO…", changes.len()))).clicked() {
                        b.confirm = true;
                    }
                } else {
                    ui.colored_label(theme::AMBER(), crate::i18n::tr(format!("Modifier {} QSO ? La correction sera aussi synchronisée sur les autres PC.", changes.len())));
                    if ui.add_enabled(ok, theme::primary("Oui, appliquer")).clicked() {
                        do_apply = true;
                        b.confirm = false;
                    }
                    if ui.button(crate::i18n::tr("Non")).clicked() {
                        b.confirm = false;
                    }
                }
                if ui
                    .add_enabled(!b.undo.is_empty(), egui::Button::new(crate::i18n::tr(format!("Annuler la dernière correction ({})", b.undo.len()))))
                    .clicked()
                {
                    do_undo = true;
                }
            });
            ui.separator();
            ui.label(RichText::new(crate::i18n::tr(format!("3. Aperçu : {} QSO changent", changes.len()))).strong().color(theme::ORANGE()));
            let h = (ui.available_height() - 30.0).clamp(120.0, 320.0);
            let shown = changes.len().min(500);
            let adif = b.adif_name.clone();
            TableBuilder::new(ui)
                .striped(true)
                .max_scroll_height(h)
                .column(Column::initial(140.0))
                .column(Column::initial(100.0).clip(true))
                .column(Column::initial(60.0))
                .column(Column::initial(90.0).clip(true))
                .column(Column::initial(200.0).clip(true))
                .column(Column::remainder().at_least(160.0).clip(true))
                .header(20.0, |mut hd| {
                    for t in ["Date UTC", "Indicatif", "Bande", "Mode", "Avant", "Après"] {
                        hd.col(|ui| {
                            ui.label(RichText::new(crate::i18n::tr(t)).strong());
                        });
                    }
                })
                .body(|body| {
                    body.rows(20.0, shown, |mut row| {
                        let (a, n) = &changes[row.index()];
                        row.col(|ui| {
                            ui.label(RichText::new(a.start.get(..16).unwrap_or(&a.start)).monospace());
                        });
                        row.col(|ui| {
                            ui.label(&a.call);
                        });
                        row.col(|ui| {
                            ui.label(&a.band);
                        });
                        row.col(|ui| {
                            ui.add(egui::Label::new(&a.mode).truncate());
                        });
                        row.col(|ui| {
                            ui.add(egui::Label::new(RichText::new(get(a, key, &adif)).color(theme::MUTED())).truncate());
                        });
                        row.col(|ui| {
                            let mut t = get(n, key, &adif);
                            if key == "FREQ" && n.band != a.band {
                                t = format!("{t}  ({})", n.band);
                            }
                            ui.add(egui::Label::new(RichText::new(if t.is_empty() { "(vide)".to_string() } else { t }).color(theme::GREEN())).truncate());
                        });
                    });
                });
        });
        if do_apply {
            let dev = self.device_id();
            self.batch.undo = changes.iter().map(|(a, _)| a.clone()).collect();
            let _ = self.db.conn.execute_batch("BEGIN");
            for (_, n) in &changes {
                let mut q = n.clone();
                let _ = self.db.save_local(&mut q, &dev);
            }
            let _ = self.db.conn.execute_batch("COMMIT");
            self.local_changed();
            self.toast(format!("{} QSO corrigés", changes.len()));
        }
        if do_undo {
            let dev = self.device_id();
            let list = std::mem::take(&mut self.batch.undo);
            let _ = self.db.conn.execute_batch("BEGIN");
            for mut q in list.iter().cloned() {
                let _ = self.db.save_local(&mut q, &dev);
            }
            let _ = self.db.conn.execute_batch("COMMIT");
            self.local_changed();
            self.toast(format!("Correction annulée : {} QSO remis comme avant", list.len()));
        }
        if !open {
            self.batch.open = false;
            self.batch.confirm = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn changer_profil() {
        let fixe = Profile { name: "Fixe".into(), station_callsign: "F4XXX".into(), my_gridsquare: "JN33LP".into(), my_rig: "FT-991A".into(), my_city: "Nice".into(), tx_pwr: "100".into(), ..Default::default() };
        let port = Profile { name: "Portable".into(), station_callsign: "f4xxx/p".into(), my_gridsquare: "jn33mo".into(), my_antenna: "Filaire".into(), tx_pwr: "50".into(), ..Default::default() };
        let mut q = Qso { call: "DL1ABC".into(), ..Default::default() };
        fixe.apply(&mut q);
        let mut b = BatchUi { value: "Portable".into(), profiles: vec![fixe.clone(), port.clone()], ..Default::default() };
        b.field = FIELDS.iter().position(|f| f.0 == "PROFILE").unwrap();
        let r = apply(&b, &q);
        assert_eq!((r.station_callsign.as_str(), r.my_gridsquare.as_str(), r.tx_pwr.as_str()), ("F4XXX/P", "JN33MO", "50"));
        assert_eq!(r.extra["APP_ONDELOG_PROFILE"], "Portable");
        assert_eq!(r.extra["MY_ANTENNA"], "Filaire");
        assert!(!r.extra.contains_key("MY_RIG") && !r.extra.contains_key("MY_CITY"), "valeurs de l'ancien profil retirées");
        assert_eq!(apply(&b, &r), r, "déjà dans ce profil : inchangé");
        // activation : références gardées ; puissance et poste notés pour ce QSO gardés aussi
        let mut a = q.clone();
        a.tx_pwr = "10".into();
        for (k, v) in [("APP_ONDELOG_OP", "u1"), ("MY_POTA_REF", "FR-2477"), ("MY_WWFF_REF", "FFF-1234"), ("MY_RIG", "FT-891")] {
            a.extra.insert(k.into(), v.into());
        }
        let r = apply(&b, &a);
        assert_eq!((r.extra["MY_POTA_REF"].as_str(), r.extra["MY_WWFF_REF"].as_str(), r.extra["MY_RIG"].as_str(), r.tx_pwr.as_str()), ("FR-2477", "FFF-1234", "FT-891", "10"));
        // profil inconnu : rien ne change
        b.value = "Autre".into();
        assert_eq!(apply(&b, &q), q);
    }
    #[test]
    fn correction() {
        let q = Qso { call: "f1abc".into(), start: "2026-12-15 22:03:00".into(), band: "20m".into(), mode: "FT8".into(), freq: 14.074, gridsquare: "".into(), ..Default::default() };
        let mut b = BatchUi { field: 0, value: "40m".into(), ..Default::default() };
        assert_eq!(apply(&b, &q).band, "40m");
        b.field = FIELDS.iter().position(|f| f.0 == "GRIDSQUARE").unwrap();
        b.value = "jn33mo".into();
        assert_eq!(apply(&b, &q).gridsquare, "JN33MO");
        assert!(check("GRIDSQUARE", "JN33MO").is_ok());
        assert!(check("GRIDSQUARE", "XX12").is_err());
        assert!(check("BAND", "21m").is_err());
        b.field = FIELDS.iter().position(|f| f.0 == "FREQ").unwrap();
        b.value = "7,074".into();
        let r = apply(&b, &q);
        assert_eq!((r.freq, r.band.as_str()), (7.074, "40m"));
        b.field = FIELDS.iter().position(|f| f.0 == "TIME").unwrap();
        b.minutes = 120;
        assert_eq!(apply(&b, &q).start, "2026-12-16 00:03:00");
        b.field = FIELDS.iter().position(|f| f.0 == "ADIF").unwrap();
        b.adif_name = "sig_info".into();
        b.value = "FR-2477".into();
        assert_eq!(apply(&b, &q).extra.get("SIG_INFO").map(|s| s.as_str()), Some("FR-2477"));
        // critères
        let c = BatchUi { no_grid: true, band: "20m".into(), from: "2026-12-15".into(), ..Default::default() };
        assert!(matches(&c, &q));
        let c = BatchUi { call: "F1A".into(), to: "2026-12-14".into(), ..Default::default() };
        assert!(!matches(&c, &q));
    }
}

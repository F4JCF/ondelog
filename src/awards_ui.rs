//! Fenêtre « Suivi des diplômes » : tableau entité × bande (contacté, confirmé, manquant).
use crate::awards::{self, Confirm, Matrix, Track};
use crate::theme;
use eframe::egui::{self, RichText};
use egui_extras::{Column, TableBuilder};

pub struct AwardsUi {
    pub open: bool,
    track: Track,
    mode: String,
    confirm: Confirm,
    /// 0 tout, 1 manquants, 2 contactés non confirmés
    show: usize,
    /// bande du filtre ("" = toutes)
    band: String,
    search: String,
    cache: Option<(String, Matrix)>,
    iota: Option<Vec<(String, String)>>,
    msg: String,
}

impl Default for AwardsUi {
    fn default() -> Self {
        AwardsUi {
            open: false,
            track: Track::Dxcc,
            mode: awards::MODE_FILTERS[0].into(),
            confirm: Confirm::default(),
            show: 0,
            band: String::new(),
            search: String::new(),
            cache: None,
            iota: None,
            msg: String::new(),
        }
    }
}

fn cell(ui: &mut egui::Ui, st: awards::Status) {
    match st {
        2 => ui.label(RichText::new("✔").strong().size(16.0).color(theme::GREEN())),
        1 => ui.label(RichText::new("•").strong().size(18.0).color(theme::ORANGE())),
        _ => ui.label(RichText::new("·").color(theme::MUTED())),
    };
}

impl super::App {
    pub(crate) fn awards_window(&mut self, ctx: &egui::Context) {
        if !self.awards.open {
            return;
        }
        let mut st = std::mem::take(&mut self.awards);
        let mut open = true;
        // matrice en cache tant que le log et les réglages ne changent pas
        let stamp: i64 = self.qsos.iter().map(|q| q.updated_at).max().unwrap_or(0);
        let key = format!(
            "{:?}|{}|{}{}{}|{}|{stamp}",
            st.track, st.mode, st.confirm.paper, st.confirm.lotw, st.confirm.eqsl, self.qsos.len()
        );
        if st.cache.as_ref().map(|c| c.0 != key).unwrap_or(true) {
            let m = awards::compute(st.track, &self.qsos, &st.mode, st.confirm);
            st.cache = Some((key, m));
        }
        if st.track == Track::Iota && st.iota.is_none() {
            st.iota = Some(self.refdb.as_ref().map(|db| db.all("IOTA")).unwrap_or_default());
        }
        let m = &st.cache.as_ref().unwrap().1;
        // liste de référence + clés contactées hors liste
        let mut rows = awards::universe(st.track, st.iota.as_deref().unwrap_or(&[]));
        for k in m.cells.keys() {
            if !rows.iter().any(|r| &r.0 == k) {
                rows.push((k.clone(), awards::name_of(st.track, k)));
            }
        }
        if st.track == Track::Iota {
            rows.sort();
        }
        let total = rows.len();
        // colonnes : bandes du suivi présentes dans le log
        let bands: Vec<&str> = awards::BANDS
            .iter()
            .copied()
            .filter(|b| m.cells.values().any(|r| r.contains_key(*b)))
            .collect();

        egui::Window::new(crate::i18n::tr("🏆 Suivi des diplômes"))
            .open(&mut open)
            .default_size([980.0, 520.0])
            .min_width(700.0)
            .resizable(true)
            .default_rect(crate::theme::full_rect()).show(ctx, |ui| {
            ui.set_min_height(crate::theme::full_rect().height() - 70.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label(crate::i18n::tr("Diplôme"));
                    egui::ComboBox::from_id_salt("aw_track")
                        .selected_text(crate::i18n::tr(st.track.label()))
                        .width(260.0)
                        .show_ui(ui, |ui| {
                            for t in awards::TRACKS {
                                ui.selectable_value(&mut st.track, t, crate::i18n::tr(t.label()));
                            }
                        });
                    egui::ComboBox::from_id_salt("aw_mode")
                        .selected_text(crate::i18n::tr(&st.mode))
                        .show_ui(ui, |ui| {
                            for f in awards::MODE_FILTERS {
                                ui.selectable_value(&mut st.mode, f.to_string(), crate::i18n::tr(*f));
                            }
                        });
                    ui.separator();
                    ui.label(crate::i18n::tr("Confirmé par :"));
                    ui.checkbox(&mut st.confirm.paper, crate::i18n::tr("QSL papier"));
                    ui.checkbox(&mut st.confirm.lotw, "LoTW");
                    ui.checkbox(&mut st.confirm.eqsl, "eQSL");
                });
                ui.horizontal_wrapped(|ui| {
                    for (i, t) in ["Tout", "Manquants", "Contactés non confirmés"].iter().enumerate() {
                        ui.selectable_value(&mut st.show, i, crate::i18n::tr(*t));
                    }
                    ui.label(crate::i18n::tr("sur"));
                    egui::ComboBox::from_id_salt("aw_band")
                        .selected_text(if st.band.is_empty() { crate::i18n::tr("toutes bandes") } else { st.band.clone() })
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut st.band, String::new(), crate::i18n::tr("toutes bandes"));
                            for b in awards::BANDS {
                                ui.selectable_value(&mut st.band, b.to_string(), *b);
                            }
                        });
                    ui.add(egui::TextEdit::singleline(&mut st.search).hint_text(crate::i18n::tr("chercher…")).desired_width(120.0));
                    if ui.button(crate::i18n::tr("Exporter (CSV)…")).clicked() {
                        st.msg = export_csv(st.track, &rows, &bands, m);
                    }
                });
                let (w, c) = m.totals(&st.band);
                let where_ = if st.band.is_empty() { crate::i18n::tr("toutes bandes") } else { st.band.clone() };
                ui.label(
                    RichText::new(crate::i18n::tr(format!(
                        "{} : {w} contactés, {c} confirmés sur {total} ({})",
                        st.track.short(),
                        where_
                    )))
                    .strong()
                    .size(15.0),
                );
                match st.track {
                    Track::Iota if st.iota.as_ref().map(|v| v.is_empty()).unwrap_or(true) => {
                        ui.label(RichText::new(crate::i18n::tr("Pas de liste des îles IOTA (importable en CSV dans Opération › Données hors ligne) : seules les îles contactées sont listées.")).small().color(theme::ORANGE()));
                    }
                    Track::Was | Track::Ddfm | Track::Dep => {
                        ui.label(RichText::new(crate::i18n::tr("L'État ou le département vient du champ « État / dépt. » du QSO, rempli par la recherche d'indicatif (code postal). Opération › Compléter les QSO le remplit pour les anciens QSO.")).small().color(theme::MUTED()));
                    }
                    _ => {}
                }
                if !st.msg.is_empty() {
                    ui.label(RichText::new(crate::i18n::tr(&st.msg)).small());
                }
                ui.separator();

                let q = st.search.trim().to_lowercase();
                let shown: Vec<&(String, String)> = rows
                    .iter()
                    .filter(|(k, n)| q.is_empty() || k.to_lowercase().contains(&q) || n.to_lowercase().contains(&q))
                    .filter(|(k, _)| match st.show {
                        1 => m.get(k, &st.band) == 0,
                        2 => m.get(k, &st.band) == 1,
                        _ => true,
                    })
                    .collect();
                let mut tb = TableBuilder::new(ui)
                    .striped(true)
                    .column(Column::exact(64.0))
                    .column(Column::remainder().at_least(160.0).clip(true));
                for _ in 0..=bands.len() {
                    tb = tb.column(Column::exact(44.0));
                }
                tb.header(34.0, |mut h| {
                    h.col(|ui| {
                        ui.strong(crate::i18n::tr("Réf."));
                    });
                    h.col(|ui| {
                        ui.strong(crate::i18n::tr(format!("Nom ({} lignes)", shown.len())));
                    });
                    for b in bands.iter().copied().chain(std::iter::once("")) {
                        h.col(|ui| {
                            let (w, c) = m.totals(b);
                            ui.vertical(|ui| {
                                ui.strong(if b.is_empty() { crate::i18n::tr("Total") } else { b.to_string() });
                                ui.label(RichText::new(format!("{c}/{w}")).small().color(theme::MUTED()))
                                    .on_hover_text(crate::i18n::tr("confirmés / contactés"));
                            });
                        });
                    }
                })
                .body(|body| {
                    body.rows(22.0, shown.len(), |mut row| {
                        let (k, n) = shown[row.index()];
                        row.col(|ui| {
                            ui.monospace(k);
                        });
                        row.col(|ui| {
                            ui.label(n);
                        });
                        for b in bands.iter().copied().chain(std::iter::once("")) {
                            row.col(|ui| cell(ui, m.get(k, b)));
                        }
                    });
                });
            });
        st.open = open;
        self.awards = st;
    }
}

fn export_csv(t: Track, rows: &[(String, String)], bands: &[&str], m: &Matrix) -> String {
    let Some(p) = rfd::FileDialog::new()
        .add_filter("CSV", &["csv"])
        .set_file_name(format!("suivi_{}.csv", t.short().to_lowercase()))
        .save_file()
    else {
        return String::new();
    };
    let mut s = String::from("ref;nom");
    for b in bands {
        s.push(';');
        s.push_str(b);
    }
    s.push_str(";total\n");
    let lbl = |x: awards::Status| match x {
        2 => "confirmé",
        1 => "contacté",
        _ => "",
    };
    for (k, n) in rows {
        s.push_str(&format!("{k};{}", n.replace(';', ",")));
        for b in bands.iter().copied().chain(std::iter::once("")) {
            s.push(';');
            s.push_str(lbl(m.get(k, b)));
        }
        s.push('\n');
    }
    match std::fs::write(&p, s) {
        Ok(_) => format!("Tableau enregistré : {}", p.display()),
        Err(e) => format!("Erreur : {e}"),
    }
}

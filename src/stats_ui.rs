//! Fenêtre Statistiques : chiffres de la vue, classement de mes chasseurs, des activateurs que j'ai
//! chassés, et diplômes personnalisables.
use crate::award::{self, Kind, Recipient};
use crate::db::Qso;
use crate::{refs, theme};
use eframe::egui::{self, RichText};
use egui_extras::{Column, TableBuilder};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
pub struct StatsUi {
    tab: usize,
    prog: String,
    year: String,
    /// clé du calcul en cache, chasseurs, activateurs
    cache: Option<(String, Vec<Recipient>, Vec<Recipient>)>,
    tpl: Option<award::Template>,
    sel: Option<Recipient>,
    renderer: award::Renderer,
    tex: Option<(String, egui::TextureHandle)>,
    batch_min: usize,
    msg: String,
}

#[derive(Default)]
struct Acc {
    name: String,
    acts: BTreeSet<(String, String)>,
    qsos: usize,
    refs: BTreeSet<String>,
    progs: BTreeSet<String>,
    first: String,
    last: String,
}

impl Acc {
    fn add(&mut self, q: &Qso, prog: &str) {
        self.qsos += 1;
        self.progs.insert(prog.to_uppercase());
        if self.first.is_empty() || q.start < self.first {
            self.first = q.start.clone();
        }
        if q.start >= self.last {
            self.last = q.start.clone();
            if !q.name.trim().is_empty() {
                self.name = q.name.trim().to_string();
            }
        } else if self.name.is_empty() {
            self.name = q.name.trim().to_string();
        }
    }
    fn done(self, call: String, kind: Kind) -> Recipient {
        let count = match kind {
            Kind::Chaser => self.acts.len(),
            Kind::Activator => self.refs.len(),
        };
        Recipient {
            kind,
            call,
            name: self.name,
            count,
            qsos: self.qsos,
            refs: self.refs.into_iter().collect(),
            programs: self.progs.into_iter().collect(),
            first: self.first,
            last: self.last,
        }
    }
}

/// Classements : (stations qui m'ont contacté pendant mes activations, activateurs que j'ai contactés)
pub fn rankings(qsos: &[Qso], prog: &str, year: &str) -> (Vec<Recipient>, Vec<Recipient>) {
    let mut ch: BTreeMap<String, Acc> = BTreeMap::new();
    let mut ac: BTreeMap<String, Acc> = BTreeMap::new();
    let keep = |p: &str| prog.is_empty() || p.eq_ignore_ascii_case(prog);
    for q in qsos.iter().filter(|q| !q.deleted && !q.call.is_empty()) {
        if !year.is_empty() && !q.start.starts_with(year) {
            continue;
        }
        let call = q.call.trim().to_uppercase();
        if let Some((p, r)) = refs::my_ref(&q.extra) {
            if keep(&p) {
                let a = ch.entry(call.clone()).or_default();
                a.add(q, &p);
                let day = q.start.get(..10).unwrap_or("").to_string();
                for x in r.split(',').map(|x| x.trim().to_uppercase()).filter(|x| !x.is_empty()) {
                    a.acts.insert((day.clone(), x.clone()));
                    a.refs.insert(x);
                }
            }
        }
        if let Some((p, r)) = refs::their_ref(&q.extra) {
            if keep(&p) {
                let a = ac.entry(call).or_default();
                a.add(q, &p);
                for x in r.split(',').map(|x| x.trim().to_uppercase()).filter(|x| !x.is_empty()) {
                    a.refs.insert(x);
                }
            }
        }
    }
    let sort = |mut v: Vec<Recipient>| {
        v.sort_by(|a, b| b.count.cmp(&a.count).then(b.qsos.cmp(&a.qsos)).then(a.call.cmp(&b.call)));
        v
    };
    (
        sort(ch.into_iter().map(|(c, a)| a.done(c, Kind::Chaser)).collect()),
        sort(ac.into_iter().map(|(c, a)| a.done(c, Kind::Activator)).collect()),
    )
}

fn csv(list: &[Recipient], kind: Kind) -> String {
    let col = if kind == Kind::Chaser { "activations" } else { "references" };
    let mut s = format!("rang;indicatif;nom;{col};qso;programmes;references;premier;dernier\r\n");
    for (i, r) in list.iter().enumerate() {
        s.push_str(&format!(
            "{};{};{};{};{};{};{};{};{}\r\n",
            i + 1,
            r.call,
            r.name.replace(';', ","),
            r.count,
            r.qsos,
            r.programs.join(" "),
            r.refs.join(" "),
            r.first.get(..10).unwrap_or(""),
            r.last.get(..10).unwrap_or("")
        ));
    }
    s
}

impl super::App {
    fn signer(&self, tpl: &award::Template) -> String {
        if !tpl.mycall.trim().is_empty() {
            return tpl.mycall.trim().to_uppercase();
        }
        self.active_profile()
            .map(|p| if p.operator.trim().is_empty() { p.station_callsign.clone() } else { p.operator.clone() })
            .unwrap_or_default()
            .trim()
            .to_uppercase()
    }

    pub(crate) fn stats_window(&mut self, ctx: &egui::Context) {
        if !self.stats_win {
            return;
        }
        let mut open = true;
        let mut st = std::mem::take(&mut self.stats);
        egui::Window::new(crate::i18n::tr("Statistiques"))
            .open(&mut open)
            .default_size([900.0, 560.0])
            .min_width(820.0)
            .min_height(420.0)
            .resizable(true)
            .default_rect(crate::theme::full_rect()).show(ctx, |ui| {
            ui.set_min_height(crate::theme::full_rect().height() - 70.0);
                ui.horizontal(|ui| {
                    for (i, t) in ["Général", "Mes chasseurs", "Activateurs chassés", "Diplômes"].iter().enumerate() {
                        ui.selectable_value(&mut st.tab, i, crate::i18n::tr(*t));
                    }
                });
                ui.separator();
                match st.tab {
                    0 => self.stats_general(ui),
                    1 | 2 => self.stats_ranking(ui, &mut st),
                    _ => self.stats_award(ui, &mut st),
                }
            });
        self.stats = st;
        self.stats_win = open;
    }

    fn stats_general(&mut self, ui: &mut egui::Ui) {
        let mut by_band: BTreeMap<&str, usize> = BTreeMap::new();
        let mut by_mode: BTreeMap<&str, usize> = BTreeMap::new();
        let mut calls = std::collections::HashSet::new();
        let (mut pr, mut lr, mut er) = (0, 0, 0);
        for &i in &self.view {
            let q = &self.qsos[i];
            *by_band.entry(q.band.as_str()).or_default() += 1;
            *by_mode.entry(q.mode.as_str()).or_default() += 1;
            calls.insert(q.call.as_str());
            let e = |k: &str| q.extra.get(k).map(|s| s.as_str()).unwrap_or("");
            pr += matches!(e("QSL_RCVD"), "Y" | "V") as usize;
            lr += matches!(e("LOTW_QSL_RCVD"), "Y" | "V") as usize;
            er += matches!(e("EQSL_QSL_RCVD"), "Y" | "V") as usize;
        }
        ui.label(crate::i18n::tr(format!("Vue actuelle : {} QSO, {} indicatifs différents", self.view.len(), calls.len())));
        ui.label(crate::i18n::tr(format!("QSL reçues : papier {pr}, LoTW {lr}, eQSL {er}")));
        ui.separator();
        ui.columns(2, |c| {
            c[0].strong(crate::i18n::tr("Par bande"));
            for (b, n) in &by_band {
                c[0].label(crate::i18n::tr(format!("{b:>6} : {n}")));
            }
            c[1].strong(crate::i18n::tr("Par mode"));
            for (m, n) in &by_mode {
                c[1].label(crate::i18n::tr(format!("{m:>6} : {n}")));
            }
        });
    }

    fn stats_ranking(&mut self, ui: &mut egui::Ui, st: &mut StatsUi) {
        // filtres : programme et année
        let years: BTreeSet<String> = self.qsos.iter().filter_map(|q| q.start.get(..4).map(|s| s.to_string())).collect();
        ui.horizontal(|ui| {
            ui.label(crate::i18n::tr("Programme"));
            egui::ComboBox::from_id_salt("st_prog")
                .selected_text(crate::i18n::tr(if st.prog.is_empty() { "Tous" } else { st.prog.as_str() }))
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut st.prog, String::new(), crate::i18n::tr("Tous"));
                    for p in refs::PROGRAMS {
                        ui.selectable_value(&mut st.prog, p.key.to_string(), crate::i18n::tr(p.key));
                    }
                });
            ui.label(crate::i18n::tr("Année"));
            egui::ComboBox::from_id_salt("st_year")
                .selected_text(crate::i18n::tr(if st.year.is_empty() { "Toutes" } else { st.year.as_str() }))
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut st.year, String::new(), crate::i18n::tr("Toutes"));
                    for y in years.iter().rev() {
                        ui.selectable_value(&mut st.year, y.clone(), crate::i18n::tr(y));
                    }
                });
        });
        let key = format!(
            "{}|{}|{}|{}",
            self.qsos.len(),
            self.qsos.iter().map(|q| q.updated_at).max().unwrap_or(0),
            st.prog,
            st.year
        );
        if st.cache.as_ref().map(|c| c.0 != key).unwrap_or(true) {
            let (a, b) = rankings(&self.qsos, &st.prog, &st.year);
            st.cache = Some((key, a, b));
        }
        let kind = if st.tab == 1 { Kind::Chaser } else { Kind::Activator };
        let list = {
            let c = st.cache.as_ref().unwrap();
            if kind == Kind::Chaser { c.1.clone() } else { c.2.clone() }
        };
        let tpl = st.tpl.get_or_insert_with(award::Template::load).clone();
        ui.horizontal(|ui| {
            let txt = match kind {
                Kind::Chaser => format!(
                    "{} stations vous ont contacté pendant vos activations. Classement par nombre d'activations différentes (jour + référence).",
                    list.len()
                ),
                Kind::Activator => format!(
                    "Vous avez chassé {} activateurs. Classement par nombre de références différentes contactées.",
                    list.len()
                ),
            };
            ui.label(RichText::new(crate::i18n::tr(txt)).color(theme::MUTED()));
        });
        ui.horizontal(|ui| {
            if ui.button(crate::i18n::tr("Exporter (CSV)…")).clicked() {
                let name = if kind == Kind::Chaser { "chasseurs.csv" } else { "activateurs.csv" };
                if let Some(p) = rfd::FileDialog::new().add_filter("CSV", &["csv"]).set_file_name(name).save_file() {
                    st.msg = match std::fs::write(&p, csv(&list, kind)) {
                        Ok(_) => format!("Classement enregistré : {}", p.display()),
                        Err(e) => format!("Erreur : {e}"),
                    };
                }
            }
            if !st.msg.is_empty() {
                ui.label(RichText::new(crate::i18n::tr(&st.msg)).small().color(theme::MUTED()));
            }
        });
        if list.is_empty() {
            ui.add_space(10.0);
            ui.label(crate::i18n::tr(match kind {
                Kind::Chaser => "Aucun QSO avec votre référence d'activation (colonne Activation) pour ce filtre.",
                Kind::Activator => "Aucun QSO avec la référence de la station contactée (colonne Chasse) pour ce filtre.",
            }));
            return;
        }
        let mut pick: Option<Recipient> = None;
        let cnt_title = if kind == Kind::Chaser { "Activations" } else { "Références" };
        TableBuilder::new(ui)
            .striped(true)
            .column(Column::exact(44.0))
            .column(Column::exact(100.0))
            .column(Column::exact(130.0))
            .column(Column::exact(100.0))
            .column(Column::exact(40.0))
            .column(Column::remainder().at_least(120.0).clip(true))
            .column(Column::exact(185.0))
            .column(Column::exact(80.0))
            .header(22.0, |mut h| {
                for t in ["Rang", "Indicatif", "Nom", cnt_title, "QSO", "Références", "Période", ""] {
                    h.col(|ui| {
                        ui.strong(crate::i18n::tr(t));
                    });
                }
            })
            .body(|body| {
                body.rows(24.0, list.len(), |mut row| {
                    let i = row.index();
                    let r = &list[i];
                    row.col(|ui| {
                        let medal = match i {
                            0 => theme::ORANGE(),
                            1 | 2 => theme::CYAN(),
                            _ => theme::MUTED(),
                        };
                        ui.colored_label(medal, crate::i18n::tr(format!("{}", i + 1)));
                    });
                    row.col(|ui| {
                        ui.strong(crate::i18n::tr(&r.call));
                    });
                    row.col(|ui| {
                        ui.label(crate::i18n::tr(&r.name));
                    });
                    row.col(|ui| {
                        let lvl = tpl.level(r.count);
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(crate::i18n::tr(format!("{}", r.count))).strong());
                            if !lvl.is_empty() {
                                ui.label(RichText::new(crate::i18n::tr(lvl)).small().color(theme::ORANGE())).on_hover_text(crate::i18n::tr("Palier du diplôme"));
                            }
                        });
                    });
                    row.col(|ui| {
                        ui.label(crate::i18n::tr(r.qsos.to_string()));
                    });
                    row.col(|ui| {
                        ui.label(crate::i18n::tr(r.refs.join(", "))).on_hover_text(crate::i18n::tr(format!("{} : {}", r.programs.join(", "), r.refs.join(", "))));
                    });
                    row.col(|ui| {
                        ui.label(crate::i18n::tr(format!(
                            "{} – {}",
                            crate::ops_ui::fr_date(r.first.get(..10).unwrap_or("")),
                            crate::ops_ui::fr_date(r.last.get(..10).unwrap_or(""))
                        )));
                    });
                    row.col(|ui| {
                        if ui.small_button(crate::i18n::tr("Diplôme…")).clicked() {
                            pick = Some(r.clone());
                        }
                    });
                });
            });
        if let Some(r) = pick {
            st.sel = Some(r);
            st.tab = 3;
        }
    }

    fn stats_award(&mut self, ui: &mut egui::Ui, st: &mut StatsUi) {
        let mut tpl = st.tpl.take().unwrap_or_else(award::Template::load);
        let before = tpl.clone();
        let mycall = self.signer(&tpl);
        let sel = st.sel.clone().unwrap_or_else(|| Recipient {
            kind: Kind::Chaser,
            call: "F4XYZ".into(),
            name: "Exemple".into(),
            count: 5,
            qsos: 7,
            refs: vec!["FR-2477".into(), "FR-7086".into()],
            programs: vec!["POTA".into()],
            first: "2026-01-01".into(),
            last: "2026-12-01".into(),
        });
        ui.horizontal(|ui| {
            if st.sel.is_some() {
                ui.label(RichText::new(crate::i18n::tr(format!(
                    "{} : {} {}, {} QSO",
                    sel.call,
                    sel.count,
                    if sel.kind == Kind::Chaser { "activations" } else { "références" },
                    sel.qsos
                )))
                .strong());
            } else {
                ui.label(RichText::new(crate::i18n::tr("Aperçu d'exemple : choisissez une station avec « Diplôme… » dans un classement.")).color(theme::MUTED()));
            }
        });
        ui.horizontal_top(|ui| {
            // réglages
            ui.vertical(|ui| {
                ui.set_width(330.0);
                egui::ScrollArea::vertical().id_salt("aw_set").max_height(440.0).show(ui, |ui| {
                    let line = |ui: &mut egui::Ui, l: &str, v: &mut String, multi: bool| {
                        ui.label(RichText::new(crate::i18n::tr(l)).small().color(theme::MUTED()));
                        if multi {
                            ui.add(egui::TextEdit::multiline(v).desired_rows(3).desired_width(310.0));
                        } else {
                            ui.add(egui::TextEdit::singleline(v).desired_width(310.0));
                        }
                    };
                    line(ui, "Titre", &mut tpl.title, false);
                    match sel.kind {
                        Kind::Chaser => {
                            line(ui, "Sous-titre (chasseurs)", &mut tpl.sub_chaser, false);
                            line(ui, "Texte (chasseurs)", &mut tpl.body_chaser, true);
                        }
                        Kind::Activator => {
                            line(ui, "Sous-titre (activateurs)", &mut tpl.sub_activator, false);
                            line(ui, "Texte (activateurs)", &mut tpl.body_activator, true);
                        }
                    }
                    line(ui, "Signature", &mut tpl.signature, false);
                    line(ui, "Indicatif signataire (vide : celui du profil)", &mut tpl.mycall, false);
                    ui.label(
                        RichText::new(crate::i18n::tr("Champs : {CALL} {NAME} {COUNT} {QSO} {NREFS} {REFS} {PROGRAM} {FIRST} {LAST} {LEVEL} {MYCALL} {DATE} {NUM}"))
                            .small()
                            .color(theme::MUTED()),
                    );
                    ui.add_space(4.0);
                    ui.label(RichText::new(crate::i18n::tr("Paliers (à partir de…)")).small().color(theme::MUTED()));
                    let mut del = None;
                    for (i, (n, name)) in tpl.levels.iter_mut().enumerate() {
                        ui.horizontal(|ui| {
                            ui.add(egui::DragValue::new(n).range(1..=9999));
                            ui.add(egui::TextEdit::singleline(name).desired_width(150.0));
                            if ui.small_button("x").clicked() {
                                del = Some(i);
                            }
                        });
                    }
                    if let Some(i) = del {
                        tpl.levels.remove(i);
                    }
                    if ui.small_button(crate::i18n::tr("+ palier")).clicked() {
                        let n = tpl.levels.iter().map(|x| x.0).max().unwrap_or(0) * 2;
                        tpl.levels.push((n.max(1), "Nouveau".into()));
                    }
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.label(crate::i18n::tr("Couleurs"));
                        ui.color_edit_button_srgb(&mut tpl.bg_top).on_hover_text(crate::i18n::tr("Fond (haut)"));
                        ui.color_edit_button_srgb(&mut tpl.bg_bottom).on_hover_text(crate::i18n::tr("Fond (bas)"));
                        ui.color_edit_button_srgb(&mut tpl.frame).on_hover_text(crate::i18n::tr("Cadre et indicatif"));
                        ui.color_edit_button_srgb(&mut tpl.accent).on_hover_text(crate::i18n::tr("Filet, sous-titre et sceau"));
                        ui.color_edit_button_srgb(&mut tpl.text).on_hover_text(crate::i18n::tr("Texte"));
                    });
                    let img_pick = |ui: &mut egui::Ui, l: &str, v: &mut String| {
                        ui.horizontal(|ui| {
                            ui.label(crate::i18n::tr(l));
                            if ui.button(crate::i18n::tr(if v.is_empty() { "Choisir…" } else { "Changer…" })).clicked() {
                                if let Some(p) = rfd::FileDialog::new().add_filter("Image", &["png", "jpg", "jpeg", "bmp", "webp"]).pick_file() {
                                    *v = p.display().to_string();
                                }
                            }
                            if !v.is_empty() {
                                ui.label(RichText::new(crate::i18n::tr(std::path::Path::new(v.as_str()).file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default())).small());
                                if ui.small_button("x").clicked() {
                                    v.clear();
                                }
                            }
                        });
                    };
                    img_pick(ui, "Photo de fond", &mut tpl.bg_image);
                    if !tpl.bg_image.is_empty() {
                        ui.horizontal(|ui| {
                            ui.label(crate::i18n::tr("Voile"));
                            ui.add(egui::Slider::new(&mut tpl.bg_veil, 0..=255));
                        });
                    }
                    img_pick(ui, "Logo", &mut tpl.logo);
                    if ui.small_button(crate::i18n::tr("Revenir au modèle d'origine")).clicked() {
                        let n = tpl.next_num;
                        tpl = award::Template { next_num: n, ..Default::default() };
                    }
                });
            });
            ui.separator();
            // aperçu
            ui.vertical(|ui| {
                let key = format!("{:?}{:?}{mycall}{}", tpl, sel, tpl.next_num);
                if st.tex.as_ref().map(|t| t.0 != key).unwrap_or(true) {
                    let img = st.renderer.render(&tpl, &sel, &mycall, tpl.next_num, 900);
                    let ci = egui::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw());
                    st.tex = Some((key, ui.ctx().load_texture("diplome", ci, egui::TextureOptions::LINEAR)));
                }
                if let Some((_, t)) = &st.tex {
                    let w = ui.available_width().clamp(300.0, 700.0);
                    ui.add(egui::Image::new((t.id(), egui::vec2(w, w * 210.0 / 297.0))));
                }
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    let real = st.sel.is_some();
                    if ui.add_enabled(real, theme::primary("Enregistrer en PDF…")).clicked() {
                        if let Some(p) = rfd::FileDialog::new().add_filter("PDF", &["pdf"]).set_file_name(format!("{}.pdf", award::file_name(&sel))).save_file() {
                            let img = st.renderer.render(&tpl, &sel, &mycall, tpl.next_num, 3508);
                            st.msg = match award::pdf(&[img], &p) {
                                Ok(_) => {
                                    tpl.next_num += 1;
                                    format!("Diplôme enregistré : {}", p.display())
                                }
                                Err(e) => format!("Erreur : {e}"),
                            };
                        }
                    }
                    if ui.add_enabled(real, egui::Button::new(crate::i18n::tr("Enregistrer en PNG…"))).clicked() {
                        if let Some(p) = rfd::FileDialog::new().add_filter("PNG", &["png"]).set_file_name(format!("{}.png", award::file_name(&sel))).save_file() {
                            let img = st.renderer.render(&tpl, &sel, &mycall, tpl.next_num, 3508);
                            st.msg = match img.save(&p) {
                                Ok(_) => {
                                    tpl.next_num += 1;
                                    format!("Diplôme enregistré : {}", p.display())
                                }
                                Err(e) => format!("Erreur : {e}"),
                            };
                        }
                    }
                    ui.label(RichText::new(crate::i18n::tr(format!("prochain n° {:04}", tpl.next_num))).small().color(theme::MUTED()));
                });
                // tous les diplômes d'un classement
                ui.horizontal(|ui| {
                    let mut lv = tpl.levels.clone();
                    lv.sort_by_key(|x| x.0);
                    if st.batch_min == 0 {
                        st.batch_min = lv.get(1).or(lv.first()).map(|x| x.0).unwrap_or(1);
                    }
                    ui.label(crate::i18n::tr("Tous les"));
                    let kname = if sel.kind == Kind::Chaser { "chasseurs" } else { "activateurs" };
                    ui.label(crate::i18n::tr(kname));
                    ui.label(crate::i18n::tr("dès le palier"));
                    egui::ComboBox::from_id_salt("aw_min")
                        .selected_text(crate::i18n::tr(lv.iter().find(|x| x.0 == st.batch_min).map(|x| x.1.clone()).unwrap_or_else(|| st.batch_min.to_string())))
                        .show_ui(ui, |ui| {
                            for (n, name) in &lv {
                                ui.selectable_value(&mut st.batch_min, *n, crate::i18n::tr(format!("{name} ({n})")));
                            }
                        });
                    let all: Vec<Recipient> = st
                        .cache
                        .as_ref()
                        .map(|c| if sel.kind == Kind::Chaser { c.1.clone() } else { c.2.clone() })
                        .unwrap_or_default()
                        .into_iter()
                        .filter(|r| r.count >= st.batch_min)
                        .collect();
                    if ui
                        .add_enabled(!all.is_empty(), egui::Button::new(crate::i18n::tr(format!("PDF ({})…", all.len()))))
                        .on_hover_text(crate::i18n::tr("Un diplôme par page, pour chaque station du classement (filtres programme et année) qui atteint ce palier"))
                        .clicked()
                    {
                        if let Some(p) = rfd::FileDialog::new().add_filter("PDF", &["pdf"]).set_file_name(format!("Diplomes_{kname}.pdf")).save_file() {
                            let pages: Vec<_> = all
                                .iter()
                                .enumerate()
                                .map(|(i, r)| st.renderer.render(&tpl, r, &mycall, tpl.next_num + i as u32, 2480))
                                .collect();
                            st.msg = match award::pdf(&pages, &p) {
                                Ok(_) => {
                                    tpl.next_num += pages.len() as u32;
                                    format!("{} diplômes enregistrés : {}", pages.len(), p.display())
                                }
                                Err(e) => format!("Erreur : {e}"),
                            };
                        }
                    }
                });
                if !st.msg.is_empty() {
                    ui.label(RichText::new(crate::i18n::tr(&st.msg)).small().color(theme::MUTED()));
                }
            });
        });
        if tpl != before {
            tpl.save();
        }
        st.tpl = Some(tpl);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn q(call: &str, start: &str, my: Option<&str>, their: Option<&str>) -> Qso {
        let mut x = Qso { call: call.into(), start: start.into(), ..Default::default() };
        if let Some(r) = my {
            x.extra.insert("MY_POTA_REF".into(), r.into());
        }
        if let Some(r) = their {
            x.extra.insert("POTA_REF".into(), r.into());
        }
        x
    }

    #[test]
    fn classements() {
        let l = vec![
            q("DL1ABC", "2026-05-01 10:00:00", Some("FR-2477"), None),
            q("DL1ABC", "2026-05-01 10:30:00", Some("FR-2477"), None),
            q("DL1ABC", "2026-06-01 10:00:00", Some("FR-2477"), None),
            q("DL1ABC", "2026-07-01 10:00:00", Some("FR-7086,FR-7087"), None),
            q("EA3XYZ", "2026-05-01 11:00:00", Some("FR-2477"), None),
            q("F4ABC", "2026-05-02 11:00:00", None, Some("FR-0001")),
            q("F4ABC", "2026-05-03 11:00:00", None, Some("FR-0002")),
            q("F5XYZ", "2025-05-03 11:00:00", None, Some("FR-0003")),
        ];
        let (ch, ac) = rankings(&l, "", "");
        assert_eq!(ch[0].call, "DL1ABC");
        assert_eq!((ch[0].count, ch[0].qsos, ch[0].refs.len()), (4, 4, 3));
        assert_eq!(ch[1].count, 1);
        assert_eq!((ac[0].call.as_str(), ac[0].count), ("F4ABC", 2));
        let (_, ac) = rankings(&l, "", "2026");
        assert_eq!(ac.len(), 1);
        let (ch, _) = rankings(&l, "SOTA", "");
        assert!(ch.is_empty());
        assert!(csv(&ac, Kind::Activator).contains("1;F4ABC;;2;2;POTA;FR-0001 FR-0002;2026-05-02;2026-05-03"));
    }
}

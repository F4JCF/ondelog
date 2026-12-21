//! Fenêtre « Carnet du matériel » : inventaire et journal, matériel en service sur ce PC, comparaison.
use crate::gear::{self, Entry, Gear, InUse, Kind};
use crate::theme;
use eframe::egui::{self, Color32, RichText};

#[derive(Default)]
pub struct GearUi {
    pub open: bool,
    pub tab: u8,
    /// appareil en cours de modification (copie)
    edit: Option<Gear>,
    new_entry: String,
    cmp_field: u8,
    cmp_band: String,
    confirm_delete: bool,
}

const NOTE_BANDS: [&str; 12] = ["160m", "80m", "60m", "40m", "30m", "20m", "17m", "15m", "12m", "10m", "6m", "2m"];

fn hint(t: &str) -> RichText {
    RichText::new(crate::i18n::tr(t)).italics().color(Color32::from_gray(110))
}

impl super::App {
    pub(crate) fn gear_reload(&mut self) {
        self.gear_list = self.db.gear(false);
    }

    pub(crate) fn gear_window(&mut self, ctx: &egui::Context) {
        if !self.gear_ui.open {
            return;
        }
        let mut gu = std::mem::take(&mut self.gear_ui);
        let mut open = true;
        let mut save: Option<Gear> = None;
        let mut delete: Option<String> = None;
        let mut settings = self.shared.settings();
        let before = settings.gear.clone();
        let home = self.carte_home();
        egui::Window::new(crate::i18n::tr("🔧 Carnet du matériel"))
            .id(egui::Id::new("gear_win"))
            .open(&mut open)
            .default_size([820.0, 560.0])
            .resizable(true)
            .default_rect(crate::theme::full_rect()).show(ctx, |ui| {
            ui.set_min_height(crate::theme::full_rect().height() - 70.0);
                ui.horizontal(|ui| {
                    for (i, t) in ["Matériel", "En service sur ce PC", "Comparer"].iter().enumerate() {
                        ui.selectable_value(&mut gu.tab, i as u8, crate::i18n::tr(*t));
                    }
                });
                ui.separator();
                match gu.tab {
                    0 => self.gear_tab_list(ui, &mut gu, &mut save, &mut delete),
                    1 => gear_tab_inuse(ui, &self.gear_list, &mut settings.gear),
                    _ => gear_tab_compare(ui, &mut gu, &self.qsos, home),
                }
            });
        if let Some(mut g) = save {
            self.db.save_gear(&mut g);
            gu.edit = Some(g);
            self.gear_reload();
            self.local_changed();
        }
        if let Some(id) = delete {
            if let Some(mut g) = self.db.gear(false).into_iter().find(|g| g.uuid == id) {
                g.deleted = true;
                self.db.save_gear(&mut g);
                gu.edit = None;
                self.gear_reload();
                self.local_changed();
            }
        }
        if settings.gear != before {
            settings.save();
            *self.shared.settings.write().unwrap() = settings;
        }
        gu.open = open;
        self.gear_ui = gu;
    }

    fn gear_tab_list(&self, ui: &mut egui::Ui, gu: &mut GearUi, save: &mut Option<Gear>, delete: &mut Option<String>) {
        ui.horizontal(|ui| {
            for k in Kind::ALL {
                if ui.button(crate::i18n::tr(format!("➕ {}", k.name()))).clicked() {
                    gu.edit = Some(Gear { kind: k, journal: vec![Entry { date: chrono::Local::now().format("%Y-%m-%d").to_string(), text: crate::i18n::tr("Mis en service").to_string() }], ..Default::default() });
                    gu.confirm_delete = false;
                }
            }
        });
        ui.add_space(4.0);
        // nombre de QSO par nom noté
        let count = |g: &Gear| -> usize {
            let k = if g.kind == Kind::Antenna { "MY_ANTENNA" } else if g.kind == Kind::Rig { "MY_RIG" } else if g.kind == Kind::Amp { "APP_ONDELOG_AMP" } else { "" };
            if k.is_empty() {
                return 0;
            }
            self.qsos.iter().filter(|q| q.extra.get(k).map(|v| v == &g.name).unwrap_or(false)).count()
        };
        ui.columns(2, |cols| {
            egui::ScrollArea::vertical().id_salt("gear_list").max_height(440.0).show(&mut cols[0], |ui| {
                if self.gear_list.is_empty() {
                    ui.label(RichText::new(crate::i18n::tr("Aucun matériel pour l'instant : ajoutez vos postes et vos antennes avec les boutons ci-dessus.")).color(theme::MUTED()));
                }
                let mut last: Option<Kind> = None;
                for g in &self.gear_list {
                    if last != Some(g.kind) {
                        theme::section(ui, g.kind.name());
                        last = Some(g.kind);
                    }
                    let sel = gu.edit.as_ref().map(|e| e.uuid == g.uuid).unwrap_or(false);
                    let n = count(g);
                    let mut txt = format!("{} {}", g.kind.icon(), g.name);
                    if !g.bands.trim().is_empty() {
                        txt.push_str(&format!("  ({})", g.bands.trim()));
                    }
                    if n > 0 {
                        txt.push_str(&format!(" · {n} QSO"));
                    }
                    let mut rt = RichText::new(crate::i18n::tr(txt));
                    if g.retired {
                        rt = rt.color(theme::MUTED()).strikethrough();
                    }
                    if ui.selectable_label(sel, rt).clicked() {
                        gu.edit = Some(g.clone());
                        gu.confirm_delete = false;
                    }
                }
            });
            let ui = &mut cols[1];
            let Some(e) = gu.edit.as_mut() else {
                ui.label(RichText::new(crate::i18n::tr("Choisissez un appareil dans la liste pour voir ou modifier sa fiche et son journal.")).color(theme::MUTED()));
                return;
            };
            egui::ScrollArea::vertical().id_salt("gear_edit").max_height(440.0).show(ui, |ui| {
                ui.label(RichText::new(crate::i18n::tr(format!("{} {}", e.kind.icon(), e.kind.name()))).strong());
                egui::Grid::new("gear_form").num_columns(2).spacing([8.0, 5.0]).show(ui, |ui| {
                    ui.label(crate::i18n::tr("Nom"));
                    ui.add_sized([230.0, 22.0], egui::TextEdit::singleline(&mut e.name).hint_text(hint(if e.kind == Kind::Antenna { "Dipôle 40-20 m" } else { "FT-991A" })));
                    ui.end_row();
                    ui.label(crate::i18n::tr("Modèle, n° de série"));
                    ui.add_sized([230.0, 22.0], egui::TextEdit::singleline(&mut e.model));
                    ui.end_row();
                    if e.kind == Kind::Antenna {
                        ui.label(crate::i18n::tr("Bandes"));
                        ui.add_sized([230.0, 22.0], egui::TextEdit::singleline(&mut e.bands).hint_text(hint("40m,20m,15m (vide = toutes)")));
                        ui.end_row();
                    }
                    ui.label(crate::i18n::tr("Notes"));
                    ui.add_sized([230.0, 44.0], egui::TextEdit::multiline(&mut e.notes));
                    ui.end_row();
                    ui.label("");
                    ui.checkbox(&mut e.retired, crate::i18n::tr("Plus utilisé (vendu, démonté)"));
                    ui.end_row();
                });
                if matches!(e.kind, Kind::Antenna | Kind::Tuner) {
                    ui.add_space(4.0);
                    theme::section(ui, if e.kind == Kind::Tuner { "Réglage par bande" } else { "Réglage par bande (boîte d'accord, longueur…)" });
                    egui::Grid::new("gear_bands").num_columns(4).spacing([6.0, 3.0]).show(ui, |ui| {
                        for (i, b) in NOTE_BANDS.iter().enumerate() {
                            if e.kind == Kind::Antenna && !e.covers(b) {
                                continue;
                            }
                            ui.label(RichText::new(*b).monospace());
                            let mut v = e.band_notes.get(*b).cloned().unwrap_or_default();
                            if ui.add_sized([120.0, 20.0], egui::TextEdit::singleline(&mut v)).changed() {
                                if v.trim().is_empty() {
                                    e.band_notes.remove(*b);
                                } else {
                                    e.band_notes.insert(b.to_string(), v);
                                }
                            }
                            if i % 2 == 1 {
                                ui.end_row();
                            }
                        }
                    });
                    ui.label(RichText::new(crate::i18n::tr("Recopié dans chaque QSO fait sur cette bande (champ Réglages).")).small().color(theme::MUTED()));
                }
                ui.add_space(4.0);
                theme::section(ui, "Journal");
                let mut rm: Option<usize> = None;
                for (i, j) in e.journal.iter_mut().enumerate() {
                    ui.horizontal(|ui| {
                        ui.add_sized([86.0, 20.0], egui::TextEdit::singleline(&mut j.date));
                        ui.add_sized([250.0, 20.0], egui::TextEdit::singleline(&mut j.text));
                        if ui.small_button("✖").clicked() {
                            rm = Some(i);
                        }
                    });
                }
                if let Some(i) = rm {
                    e.journal.remove(i);
                }
                ui.horizontal(|ui| {
                    ui.add_sized([340.0, 20.0], egui::TextEdit::singleline(&mut gu.new_entry).hint_text(hint("achat, réglage, réparation, mesure de ROS…")));
                    if ui.button(crate::i18n::tr("Ajouter")).clicked() && !gu.new_entry.trim().is_empty() {
                        e.journal.push(Entry { date: chrono::Local::now().format("%Y-%m-%d").to_string(), text: gu.new_entry.trim().to_string() });
                        gu.new_entry.clear();
                    }
                });
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    let ok = !e.name.trim().is_empty();
                    let dup = self.gear_list.iter().any(|g| g.uuid != e.uuid && g.kind == e.kind && g.name.trim().eq_ignore_ascii_case(e.name.trim()));
                    if ui.add_enabled(ok && !dup, theme::primary("Enregistrer")).clicked() {
                        let mut g = e.clone();
                        g.name = g.name.trim().to_string();
                        g.journal.sort_by(|a, b| a.date.cmp(&b.date));
                        *save = Some(g);
                    }
                    if dup {
                        ui.colored_label(theme::ORANGE(), crate::i18n::tr("ce nom existe déjà"));
                    }
                    if !e.uuid.is_empty() {
                        if gu.confirm_delete {
                            if ui.button(RichText::new(crate::i18n::tr("Confirmer la suppression")).color(theme::RED())).clicked() {
                                *delete = Some(e.uuid.clone());
                            }
                        } else if ui.button(crate::i18n::tr("Supprimer")).on_hover_text(crate::i18n::tr("Les QSO gardent le nom du matériel. « Plus utilisé » le garde dans la liste.")).clicked() {
                            gu.confirm_delete = true;
                        }
                    }
                });
            });
        });
    }
}

    /// Ligne « Matériel » du formulaire de saisie
/// Rend true pour ouvrir le carnet du matériel
pub fn gear_form_row(ui: &mut egui::Ui, shared: &crate::shared::Shared, list: &[Gear], editing: bool, q: &crate::db::Qso) -> bool {
        let s = shared.settings();
        let mut open = false;
        let u = &s.gear;
        if editing {
            let txt: Vec<&str> = ["MY_RIG", "MY_ANTENNA", "APP_ONDELOG_SETUP"].iter().filter_map(|k| q.extra.get(*k).map(|s| s.as_str())).filter(|s| !s.is_empty()).collect();
            if txt.is_empty() {
                return false;
            }
            ui.label(crate::i18n::tr("Matériel"));
            ui.label(RichText::new(txt.join(" · ")).small().color(theme::MUTED()));
            ui.end_row();
            return false;
        }
        if !u.on {
            return false;
        }
        ui.label(crate::i18n::tr("Matériel"));
        let mut forced = u.forced.clone();
        ui.horizontal(|ui| {
            if let Some(r) = list.iter().find(|g| g.uuid == u.rig) {
                ui.label(RichText::new(&r.name).small());
            }
            let auto = gear::antenna_for(&InUse { forced: String::new(), ..u.clone() }, &list, &q.band).map(|g| g.name.clone()).unwrap_or_default();
            let cur = if forced.is_empty() { format!("{auto} (auto)") } else { list.iter().find(|g| g.uuid == forced).map(|g| g.name.clone()).unwrap_or_default() };
            egui::ComboBox::from_id_salt("gear_ant").selected_text(RichText::new(crate::i18n::tr(cur)).small()).width(150.0).show_ui(ui, |ui| {
                ui.selectable_value(&mut forced, String::new(), crate::i18n::tr("Selon la bande (auto)"));
                for id in &u.antennas {
                    if let Some(g) = list.iter().find(|g| &g.uuid == id) {
                        ui.selectable_value(&mut forced, id.clone(), crate::i18n::tr(&g.name));
                    }
                }
            })
            .response
            .on_hover_text(crate::i18n::tr("Antenne notée dans le QSO : choisie selon la bande parmi les antennes en service, ou imposée ici"));
            if ui.small_button("⚙").on_hover_text(crate::i18n::tr("Carnet du matériel")).clicked() {
                open = true;
            }
        });
        ui.end_row();
        if forced != u.forced {
            let mut ns = shared.settings();
            ns.gear.forced = forced;
            ns.save();
            *shared.settings.write().unwrap() = ns;
        }
        open
}


fn gear_tab_inuse(ui: &mut egui::Ui, list: &[Gear], u: &mut InUse) {
    ui.checkbox(&mut u.on, RichText::new(crate::i18n::tr("Noter le matériel en service dans chaque nouveau QSO")).strong());
    ui.label(RichText::new(crate::i18n::tr("Poste et antenne vont dans les champs ADIF MY_RIG et MY_ANTENNA (repris par LoTW, Club Log, QRZ…) ; l'amplificateur et les réglages dans des champs propres à OndeLog. Ce choix est propre à ce PC : le fixe et le portable n'ont pas le même matériel.")).small().color(theme::MUTED()));
    ui.add_space(6.0);
    let active: Vec<&Gear> = list.iter().filter(|g| !g.retired).collect();
    let combo = |ui: &mut egui::Ui, id: &str, kind: Kind, v: &mut String| {
        let cur = active.iter().find(|g| g.uuid == *v).map(|g| g.name.clone()).unwrap_or_else(|| "—".into());
        egui::ComboBox::from_id_salt(id).selected_text(crate::i18n::tr(cur)).width(220.0).show_ui(ui, |ui| {
            ui.selectable_value(v, String::new(), "—");
            for g in active.iter().filter(|g| g.kind == kind) {
                ui.selectable_value(v, g.uuid.clone(), crate::i18n::tr(&g.name));
            }
        });
    };
    ui.add_enabled_ui(u.on, |ui| {
        egui::Grid::new("gear_inuse").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
            ui.label(crate::i18n::tr("Poste"));
            combo(ui, "gu_rig", Kind::Rig, &mut u.rig);
            ui.end_row();
            ui.label(crate::i18n::tr("Amplificateur"));
            combo(ui, "gu_amp", Kind::Amp, &mut u.amp);
            ui.end_row();
            ui.label(crate::i18n::tr("Boîte d'accord"));
            combo(ui, "gu_tuner", Kind::Tuner, &mut u.tuner);
            ui.end_row();
            ui.label(crate::i18n::tr("Réglages notés"));
            ui.add_sized([320.0, 22.0], egui::TextEdit::singleline(&mut u.setup).hint_text(hint("100 W, ALC 30 %, compresseur 5…")));
            ui.end_row();
        });
        ui.add_space(6.0);
        theme::section(ui, "Antennes branchées (par ordre de préférence)");
        let ants: Vec<&&Gear> = active.iter().filter(|g| g.kind == Kind::Antenna).collect();
        if ants.is_empty() {
            ui.label(RichText::new(crate::i18n::tr("Ajoutez d'abord vos antennes dans l'onglet Matériel.")).color(theme::MUTED()));
        }
        let mut up: Option<usize> = None;
        for g in &ants {
            ui.horizontal(|ui| {
                let pos = u.antennas.iter().position(|x| x == &g.uuid);
                let mut on = pos.is_some();
                if ui.checkbox(&mut on, crate::i18n::tr(format!("{}  ({})", g.name, if g.bands.trim().is_empty() { "toutes bandes" } else { g.bands.trim() }))).changed() {
                    if on {
                        u.antennas.push(g.uuid.clone());
                    } else {
                        u.antennas.retain(|x| x != &g.uuid);
                        if u.forced == g.uuid {
                            u.forced.clear();
                        }
                    }
                }
                if let Some(p) = pos {
                    ui.label(RichText::new(format!("n° {}", p + 1)).small().color(theme::MUTED()));
                    if p > 0 && ui.small_button("⬆").on_hover_text(crate::i18n::tr("Préférer cette antenne")).clicked() {
                        up = Some(p);
                    }
                }
            });
        }
        if let Some(p) = up {
            u.antennas.swap(p, p - 1);
        }
        ui.label(RichText::new(crate::i18n::tr("Pour chaque QSO, OndeLog prend la première antenne cochée qui couvre la bande du QSO. Le choix « antenne » du formulaire de saisie permet d'en imposer une (commutateur d'antennes).")).small().color(theme::MUTED()));
    });
}

fn gear_tab_compare(ui: &mut egui::Ui, gu: &mut GearUi, qsos: &[crate::db::Qso], home: Option<(f64, f64)>) {
    ui.horizontal(|ui| {
        ui.selectable_value(&mut gu.cmp_field, 0, crate::i18n::tr("Antennes"));
        ui.selectable_value(&mut gu.cmp_field, 1, crate::i18n::tr("Postes"));
        ui.separator();
        ui.label(crate::i18n::tr("Bande"));
        let lbl = if gu.cmp_band.is_empty() { crate::i18n::tr("toutes").to_string() } else { gu.cmp_band.clone() };
        egui::ComboBox::from_id_salt("gear_cmp_band").selected_text(lbl).show_ui(ui, |ui| {
            ui.selectable_value(&mut gu.cmp_band, String::new(), crate::i18n::tr("toutes"));
            for b in NOTE_BANDS {
                ui.selectable_value(&mut gu.cmp_band, b.to_string(), b);
            }
        });
    });
    let field = if gu.cmp_field == 0 { "MY_ANTENNA" } else { "MY_RIG" };
    let st = gear::stats(qsos, field, &gu.cmp_band, home);
    ui.add_space(4.0);
    if st.is_empty() {
        ui.label(RichText::new(crate::i18n::tr("Aucun QSO ne porte encore de nom d'antenne ou de poste sur cette bande. Cochez « Noter le matériel en service » ; pour les anciens QSO, Fichier › Rechercher et corriger en lot (champ ADIF MY_ANTENNA ou MY_RIG).")).color(theme::MUTED()));
        return;
    }
    egui::ScrollArea::vertical().id_salt("gear_cmp").max_height(420.0).show(ui, |ui| {
        egui::Grid::new("gear_cmp_grid").striped(true).num_columns(8).spacing([12.0, 4.0]).show(ui, |ui| {
            for h in ["Nom", "QSO", "Pays", "Distance médiane", "Meilleur DX", "Report FT8 moyen", "Bandes", "Période"] {
                ui.label(RichText::new(crate::i18n::tr(h)).strong());
            }
            ui.end_row();
            for s in &st {
                ui.label(RichText::new(crate::i18n::tr(&s.name)).strong());
                ui.label(s.qsos.to_string());
                ui.label(s.countries.to_string());
                ui.label(if s.median_km > 0.0 { format!("{} km", s.median_km.round() as i64) } else { "—".into() });
                ui.label(crate::i18n::tr(s.best.as_ref().map(|(c, d)| format!("{c} · {} km", d.round() as i64)).unwrap_or_else(|| "—".into())));
                ui.label(crate::i18n::tr(s.ft_db.map(|(v, n)| format!("{v:+.1} dB ({n})")).unwrap_or_else(|| "—".into())));
                ui.label(s.bands.join(" "));
                ui.label(RichText::new(format!("{} → {}", s.first, s.last)).small().color(theme::MUTED()));
                ui.end_row();
            }
        });
    });
    ui.add_space(4.0);
    ui.label(RichText::new(crate::i18n::tr("Le report FT8 moyen (signal reçu par vos correspondants, en dB) est la meilleure mesure pour comparer deux antennes : comparez-les sur la même bande et à la même période. La distance médiane dit jusqu'où chaque antenne porte habituellement.")).small().color(theme::MUTED()));
}

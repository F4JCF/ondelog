//! Fenêtre « Réglages du poste » (façade, audio, menus EX, mémoires) et vignette « Réglages audio »
//! qui peut remplacer le waterfall du panneau station.
use super::{theme, App};
use crate::cat::{Proto, RigCmd, TxParam};
use crate::rigctl::{self, Ctl, Kind, MKind, MenuItem};
use eframe::egui::{self, RichText};
use egui_extras::{Column, TableBuilder};
use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

/// Menus qui coupent la liaison CAT si on les change par le CAT : à régler sur le poste
const CAT_LINK_MENUS: &[u16] = &[31, 32, 33];

#[derive(Default)]
pub struct RigUi {
    pub open: bool,
    pub tab: u8,
    /// dernière demande de lecture des commandes (façade + émission)
    asked: Option<Instant>,
    pub ctl: BTreeMap<Ctl, i32>,
    pub tx: BTreeMap<TxParam, i32>,
    ctl_msg: String,
    /// curseurs déplacés, envoyés au poste une fois la souris relâchée
    pending: BTreeMap<Ctl, i32>,
    tx_pending: BTreeMap<TxParam, i32>,
    /// menus EX : valeurs brutes lues sur le poste
    menus: BTreeMap<u16, String>,
    /// menus envoyés, en attente de relecture
    menu_wait: BTreeSet<u16>,
    /// menus dont le poste a refusé la valeur
    menu_err: BTreeMap<u16, String>,
    menu_busy: bool,
    filter: String,
    group: String,
    /// saisie en cours des menus texte
    text_edit: BTreeMap<u16, String>,
    /// nombre en cours de réglage (glissé ou saisie), envoyé au relâchement
    num_edit: BTreeMap<u16, i64>,
}

/// Type de liaison au poste, pour savoir quelles commandes il connaît
#[derive(Clone, Copy, PartialEq)]
enum Link {
    Yaesu,
    Icom,
    Rigctld,
    Other,
}

fn link_of(s: &crate::settings::Settings) -> Link {
    match s.rig_backend.as_str() {
        "cat" => match crate::cat::model(&s.cat_model).proto {
            Proto::YaesuNew => Link::Yaesu,
            Proto::Icom => Link::Icom,
            _ => Link::Other,
        },
        "hamlib" => Link::Rigctld,
        _ => Link::Other,
    }
}

fn has_button(c: Ctl, l: Link) -> bool {
    match l {
        Link::Yaesu => c.yaesu().is_some(),
        Link::Icom => c.icom().is_some(),
        _ => false,
    }
}

fn tx_label(p: TxParam, pct_power: bool) -> &'static str {
    match p {
        TxParam::Power if pct_power => "Puissance (%)",
        TxParam::Power => "Puissance (W)",
        TxParam::Mic => "Gain micro",
        TxParam::Proc => "Processeur",
        TxParam::ProcLvl => "Niveau du processeur",
        TxParam::MicEq => "Égaliseur micro",
        TxParam::Mon => "Moniteur",
        TxParam::MonLvl => "Niveau du moniteur",
        TxParam::Vox => "VOX",
        TxParam::VoxGain => "Gain du VOX",
    }
}

fn short_ctl(c: Ctl) -> &'static str {
    match c {
        Ctl::Af => "Volume",
        Ctl::Rf => "Gain HF",
        Ctl::Sql => "Squelch",
        Ctl::NrLvl => "DNR",
        Ctl::NbLvl => "NB",
        Ctl::Width => "Largeur",
        Ctl::Nb => "NB",
        Ctl::Nr => "DNR",
        Ctl::Dnf => "DNF",
        Ctl::Narrow => "NAR",
        _ => c.label(),
    }
}

fn short_tx(p: TxParam) -> &'static str {
    match p {
        TxParam::Power => "Puissance",
        TxParam::Mic => "Micro",
        TxParam::ProcLvl => "Proc.",
        TxParam::MonLvl => "Moniteur",
        TxParam::VoxGain => "VOX",
        TxParam::Proc => "PROC",
        TxParam::Mon => "MONI",
        TxParam::MicEq => "EQ",
        TxParam::Vox => "VOX",
    }
}

impl RigUi {
    /// Curseur ou case d'une commande de façade ; ordres à envoyer dans send
    fn ctl_widget(&mut self, ui: &mut egui::Ui, c: Ctl, icom: bool, width: f32, send: &mut Vec<RigCmd>) {
        match c.kind(icom) {
            Kind::Button => {
                if ui.add(egui::Button::new(crate::i18n::tr(c.label())).min_size(egui::vec2(width, 22.0))).clicked() {
                    send.push(RigCmd::CtlSet(c, 1));
                }
            }
            Kind::Switch => {
                let Some(v) = self.ctl.get(&c).copied() else { return };
                let mut on = v != 0;
                let t = crate::i18n::tr(if on { "en marche" } else { "arrêt" });
                if ui.checkbox(&mut on, t).changed() {
                    self.ctl.insert(c, on as i32);
                    send.push(RigCmd::CtlSet(c, on as i32));
                }
            }
            Kind::Choice(opts) => {
                let Some(v) = self.ctl.get(&c).copied() else { return };
                let cur = opts.iter().find(|o| o.0 == v).map(|o| o.1.to_string()).unwrap_or_else(|| v.to_string());
                egui::ComboBox::from_id_salt(("ctl", c)).width(width.min(160.0)).selected_text(crate::i18n::tr(cur)).show_ui(ui, |ui| {
                    for (k, l) in opts {
                        if ui.selectable_label(*k == v, crate::i18n::tr(*l)).clicked() {
                            self.ctl.insert(c, *k);
                            send.push(RigCmd::CtlSet(c, *k));
                        }
                    }
                });
            }
            Kind::Level(lo, hi) => {
                let Some(v) = self.ctl.get(&c).copied() else { return };
                let mut x = v;
                ui.horizontal(|ui| {
                    ui.spacing_mut().slider_width = (width - 70.0).max(60.0);
                    let r = ui.add(egui::Slider::new(&mut x, lo..=hi).show_value(false).trailing_fill(true));
                    ui.label(RichText::new(c.show(x, icom)).monospace().small());
                    if r.changed() {
                        self.ctl.insert(c, x);
                        self.pending.insert(c, x);
                    }
                });
            }
        }
    }

    fn tx_widget(&mut self, ui: &mut egui::Ui, p: TxParam, pct_power: bool, width: f32, send: &mut Vec<RigCmd>) {
        let Some(v) = self.tx.get(&p).copied() else { return };
        if p.is_switch() {
            let mut on = v != 0;
            let t = crate::i18n::tr(if on { "en marche" } else { "arrêt" });
            if ui.checkbox(&mut on, t).changed() {
                self.tx.insert(p, on as i32);
                send.push(RigCmd::TxSet(p, on as i32));
            }
        } else {
            let lo = if p == TxParam::Power && !pct_power { 5 } else { 0 };
            let mut x = v;
            ui.horizontal(|ui| {
                ui.spacing_mut().slider_width = (width - 50.0).max(60.0);
                let r = ui.add(egui::Slider::new(&mut x, lo..=100).show_value(false).trailing_fill(true));
                ui.label(RichText::new(x.to_string()).monospace().small());
                if r.changed() {
                    self.tx.insert(p, x);
                    self.tx_pending.insert(p, x);
                }
            });
        }
    }

    /// Bascule d'une fonction en petit bouton (vignette)
    fn toggle_pill(ui: &mut egui::Ui, label: &str, on: bool) -> bool {
        ui.add(egui::Button::new(RichText::new(crate::i18n::tr(label)).small().strong()).selected(on).min_size(egui::vec2(38.0, 18.0))).clicked()
    }
}

impl App {
    /// À chaque image : résultats du poste, envoi des curseurs relâchés, relecture périodique
    pub(crate) fn rig_poll(&mut self, ctx: &egui::Context) {
        let s = self.shared.settings();
        let mut backup = false;
        {
            let shared = self.shared.clone();
            let mut st = shared.status.lock().unwrap();
            if let Some(m) = st.ctl_vals.take() {
                self.rig.ctl = m;
                self.rig.ctl_msg = st.ctl_msg.clone();
            }
            if let Some(m) = st.tx_audio.take() {
                self.rig.tx = m.clone();
                self.txa.vals = m;
            }
            if let Some(v) = st.menu_read.take() {
                self.rig.menu_busy = false;
                if !v.is_empty() {
                    self.rig.menus = v.into_iter().collect();
                    backup = true;
                }
            }
            for (n, want, r) in std::mem::take(&mut st.menu_set) {
                self.rig.menu_wait.remove(&n);
                match r {
                    Ok(got) => {
                        if got == want {
                            self.rig.menu_err.remove(&n);
                        } else {
                            self.rig.menu_err.insert(n, format!("le poste garde {got}"));
                        }
                        self.rig.menus.insert(n, got);
                    }
                    Err(e) => {
                        self.rig.menu_err.insert(n, e);
                    }
                }
            }
        }
        if backup {
            self.menu_backup(&s.cat_model);
        }
        let rig_on = self.shared.status(|st| st.rig.is_some());
        let visible = self.rig.open && self.rig.tab <= 1 || s.show_station_panel && s.station_audio;
        let dragging = ctx.input(|i| i.pointer.any_down());
        if rig_on && visible && !dragging && self.rig.pending.is_empty() && self.rig.tx_pending.is_empty() {
            // relecture toutes les 30 s (les boutons du poste ont pu bouger), sauf en émission ou quand un mode
            // numérique, la CW ou le scan est ouvert : la lecture occupe le CAT environ une seconde
            let tx = self.shared.status(|st| st.rig.as_ref().map(|r| r.tx).unwrap_or(false));
            let quiet = !tx && !self.dig.open && !self.kbd.open && !self.sstv.open && !self.vara.open && !self.cw_win && self.mem.scan.is_none();
            if self.rig.asked.map(|t| quiet && t.elapsed() > Duration::from_secs(30)).unwrap_or(!tx) {
                self.rig.asked = Some(Instant::now());
                self.shared.rig_cmd(RigCmd::CtlGet);
                self.shared.rig_cmd(RigCmd::TxGet);
            }
            ctx.request_repaint_after(Duration::from_secs(1));
        }
        if !rig_on {
            self.rig.asked = None;
        }
        if !dragging {
            for (c, v) in std::mem::take(&mut self.rig.pending) {
                self.shared.rig_cmd(RigCmd::CtlSet(c, v));
            }
            for (p, v) in std::mem::take(&mut self.rig.tx_pending) {
                self.shared.rig_cmd(RigCmd::TxSet(p, v));
            }
        }
    }

    /// Copie des menus lus (avant toute modification) dans data_dir/sauvegardes
    fn menu_backup(&mut self, model: &str) {
        let dir = crate::settings::data_dir().join("sauvegardes");
        let _ = std::fs::create_dir_all(&dir);
        let p = dir.join(format!("menus-{model}-{}.csv", chrono::Local::now().format("%Y%m%d-%H%M%S")));
        let _ = std::fs::write(p, menu_csv(rigctl::menus(model), &self.rig.menus));
    }

    pub(crate) fn rig_window(&mut self, ctx: &egui::Context) {
        if !self.rig.open {
            return;
        }
        let s = self.shared.settings();
        let link = link_of(&s);
        let icom = link == Link::Icom;
        let pct_power = !matches!(link, Link::Yaesu) && !(s.rig_backend == "cat" && matches!(crate::cat::model(&s.cat_model).proto, Proto::Kenwood | Proto::Elecraft));
        let rig_on = self.shared.status(|st| st.rig.is_some());
        let menus = if s.rig_backend == "cat" { rigctl::menus(&s.cat_model) } else { &[] };
        let menu_msg = self.shared.status(|st| st.menu_msg.clone());
        let mut send: Vec<RigCmd> = vec![];
        let mut open = true;
        let mut open_mem = false;
        let mut reread = false;
        egui::Window::new(crate::i18n::tr("🔧 Réglages du poste")).open(&mut open).default_size([760.0, 600.0]).resizable(true).default_rect(crate::theme::full_rect()).show(ctx, |ui| {
            ui.set_min_height(crate::theme::full_rect().height() - 70.0);
            ui.horizontal(|ui| {
                for (i, t) in ["Façade", "Audio", "Menus du poste", "Mémoires"].iter().enumerate() {
                    if ui.selectable_label(self.rig.tab == i as u8, RichText::new(crate::i18n::tr(*t)).strong()).clicked() {
                        self.rig.tab = i as u8;
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if self.rig.tab <= 1 && ui.add_enabled(rig_on, egui::Button::new(crate::i18n::tr("⟳ Relire le poste"))).clicked() {
                        reread = true;
                    }
                });
            });
            ui.separator();
            if !rig_on {
                ui.colored_label(theme::ORANGE(), crate::i18n::tr("Poste non connecté (Paramètres › Poste)."));
            }
            match self.rig.tab {
                0 => {
                    if link == Link::Other {
                        ui.label(RichText::new(crate::i18n::tr("Commandes de façade par le CAT : Yaesu récents et Icom en CAT natif, quelques-unes par rigctld.")).color(theme::MUTED()));
                    } else if !self.rig.ctl_msg.is_empty() {
                        ui.label(RichText::new(crate::i18n::tr(&self.rig.ctl_msg)).color(theme::MUTED()));
                    }
                    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                        let mut groups: Vec<&str> = vec![];
                        for c in Ctl::ALL {
                            if !groups.contains(&c.group()) {
                                groups.push(c.group());
                            }
                        }
                        for g in groups {
                            let items: Vec<Ctl> = Ctl::ALL
                                .into_iter()
                                .filter(|c| c.group() == g && if c.kind(icom) == Kind::Button { has_button(*c, link) } else { self.rig.ctl.contains_key(c) })
                                .collect();
                            if items.is_empty() {
                                continue;
                            }
                            ui.add_space(4.0);
                            ui.label(RichText::new(crate::i18n::tr(g)).strong().color(theme::ORANGE()));
                            let (btns, rest): (Vec<Ctl>, Vec<Ctl>) = items.into_iter().partition(|c| c.kind(icom) == Kind::Button);
                            egui::Grid::new(("fac", g)).num_columns(4).min_col_width(170.0).spacing([14.0, 6.0]).show(ui, |ui| {
                                for (i, c) in rest.iter().enumerate() {
                                    ui.label(crate::i18n::tr(c.label()));
                                    self.rig.ctl_widget(ui, *c, icom, 230.0, &mut send);
                                    if i % 2 == 1 {
                                        ui.end_row();
                                    }
                                }
                            });
                            if !btns.is_empty() {
                                ui.horizontal_wrapped(|ui| {
                                    for c in btns {
                                        self.rig.ctl_widget(ui, c, icom, 150.0, &mut send);
                                    }
                                });
                            }
                        }
                        if link == Link::Yaesu {
                            ui.add_space(6.0);
                            ui.label(RichText::new(crate::i18n::tr("Largeur du filtre : position 0 à 21 comme sur le bouton WIDTH du poste (0 = largeur par défaut du mode). Notch : 1 à 320 (× 10 Hz).")).small().color(theme::MUTED()));
                        }
                    });
                }
                1 => {
                    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                        ui.label(RichText::new(crate::i18n::tr("Réception")).strong().color(theme::ORANGE()));
                        egui::Grid::new("aud_rx").num_columns(2).min_col_width(200.0).spacing([16.0, 8.0]).show(ui, |ui| {
                            for c in [Ctl::Af, Ctl::Rf, Ctl::Sql, Ctl::Nr, Ctl::NrLvl, Ctl::Nb, Ctl::NbLvl, Ctl::Dnf, Ctl::Contour, Ctl::Width, Ctl::Shift] {
                                if self.rig.ctl.contains_key(&c) {
                                    ui.label(crate::i18n::tr(c.label()));
                                    self.rig.ctl_widget(ui, c, icom, 320.0, &mut send);
                                    ui.end_row();
                                }
                            }
                        });
                        ui.add_space(6.0);
                        ui.label(RichText::new(crate::i18n::tr("Émission")).strong().color(theme::ORANGE()));
                        egui::Grid::new("aud_tx").num_columns(2).min_col_width(200.0).spacing([16.0, 8.0]).show(ui, |ui| {
                            for p in TxParam::ALL {
                                if self.rig.tx.contains_key(&p) {
                                    ui.label(crate::i18n::tr(tx_label(p, pct_power)));
                                    self.rig.tx_widget(ui, p, pct_power, 320.0, &mut send);
                                    ui.end_row();
                                }
                            }
                        });
                        if !menus.is_empty() {
                            ui.add_space(6.0);
                            ui.label(RichText::new(crate::i18n::tr("Égaliseur micro, filtres d'émission, niveaux de sortie et ports audio : onglet « Menus du poste », groupes « Égaliseur micro », « Mode SSB », « Mode DATA »…")).small().color(theme::MUTED()));
                        }
                    });
                }
                2 => {
                    if menus.is_empty() {
                        ui.label(RichText::new(crate::i18n::tr("Menus du poste : pour l'instant FT-991 / FT-991A en CAT natif (Paramètres › Poste › modèle « Yaesu FT-991 / 991A »).")).color(theme::MUTED()));
                    } else {
                        self.menu_tab(ui, menus, rig_on, &menu_msg, &mut send);
                    }
                }
                _ => {
                    ui.label(crate::i18n::tr("Les mémoires du poste se lisent, se modifient (nom, fréquence, mode, relais, tonalité) et se réécrivent dans l'éditeur de mémoires."));
                    ui.add_space(6.0);
                    if ui.add(theme::primary("💾 Ouvrir l'éditeur de mémoires")).clicked() {
                        open_mem = true;
                    }
                    ui.add_space(10.0);
                    ui.label(RichText::new(crate::i18n::tr("Sur le poste")).strong().color(theme::ORANGE()));
                    ui.horizontal(|ui| {
                        for c in [Ctl::VfoToMem, Ctl::MemToVfo, Ctl::AeqB, Ctl::Swap] {
                            if has_button(c, link) {
                                self.rig.ctl_widget(ui, c, icom, 170.0, &mut send);
                            }
                        }
                    });
                    ui.label(RichText::new(crate::i18n::tr("« VFO → mémoire en cours » enregistre la fréquence et le mode du VFO dans le canal mémoire sélectionné sur le poste (comme le bouton A→M). « Mémoire → VFO » recopie le canal sur le VFO.")).small().color(theme::MUTED()));
                }
            }
        });
        if reread {
            self.rig.asked = None;
        }
        if open_mem {
            self.mem.open = true;
        }
        for c in send {
            self.shared.rig_cmd(c);
        }
        if !open {
            self.rig.open = false;
        }
    }

    fn menu_tab(&mut self, ui: &mut egui::Ui, menus: &'static [MenuItem], rig_on: bool, msg: &str, send: &mut Vec<RigCmd>) {
        let model = self.shared.settings().cat_model;
        ui.horizontal(|ui| {
            if ui.add_enabled(rig_on && !self.rig.menu_busy, theme::primary("Lire les menus du poste")).clicked() {
                self.rig.menu_busy = true;
                self.shared.status(|st| st.menu_msg = "Lecture des menus…".into());
                send.push(RigCmd::MenuRead { from: 1, to: menus.len() as u16 });
            }
            if ui.add_enabled(!self.rig.menus.is_empty(), egui::Button::new(crate::i18n::tr("Enregistrer dans un fichier…"))).clicked() {
                if let Some(p) = rfd::FileDialog::new().set_file_name(format!("menus-{model}.csv")).add_filter("CSV", &["csv"]).save_file() {
                    match std::fs::write(&p, menu_csv(menus, &self.rig.menus)) {
                        Ok(()) => self.toast(format!("Exporté : {}", p.display())),
                        Err(e) => self.toast(format!("Export : {e}")),
                    }
                }
            }
            if ui
                .add_enabled(rig_on && !self.rig.menus.is_empty() && !self.rig.menu_busy, egui::Button::new(crate::i18n::tr("Restaurer un fichier…")))
                .on_hover_text(crate::i18n::tr("Renvoie au poste les menus du fichier qui diffèrent des valeurs lues (sauf vitesse, délai et RTS du CAT)."))
                .clicked()
            {
                if let Some(p) = rfd::FileDialog::new().add_filter("CSV", &["csv", "txt"]).pick_file() {
                    let txt = std::fs::read_to_string(&p).unwrap_or_default();
                    let mut n = 0;
                    for (num, raw) in parse_menu_csv(&txt) {
                        let Some(it) = menus.iter().find(|m| m.num == num) else { continue };
                        if CAT_LINK_MENUS.contains(&num) || it.kind == MKind::ReadOnly || raw.chars().count() != it.digits {
                            continue;
                        }
                        if self.rig.menus.get(&num) != Some(&raw) {
                            send.push(RigCmd::MenuSet(num, raw));
                            self.rig.menu_wait.insert(num);
                            n += 1;
                        }
                    }
                    self.toast(format!("{n} menus renvoyés au poste"));
                }
            }
            if !msg.is_empty() {
                ui.label(RichText::new(crate::i18n::tr(msg)).small().color(if self.rig.menu_busy { theme::AMBER() } else { theme::MUTED() }));
            }
        });
        ui.horizontal(|ui| {
            ui.label(crate::i18n::tr("Chercher"));
            ui.add(egui::TextEdit::singleline(&mut self.rig.filter).desired_width(180.0).hint_text(crate::i18n::tr("numéro, nom ou mot")));
            ui.label(crate::i18n::tr("Groupe"));
            let cur = if self.rig.group.is_empty() { "tous".to_string() } else { self.rig.group.clone() };
            egui::ComboBox::from_id_salt("mgrp").width(180.0).selected_text(crate::i18n::tr(cur)).show_ui(ui, |ui| {
                ui.selectable_value(&mut self.rig.group, String::new(), crate::i18n::tr("tous"));
                let mut seen: Vec<&str> = vec![];
                for m in menus {
                    if !seen.contains(&m.group.as_str()) {
                        seen.push(&m.group);
                        ui.selectable_value(&mut self.rig.group, m.group.clone(), crate::i18n::tr(&m.group));
                    }
                }
            });
        });
        if self.rig.menus.is_empty() {
            ui.label(RichText::new(crate::i18n::tr("Cliquez sur « Lire les menus du poste » (environ 10 s). Une copie des valeurs lues est gardée dans le dossier « sauvegardes » à chaque lecture.")).color(theme::MUTED()));
        }
        let f = self.rig.filter.trim().to_lowercase();
        let rows: Vec<&MenuItem> = menus
            .iter()
            .filter(|m| self.rig.group.is_empty() || m.group == self.rig.group)
            .filter(|m| f.is_empty() || format!("{:03} {} {}", m.num, m.name, m.fr).to_lowercase().contains(&f))
            .collect();
        let h = ui.available_height() - 24.0;
        TableBuilder::new(ui)
            .striped(true)
            .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
            .max_scroll_height(h.max(120.0))
            .column(Column::exact(40.0))
            .column(Column::initial(170.0))
            .column(Column::initial(250.0).clip(true))
            .column(Column::remainder().at_least(190.0))
            .header(22.0, |mut hd| {
                for t in ["N°", "Menu du poste", "Rôle", "Valeur"] {
                    hd.col(|ui| {
                        ui.label(RichText::new(crate::i18n::tr(t)).strong());
                    });
                }
            })
            .body(|body| {
                body.rows(26.0, rows.len(), |mut row| {
                    let m = rows[row.index()];
                    let raw = self.rig.menus.get(&m.num).cloned();
                    let waiting = self.rig.menu_wait.contains(&m.num);
                    let err = self.rig.menu_err.get(&m.num).cloned();
                    row.col(|ui| {
                        ui.label(RichText::new(format!("{:03}", m.num)).monospace().color(theme::MUTED()));
                    });
                    row.col(|ui| {
                        ui.label(RichText::new(&m.name).monospace());
                    });
                    row.col(|ui| {
                        // en anglais : le nom du menu affiché par le poste suffit, on montre le groupe
                        if crate::i18n::en() {
                            ui.label(crate::i18n::tr(&m.group));
                        } else {
                            ui.label(&m.fr).on_hover_text(&m.group);
                        }
                    });
                    row.col(|ui| {
                        let Some(raw) = raw else {
                            ui.label(RichText::new("—").color(theme::MUTED()));
                            return;
                        };
                        let can = rig_on && !waiting && !self.rig.menu_busy;
                        let mut new: Option<String> = None;
                        if CAT_LINK_MENUS.contains(&m.num) || m.kind == MKind::ReadOnly {
                            ui.label(RichText::new(m.show(&raw)).monospace())
                                .on_hover_text(crate::i18n::tr("À changer sur le poste : le modifier par le CAT couperait la liaison."));
                        } else {
                            ui.add_enabled_ui(can, |ui| match &m.kind {
                                MKind::Choice(opts) => {
                                    egui::ComboBox::from_id_salt(("menu", m.num)).width(170.0).selected_text(crate::i18n::tr(m.show(&raw))).height(320.0).show_ui(ui, |ui| {
                                        for (k, l) in opts {
                                            if ui.selectable_label(*k == raw, crate::i18n::tr(l)).clicked() && *k != raw {
                                                new = Some(k.clone());
                                            }
                                        }
                                    });
                                }
                                MKind::Num { lo, hi, step, unit, div } => {
                                    let mut v = self.rig.num_edit.get(&m.num).copied().unwrap_or_else(|| m.num_of(&raw).unwrap_or(*lo));
                                    let d = *div;
                                    let u = unit.clone();
                                    let r = ui.add(
                                        egui::DragValue::new(&mut v)
                                            .range(*lo..=*hi)
                                            .speed((*step as f64 / 4.0).max(0.25))
                                            .custom_formatter(move |x, _| {
                                                let s = if d > 1 { format!("{:.1}", x / d as f64).replace('.', crate::i18n::comma()) } else { format!("{x:.0}") };
                                                format!("{s} {u}").trim().to_string()
                                            })
                                            .custom_parser(move |t| {
                                                let t = t.trim().replace(',', ".");
                                                let n: String = t.chars().take_while(|c| c.is_ascii_digit() || *c == '.' || *c == '-' || *c == '+').collect();
                                                n.parse::<f64>().ok().map(|x| x * d as f64)
                                            }),
                                    );
                                    if r.changed() {
                                        self.rig.num_edit.insert(m.num, v);
                                    }
                                    if r.drag_stopped() || r.lost_focus() || !r.dragged() && !r.has_focus() {
                                        if let Some(x) = self.rig.num_edit.remove(&m.num) {
                                            let x = (lo + ((x - lo) / step) * step).clamp(*lo, *hi);
                                            if m.raw_of(x) != raw {
                                                new = Some(m.raw_of(x));
                                            }
                                        }
                                    }
                                }
                                MKind::Text => {
                                    let t = self.rig.text_edit.entry(m.num).or_insert_with(|| raw.clone());
                                    let r = ui.add(egui::TextEdit::singleline(t).desired_width(90.0).font(egui::TextStyle::Monospace));
                                    if r.lost_focus() && *t != raw && t.chars().count() == m.digits {
                                        new = Some(t.clone());
                                    }
                                }
                                MKind::ReadOnly => {}
                            });
                        }
                        if waiting {
                            ui.spinner();
                        } else if let Some(e) = &err {
                            ui.colored_label(theme::RED(), "⚠").on_hover_text(crate::i18n::tr(format!("Refusé : {e}")));
                        }
                        if let Some(v) = new {
                            self.rig.menu_wait.insert(m.num);
                            self.rig.text_edit.remove(&m.num);
                            send.push(RigCmd::MenuSet(m.num, v));
                        }
                    });
                });
            });
    }

    /// Vignette « Réglages audio » du panneau station, à la place du waterfall
    pub(crate) fn audio_vignette(&mut self, ui: &mut egui::Ui, size: egui::Vec2) -> bool {
        let s = self.shared.settings();
        let link = link_of(&s);
        let icom = link == Link::Icom;
        let pct_power = !matches!(link, Link::Yaesu) && !(s.rig_backend == "cat" && matches!(crate::cat::model(&s.cat_model).proto, Proto::Kenwood | Proto::Elecraft));
        let mut send: Vec<RigCmd> = vec![];
        let mut back = false;
        let mut open_win = false;
        ui.allocate_ui_with_layout(size, egui::Layout::top_down(egui::Align::Min), |ui| {
            ui.set_min_size(size);
            ui.set_max_size(size);
            ui.spacing_mut().item_spacing = egui::vec2(5.0, 3.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new(crate::i18n::tr("🔊 Audio")).strong().color(theme::ORANGE()));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button(crate::i18n::tr("Waterfall")).on_hover_text(crate::i18n::tr("Revenir au waterfall")).clicked() {
                        back = true;
                    }
                    if ui.small_button(crate::i18n::tr("Tous les réglages…")).on_hover_text(crate::i18n::tr("Fenêtre Réglages du poste")).clicked() {
                        open_win = true;
                    }
                });
            });
            ui.horizontal_wrapped(|ui| {
                for c in [Ctl::Nb, Ctl::Nr, Ctl::Dnf, Ctl::Narrow] {
                    if let Some(v) = self.rig.ctl.get(&c).copied() {
                        if RigUi::toggle_pill(ui, short_ctl(c), v != 0) {
                            self.rig.ctl.insert(c, (v == 0) as i32);
                            send.push(RigCmd::CtlSet(c, (v == 0) as i32));
                        }
                    }
                }
                for p in [TxParam::Proc, TxParam::Mon, TxParam::Vox] {
                    if let Some(v) = self.rig.tx.get(&p).copied() {
                        if RigUi::toggle_pill(ui, short_tx(p), v != 0) {
                            self.rig.tx.insert(p, (v == 0) as i32);
                            send.push(RigCmd::TxSet(p, (v == 0) as i32));
                        }
                    }
                }
            });
            if self.rig.ctl.is_empty() && self.rig.tx.is_empty() {
                ui.centered_and_justified(|ui| {
                    let m = if self.shared.status(|st| st.rig.is_none()) {
                        "Poste non connecté".to_string()
                    } else if !self.rig.ctl_msg.is_empty() {
                        self.rig.ctl_msg.clone()
                    } else {
                        "Lecture des réglages du poste…".to_string()
                    };
                    ui.label(RichText::new(crate::i18n::tr(m)).color(theme::MUTED()));
                });
                return;
            }
            enum It {
                C(Ctl),
                T(TxParam),
            }
            let order = [
                It::C(Ctl::Af),
                It::C(Ctl::Rf),
                It::C(Ctl::NrLvl),
                It::T(TxParam::Mic),
                It::T(TxParam::Power),
                It::T(TxParam::ProcLvl),
                It::T(TxParam::MonLvl),
                It::C(Ctl::Sql),
                It::C(Ctl::Width),
                It::T(TxParam::VoxGain),
            ];
            let items: Vec<It> = order
                .into_iter()
                .filter(|it| match it {
                    It::C(c) => self.rig.ctl.contains_key(c),
                    It::T(p) => self.rig.tx.contains_key(p),
                })
                .collect();
            let cols = if size.x >= 560.0 { 3usize } else { 2 };
            let items: Vec<It> = items.into_iter().take(cols * 3).collect();
            let col_w = (size.x - 12.0) / cols as f32;
            egui::Grid::new("aud_vig").num_columns(cols * 2).spacing([10.0, 2.0]).show(ui, |ui| {
                for (i, it) in items.iter().enumerate() {
                    match it {
                        It::C(c) => {
                            ui.label(RichText::new(crate::i18n::tr(short_ctl(*c))).small());
                            self.rig.ctl_widget(ui, *c, icom, col_w - 64.0, &mut send);
                        }
                        It::T(p) => {
                            ui.label(RichText::new(crate::i18n::tr(short_tx(*p))).small());
                            self.rig.tx_widget(ui, *p, pct_power, col_w - 64.0, &mut send);
                        }
                    }
                    if i % cols == cols - 1 {
                        ui.end_row();
                    }
                }
            });
        });
        if open_win {
            self.rig.open = true;
            self.rig.tab = 1;
        }
        for c in send {
            self.shared.rig_cmd(c);
        }
        back
    }
}

/// Menus en CSV : numéro;nom;valeur brute;valeur lisible
fn menu_csv(menus: &[MenuItem], vals: &BTreeMap<u16, String>) -> String {
    let mut out = String::from("numero;menu;valeur;lisible\n");
    for m in menus {
        if let Some(v) = vals.get(&m.num) {
            out.push_str(&format!("{:03};{};'{};{}\n", m.num, m.name, v, m.show(v)));
        }
    }
    out
}

/// Lit un fichier de menus : (numéro, valeur brute)
fn parse_menu_csv(txt: &str) -> Vec<(u16, String)> {
    txt.lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.split(';').collect();
            let n = f.first()?.trim().parse().ok()?;
            let v = f.get(2)?.trim().trim_start_matches('\'').to_string();
            (!v.is_empty()).then_some((n, v))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn menu_csv_aller_retour() {
        let menus = crate::rigctl::menus("ft991");
        let mut v = std::collections::BTreeMap::new();
        v.insert(1u16, "0300".to_string());
        v.insert(64u16, "-0100".to_string());
        v.insert(72u16, "1".to_string());
        let csv = super::menu_csv(menus, &v);
        let back = super::parse_menu_csv(&csv);
        assert_eq!(back, vec![(1, "0300".into()), (64, "-0100".into()), (72, "1".into())]);
    }
}

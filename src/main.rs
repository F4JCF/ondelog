#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod adif;
mod backup;
mod bands;
mod db;
mod rig;
mod settings;
mod shared;
mod sync;

use db::{Db, Profile, Qso};
use eframe::egui;
use egui::{Align, Color32, Key, Layout, RichText};
use egui_extras::{Column, TableBuilder};
use settings::Settings;
use shared::Shared;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, RwLock};
use std::time::Instant;

// ---------------------------------------------------------------------------------------------
// QSL : champs ADIF standard stockés dans les champs "extra" du QSO
// ---------------------------------------------------------------------------------------------

const SENT_VALUES: &[(&str, &str)] =
    &[("", "—"), ("Y", "Oui"), ("N", "Non"), ("R", "Demandée"), ("Q", "En file"), ("I", "Ignorer")];
const RCVD_VALUES: &[(&str, &str)] =
    &[("", "—"), ("Y", "Oui"), ("N", "Non"), ("R", "Demandée"), ("I", "Ignorer"), ("V", "Vérifiée")];
const VIA_VALUES: &[(&str, &str)] = &[("", "—"), ("B", "Bureau"), ("D", "Direct"), ("E", "Électronique")];

/// (libellé, champ statut envoyé, date envoi, champ statut reçu, date réception)
const QSL_KINDS: &[(&str, &str, &str, &str, &str)] = &[
    ("Papier", "QSL_SENT", "QSLSDATE", "QSL_RCVD", "QSLRDATE"),
    ("LoTW", "LOTW_QSL_SENT", "LOTW_QSLSDATE", "LOTW_QSL_RCVD", "LOTW_QSLRDATE"),
    ("eQSL", "EQSL_QSL_SENT", "EQSL_QSLSDATE", "EQSL_QSL_RCVD", "EQSL_QSLRDATE"),
];

fn ex<'a>(q: &'a Qso, k: &str) -> &'a str {
    q.extra.get(k).map(|s| s.as_str()).unwrap_or("")
}
fn set_ex(q: &mut Qso, k: &str, v: &str) {
    if v.is_empty() {
        q.extra.remove(k);
    } else {
        q.extra.insert(k.to_string(), v.to_string());
    }
}
fn today() -> String {
    chrono::Utc::now().format("%Y%m%d").to_string()
}

fn qsl_summary(q: &Qso, sent: bool) -> String {
    let mut s = String::new();
    for (label, sf, _, rf, _) in QSL_KINDS {
        let v = ex(q, if sent { sf } else { rf });
        if v == "Y" || v == "V" {
            s.push(label.chars().next().unwrap());
        }
    }
    if q.extra.get("CLUBLOG_QSO_UPLOAD_STATUS").map(|s| s == "Y").unwrap_or(false) && sent {
        s.push('C');
    }
    s
}

#[derive(Clone, Copy, PartialEq)]
enum ViewFilter {
    All,
    ActiveProfile,
    PaperToSend,
    PaperNotReceived,
    LotwNotSent,
    EqslNotSent,
    ClublogNotSent,
}

impl ViewFilter {
    const ALL: [ViewFilter; 7] = [
        ViewFilter::All,
        ViewFilter::ActiveProfile,
        ViewFilter::PaperToSend,
        ViewFilter::PaperNotReceived,
        ViewFilter::LotwNotSent,
        ViewFilter::EqslNotSent,
        ViewFilter::ClublogNotSent,
    ];
    fn label(self) -> &'static str {
        match self {
            ViewFilter::All => "Tous les QSO",
            ViewFilter::ActiveProfile => "Profil actif uniquement",
            ViewFilter::PaperToSend => "QSL papier à envoyer (demandée / en file)",
            ViewFilter::PaperNotReceived => "QSL papier envoyée, non reçue",
            ViewFilter::LotwNotSent => "LoTW non envoyés",
            ViewFilter::EqslNotSent => "eQSL non envoyés",
            ViewFilter::ClublogNotSent => "Club Log non envoyés",
        }
    }
    fn keep(self, q: &Qso, profile: &str) -> bool {
        match self {
            ViewFilter::All => true,
            ViewFilter::ActiveProfile => ex(q, "APP_ONDELOG_PROFILE") == profile,
            ViewFilter::PaperToSend => matches!(ex(q, "QSL_SENT"), "R" | "Q"),
            ViewFilter::PaperNotReceived => ex(q, "QSL_SENT") == "Y" && !matches!(ex(q, "QSL_RCVD"), "Y" | "V"),
            ViewFilter::LotwNotSent => !matches!(ex(q, "LOTW_QSL_SENT"), "Y" | "I"),
            ViewFilter::EqslNotSent => !matches!(ex(q, "EQSL_QSL_SENT"), "Y" | "I"),
            ViewFilter::ClublogNotSent => ex(q, "CLUBLOG_QSO_UPLOAD_STATUS") != "Y",
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Formulaire de saisie
// ---------------------------------------------------------------------------------------------

struct Form {
    q: Qso,
    freq: String,
    date: String,
    time: String,
    auto_time: bool,
    editing: bool,
    focus_call: bool,
}

impl Form {
    fn new() -> Form {
        Form {
            q: Qso { mode: "SSB".into(), rst_sent: "59".into(), rst_rcvd: "59".into(), ..Default::default() },
            freq: String::new(),
            date: String::new(),
            time: String::new(),
            auto_time: true,
            editing: false,
            focus_call: true,
        }
    }
    /// Prépare le QSO suivant en gardant fréquence, bande, mode et puissance
    fn next(&mut self) {
        let keep = Qso {
            freq: self.q.freq,
            band: self.q.band.clone(),
            mode: self.q.mode.clone(),
            rst_sent: bands::default_rst(&self.q.mode).into(),
            rst_rcvd: bands::default_rst(&self.q.mode).into(),
            tx_pwr: if self.editing { String::new() } else { self.q.tx_pwr.clone() },
            ..Default::default()
        };
        self.q = keep;
        self.auto_time = true;
        self.editing = false;
        self.focus_call = true;
    }
    fn load(&mut self, q: &Qso) {
        self.q = q.clone();
        self.freq = if q.freq > 0.0 { format!("{:.4}", q.freq) } else { String::new() };
        let (d, t) = q.start.split_once(' ').unwrap_or((&q.start, ""));
        self.date = d.to_string();
        self.time = t.to_string();
        self.auto_time = false;
        self.editing = true;
    }
}

// ---------------------------------------------------------------------------------------------
// Application
// ---------------------------------------------------------------------------------------------

struct App {
    shared: Arc<Shared>,
    db: Db,
    qsos: Vec<Qso>,
    seen_version: u64,
    view: Vec<usize>,
    view_key: Option<(String, u8, String, usize)>,
    profiles: Vec<Profile>,
    form: Form,
    search: String,
    filter: ViewFilter,
    selected: BTreeSet<String>,
    last_clicked: Option<usize>,
    toast: Option<(String, Instant)>,
    last_rig: Option<(f64, String)>,
    // fenêtres
    settings_win: Option<Settings>,
    profiles_win: Option<(Option<usize>, Profile)>,
    stats_win: bool,
    confirm_delete: bool,
    dupe_cache: (String, Vec<usize>),
}

impl App {
    fn new(cc: &eframe::CreationContext, settings: Settings) -> App {
        let ctx = cc.egui_ctx.clone();
        ctx.style_mut(|s| {
            s.spacing.item_spacing = egui::vec2(6.0, 4.0);
        });
        let shared = Arc::new(Shared {
            settings: RwLock::new(settings),
            status: Mutex::new(Default::default()),
            data_version: Default::default(),
            local_change: Default::default(),
            sync_now: Default::default(),
            backup_now: Default::default(),
            ctx,
            db_path: db::db_path(),
        });
        let db = Db::open(&shared.db_path).expect("impossible d'ouvrir la base de données");
        sync::start(shared.clone());
        backup::start(shared.clone());
        rig::start(shared.clone());
        let mut app = App {
            shared,
            db,
            qsos: vec![],
            seen_version: u64::MAX,
            view: vec![],
            view_key: None,
            profiles: vec![],
            form: Form::new(),
            search: String::new(),
            filter: ViewFilter::All,
            selected: BTreeSet::new(),
            last_clicked: None,
            toast: None,
            last_rig: None,
            settings_win: None,
            profiles_win: None,
            stats_win: false,
            confirm_delete: false,
            dupe_cache: (String::from("\u{0}"), vec![]),
        };
        app.reload();
        if app.profiles.is_empty() {
            let mut p = Profile { name: "Station fixe".into(), tx_pwr: "100".into(), ..Default::default() };
            app.db.save_profile(&mut p);
            app.reload();
            app.profiles_win = Some((Some(0), app.profiles[0].clone()));
        }
        let active = app.shared.settings().active_profile;
        if !app.profiles.iter().any(|p| p.name == active) {
            let name = app.profiles[0].name.clone();
            app.set_active_profile(&name);
        }
        app.form.q.tx_pwr = app.active_profile().map(|p| p.tx_pwr.clone()).unwrap_or_default();
        app
    }

    fn reload(&mut self) {
        self.qsos = self.db.all_active();
        self.profiles = self.db.profiles(false);
        self.view_key = None;
        self.dupe_cache.0 = "\u{0}".into();
        self.seen_version = self.shared.data_version.load(Ordering::SeqCst);
    }

    fn toast(&mut self, s: impl Into<String>) {
        self.toast = Some((s.into(), Instant::now()));
    }

    fn device_id(&self) -> String {
        self.shared.settings().device_id
    }

    fn active_profile(&self) -> Option<&Profile> {
        let name = self.shared.settings().active_profile;
        self.profiles.iter().find(|p| p.name == name)
    }

    fn set_active_profile(&mut self, name: &str) {
        let mut s = self.shared.settings.write().unwrap();
        s.active_profile = name.to_string();
        s.save();
        drop(s);
        self.view_key = None;
    }

    fn local_changed(&mut self) {
        self.shared.local_change.store(true, Ordering::SeqCst);
        self.reload();
    }

    fn refresh_view(&mut self) {
        let profile = self.shared.settings().active_profile;
        let key = (self.search.to_uppercase(), self.filter as u8, profile.clone(), self.qsos.len());
        if self.view_key.as_ref() == Some(&key) {
            return;
        }
        let needle = key.0.trim().to_string();
        self.view = self
            .qsos
            .iter()
            .enumerate()
            .filter(|(_, q)| self.filter.keep(q, &profile))
            .filter(|(_, q)| {
                needle.is_empty()
                    || q.call.contains(&needle)
                    || q.gridsquare.contains(&needle)
                    || q.name.to_uppercase().contains(&needle)
                    || q.qth.to_uppercase().contains(&needle)
                    || q.start.starts_with(&needle)
                    || q.band.to_uppercase() == needle
                    || q.mode == needle
            })
            .map(|(i, _)| i)
            .collect();
        self.view_key = Some(key);
    }

    /// QSO concernés par une action groupée : la sélection, sinon la vue filtrée
    fn targets(&self) -> Vec<Qso> {
        if self.selected.is_empty() {
            self.view.iter().map(|&i| self.qsos[i].clone()).collect()
        } else {
            self.qsos.iter().filter(|q| self.selected.contains(&q.uuid)).cloned().collect()
        }
    }

    fn save_form(&mut self) {
        let f = &mut self.form;
        let call = f.q.call.trim().to_uppercase();
        if call.is_empty() {
            self.toast("Indicatif vide");
            return;
        }
        f.q.call = call;
        f.q.freq = f.freq.trim().replace(',', ".").parse().unwrap_or(0.0);
        if f.q.band.is_empty() {
            f.q.band = bands::band_for(f.q.freq).unwrap_or("").to_string();
        }
        if f.auto_time && !f.editing {
            f.q.start = chrono::Utc::now().format("%Y-%m-%d %H:%M:%S").to_string();
        } else {
            let mut t = f.time.trim().replace(':', "");
            while t.len() < 6 {
                t.push('0');
            }
            let d = f.date.trim().replace('-', "");
            if d.len() != 8 || !d.chars().all(|c| c.is_ascii_digit()) || !t.chars().all(|c| c.is_ascii_digit()) {
                self.toast("Date (AAAA-MM-JJ) ou heure (HH:MM) invalide");
                return;
            }
            f.q.start = format!("{}-{}-{} {}:{}:{}", &d[0..4], &d[4..6], &d[6..8], &t[0..2], &t[2..4], &t[4..6]);
        }
        f.q.gridsquare = f.q.gridsquare.trim().to_uppercase();
        let mut q = f.q.clone();
        if !f.editing {
            if let Some(p) = self.active_profile() {
                p.apply(&mut q);
            }
        }
        let dev = self.device_id();
        let editing = self.form.editing;
        match self.db.save_local(&mut q, &dev) {
            Ok(_) => {
                self.toast(format!("{} {} : {}", if editing { "Modifié" } else { "Enregistré" }, q.call, &q.start[..16]));
                self.form.next();
                if !editing {
                    self.form.q.tx_pwr = q.tx_pwr.clone();
                }
                self.local_changed();
            }
            Err(e) => self.toast(format!("Erreur : {e}")),
        }
    }

    fn update_many(&mut self, f: impl Fn(&mut Qso)) -> usize {
        let dev = self.device_id();
        let mut list = self.targets();
        let n = list.len();
        let _ = self.db.conn.execute_batch("BEGIN");
        for q in list.iter_mut() {
            f(q);
            let _ = self.db.save_local(q, &dev);
        }
        let _ = self.db.conn.execute_batch("COMMIT");
        self.local_changed();
        n
    }

    fn import_adif(&mut self) {
        let Some(path) = rfd::FileDialog::new().add_filter("ADIF", &["adi", "adif", "ADI"]).pick_file() else { return };
        let text = match std::fs::read(&path) {
            Ok(b) => String::from_utf8_lossy(&b).to_string(),
            Err(e) => return self.toast(format!("Lecture impossible : {e}")),
        };
        let dev = self.device_id();
        match import_text(&mut self.db, &self.qsos, &dev, &text) {
            Ok((n, dupes)) => {
                self.toast(format!("Import : {n} QSO ajoutés, {dupes} doublons ignorés"));
                self.local_changed();
            }
            Err(e) => self.toast(format!("Erreur d'import : {e}")),
        }
    }

    fn export_adif(&mut self, list: Vec<Qso>, default_name: &str) {
        if list.is_empty() {
            return self.toast("Aucun QSO à exporter");
        }
        let Some(path) = rfd::FileDialog::new().add_filter("ADIF", &["adi"]).set_file_name(default_name).save_file() else {
            return;
        };
        match std::fs::write(&path, adif::export(&list)) {
            Ok(_) => self.toast(format!("{} QSO exportés vers {}", list.len(), path.display())),
            Err(e) => self.toast(format!("Erreur d'export : {e}")),
        }
    }

    // ----------------------------------------------------------------------------- panneaux

    fn menu(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("menu").show(ctx, |ui| {
            egui::menu::bar(ui, |ui| {
                ui.menu_button("Fichier", |ui| {
                    if ui.button("Importer un fichier ADIF…").clicked() {
                        ui.close_menu();
                        self.import_adif();
                    }
                    if ui.button("Exporter tout le carnet (ADIF)…").clicked() {
                        ui.close_menu();
                        self.export_adif(self.qsos.clone(), "ondelog.adi");
                    }
                    if ui.button("Exporter la sélection / la vue (ADIF)…").clicked() {
                        ui.close_menu();
                        let t = self.targets();
                        self.export_adif(t, "ondelog-selection.adi");
                    }
                    ui.separator();
                    if ui.button("Ouvrir le dossier des données").clicked() {
                        ui.close_menu();
                        let dir = settings::data_dir();
                        let _ = if cfg!(windows) {
                            std::process::Command::new("explorer").arg(dir).spawn()
                        } else {
                            std::process::Command::new("xdg-open").arg(dir).spawn()
                        };
                    }
                    ui.separator();
                    if ui.button("Quitter").clicked() {
                        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                });
                ui.menu_button("Station", |ui| {
                    if ui.button("Profils de station…").clicked() {
                        ui.close_menu();
                        let idx = self.profiles.iter().position(|p| Some(p) == self.active_profile());
                        let p = idx.map(|i| self.profiles[i].clone()).unwrap_or_default();
                        self.profiles_win = Some((idx, p));
                    }
                    if ui.button("Statistiques…").clicked() {
                        ui.close_menu();
                        self.stats_win = true;
                    }
                });
                ui.menu_button("QSL", |ui| {
                    let n = if self.selected.is_empty() { self.view.len() } else { self.selected.len() };
                    ui.label(RichText::new(format!(
                        "S'applique à : {} ({n} QSO)",
                        if self.selected.is_empty() { "la vue filtrée" } else { "la sélection" }
                    )).weak());
                    ui.separator();
                    for (label, sf, sd, rf, rd) in QSL_KINDS {
                        if ui.button(format!("Marquer {label} : envoyée aujourd'hui")).clicked() {
                            ui.close_menu();
                            let n = self.update_many(|q| {
                                set_ex(q, sf, "Y");
                                set_ex(q, sd, &today());
                            });
                            self.toast(format!("{n} QSO marqués {label} envoyée"));
                        }
                        if ui.button(format!("Marquer {label} : reçue aujourd'hui")).clicked() {
                            ui.close_menu();
                            let n = self.update_many(|q| {
                                set_ex(q, rf, "Y");
                                set_ex(q, rd, &today());
                            });
                            self.toast(format!("{n} QSO marqués {label} reçue"));
                        }
                    }
                    if ui.button("Marquer QSL papier : demandée (à envoyer)").clicked() {
                        ui.close_menu();
                        let n = self.update_many(|q| set_ex(q, "QSL_SENT", "R"));
                        self.toast(format!("{n} QSO à envoyer en QSL papier"));
                    }
                    if ui.button("Marquer Club Log : envoyé aujourd'hui").clicked() {
                        ui.close_menu();
                        let n = self.update_many(|q| {
                            set_ex(q, "CLUBLOG_QSO_UPLOAD_STATUS", "Y");
                            set_ex(q, "CLUBLOG_QSO_UPLOAD_DATE", &today());
                        });
                        self.toast(format!("{n} QSO marqués envoyés à Club Log"));
                    }
                    ui.separator();
                    if ui.button("Exporter pour LoTW / eQSL / Club Log (ADIF)…").on_hover_text(
                        "Exporte la sélection ou la vue. Signez ensuite le fichier avec TQSL pour LoTW, ou téléversez-le sur eQSL / Club Log, puis marquez les QSO comme envoyés."
                    ).clicked() {
                        ui.close_menu();
                        let t = self.targets();
                        self.export_adif(t, "ondelog-qsl.adi");
                    }
                });
                ui.menu_button("Réseau", |ui| {
                    if ui.button("Synchroniser maintenant").clicked() {
                        ui.close_menu();
                        self.shared.sync_now.store(true, Ordering::SeqCst);
                    }
                    if ui.button("Sauvegarder sur Nextcloud maintenant").clicked() {
                        ui.close_menu();
                        self.shared.backup_now.store(true, Ordering::SeqCst);
                        self.toast("Sauvegarde Nextcloud demandée");
                    }
                });
                if ui.button("Paramètres").clicked() {
                    self.settings_win = Some(self.shared.settings());
                }

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(RichText::new(chrono::Utc::now().format("%d/%m/%Y  %H:%M:%S UTC").to_string()).monospace());
                    ui.separator();
                    let active = self.shared.settings().active_profile;
                    let label = self
                        .active_profile()
                        .map(|p| format!("{}  ({})", p.name, if p.station_callsign.is_empty() { "indicatif ?" } else { &p.station_callsign }))
                        .unwrap_or_else(|| "—".into());
                    let mut choice = active.clone();
                    egui::ComboBox::from_id_salt("profile")
                        .selected_text(RichText::new(label).strong())
                        .width(240.0)
                        .show_ui(ui, |ui| {
                            for p in &self.profiles {
                                ui.selectable_value(&mut choice, p.name.clone(), format!("{} ({})", p.name, p.station_callsign));
                            }
                        });
                    ui.label("Profil :");
                    if choice != active {
                        self.set_active_profile(&choice);
                        self.form.q.tx_pwr = self.active_profile().map(|p| p.tx_pwr.clone()).unwrap_or_default();
                    }
                });
            });
        });
    }

    fn status_bar(&mut self, ctx: &egui::Context) {
        let st = self.shared.status.lock().unwrap();
        let peers: Vec<String> = st.peers.values().map(|p| p.name.clone()).collect();
        let sync_msg = st.sync_msg.clone();
        let backup_msg = st.backup_msg.clone();
        let at_home = st.at_home;
        let rig = st.rig.clone();
        let rig_msg = st.rig_msg.clone();
        drop(st);
        let cfg = self.shared.settings();
        egui::TopBottomPanel::bottom("status").show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(format!("{} QSO", self.qsos.len()));
                ui.separator();
                if !cfg.sync_enabled {
                    ui.label("Synchro : désactivée");
                } else if cfg.sync_key.is_empty() {
                    ui.colored_label(Color32::from_rgb(220, 150, 0), "Synchro : définir une clé (Paramètres)");
                } else if peers.is_empty() {
                    ui.label("Synchro : aucun autre PC détecté").on_hover_text(&sync_msg);
                } else {
                    ui.colored_label(Color32::from_rgb(60, 180, 75), format!("Synchro : {}", peers.join(", ")))
                        .on_hover_text(&sync_msg);
                }
                ui.separator();
                if cfg.nc_enabled {
                    let home = match at_home {
                        Some(true) => "domicile",
                        Some(false) => "hors domicile",
                        None => "…",
                    };
                    let last = self.db.meta_get("nc_last_time").unwrap_or_else(|| "jamais".into());
                    ui.label(format!("Nextcloud ({home}) : dernière sauvegarde {last}")).on_hover_text(&backup_msg);
                } else {
                    ui.label("Nextcloud : non configuré");
                }
                if cfg.rig_enabled {
                    ui.separator();
                    match rig {
                        Some((f, m)) => ui.label(format!("Poste : {:.4} MHz {m}", f)),
                        None => ui.colored_label(Color32::GRAY, "Poste : —").on_hover_text(&rig_msg),
                    };
                }
                if let Some((t, at)) = &self.toast {
                    if at.elapsed().as_secs() < 6 {
                        ui.separator();
                        ui.label(RichText::new(t).strong());
                    }
                }
            });
        });
    }

    fn entry_panel(&mut self, ctx: &egui::Context) {
        // Suivi du poste (rigctld)
        let rig = self.shared.status.lock().unwrap().rig.clone();
        if rig != self.last_rig {
            if let Some((f, m)) = &rig {
                if !self.form.editing {
                    self.form.freq = format!("{f:.4}");
                    self.form.q.band = bands::band_for(*f).unwrap_or("").to_string();
                    let digital = matches!(self.form.q.mode.as_str(), "FT8" | "FT4" | "RTTY" | "PSK" | "JS8" | "JT65" | "MFSK" | "OLIVIA" | "SSTV");
                    if !(digital && m.starts_with("PKT")) {
                        let nm = bands::hamlib_mode(m).to_string();
                        if nm != self.form.q.mode {
                            self.form.q.rst_sent = bands::default_rst(&nm).into();
                            self.form.q.rst_rcvd = bands::default_rst(&nm).into();
                            self.form.q.mode = nm;
                        }
                    }
                }
            }
            self.last_rig = rig;
        }

        egui::SidePanel::left("entry").resizable(true).default_width(430.0).min_width(320.0).show(ctx, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.add_space(4.0);
                ui.heading(if self.form.editing { "Modifier le QSO" } else { "Nouveau QSO" });
                ui.add_space(4.0);
                let f = &mut self.form;
                let mut save = false;

                let call = ui.add(
                    egui::TextEdit::singleline(&mut f.q.call)
                        .hint_text("Indicatif")
                        .font(egui::TextStyle::Heading)
                        .desired_width(f32::INFINITY),
                );
                if f.focus_call {
                    call.request_focus();
                    f.focus_call = false;
                }
                if call.changed() {
                    f.q.call = f.q.call.to_uppercase();
                }
                if call.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                    save = true;
                }

                egui::Grid::new("form").num_columns(2).spacing([8.0, 6.0]).show(ui, |ui| {
                    let mut enter = |r: egui::Response, ui: &mut egui::Ui| {
                        if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                            save = true;
                        }
                    };
                    ui.label("Date / heure UTC");
                    ui.horizontal(|ui| {
                        if f.auto_time && !f.editing {
                            let now = chrono::Utc::now();
                            f.date = now.format("%Y-%m-%d").to_string();
                            f.time = now.format("%H:%M:%S").to_string();
                        }
                        let r1 = ui.add_enabled(!f.auto_time || f.editing, egui::TextEdit::singleline(&mut f.date).desired_width(90.0));
                        let r2 = ui.add_enabled(!f.auto_time || f.editing, egui::TextEdit::singleline(&mut f.time).desired_width(70.0));
                        enter(r1, ui);
                        enter(r2, ui);
                        if !f.editing {
                            ui.checkbox(&mut f.auto_time, "auto");
                        }
                    });
                    ui.end_row();

                    ui.label("Fréquence (MHz)");
                    ui.horizontal(|ui| {
                        let r = ui.add(egui::TextEdit::singleline(&mut f.freq).desired_width(90.0));
                        if r.changed() {
                            if let Ok(v) = f.freq.replace(',', ".").parse::<f64>() {
                                if let Some(b) = bands::band_for(v) {
                                    f.q.band = b.to_string();
                                }
                            }
                        }
                        enter(r, ui);
                        egui::ComboBox::from_id_salt("band")
                            .selected_text(if f.q.band.is_empty() { "bande" } else { &f.q.band })
                            .width(70.0)
                            .show_ui(ui, |ui| {
                                for (b, _, _) in bands::BANDS {
                                    ui.selectable_value(&mut f.q.band, b.to_string(), *b);
                                }
                            });
                    });
                    ui.end_row();

                    ui.label("Mode");
                    let before = f.q.mode.clone();
                    egui::ComboBox::from_id_salt("mode").selected_text(&f.q.mode).width(110.0).show_ui(ui, |ui| {
                        for m in bands::MODES {
                            ui.selectable_value(&mut f.q.mode, m.to_string(), *m);
                        }
                    });
                    if before != f.q.mode && !f.editing {
                        f.q.rst_sent = bands::default_rst(&f.q.mode).into();
                        f.q.rst_rcvd = bands::default_rst(&f.q.mode).into();
                    }
                    ui.end_row();

                    ui.label("RST envoyé / reçu");
                    ui.horizontal(|ui| {
                        let a = ui.add(egui::TextEdit::singleline(&mut f.q.rst_sent).desired_width(50.0));
                        enter(a, ui);
                        let b = ui.add(egui::TextEdit::singleline(&mut f.q.rst_rcvd).desired_width(50.0));
                        enter(b, ui);
                    });
                    ui.end_row();

                    for (label, val) in [
                        ("Nom", &mut f.q.name),
                        ("QTH", &mut f.q.qth),
                        ("Locator", &mut f.q.gridsquare),
                        ("Puissance (W)", &mut f.q.tx_pwr),
                        ("Commentaire", &mut f.q.comment),
                    ] {
                        ui.label(label);
                        let r = ui.add(egui::TextEdit::singleline(val).desired_width(f32::INFINITY));
                        enter(r, ui);
                        ui.end_row();
                    }
                });

                egui::CollapsingHeader::new("QSL").default_open(false).show(ui, |ui| {
                    egui::Grid::new("qsl").num_columns(5).spacing([6.0, 4.0]).show(ui, |ui| {
                        ui.label("");
                        ui.label(RichText::new("Envoyée").strong());
                        ui.label(RichText::new("le").strong());
                        ui.label(RichText::new("Reçue").strong());
                        ui.label(RichText::new("le").strong());
                        ui.end_row();
                        for (label, sf, sd, rf, rd) in QSL_KINDS {
                            ui.label(*label);
                            qsl_combo(ui, &mut f.q, sf, sd, SENT_VALUES);
                            date_edit(ui, &mut f.q, sd);
                            qsl_combo(ui, &mut f.q, rf, rd, RCVD_VALUES);
                            date_edit(ui, &mut f.q, rd);
                            ui.end_row();
                        }
                        ui.label("Club Log");
                        qsl_combo(ui, &mut f.q, "CLUBLOG_QSO_UPLOAD_STATUS", "CLUBLOG_QSO_UPLOAD_DATE", &[("", "—"), ("Y", "Oui"), ("N", "Non"), ("M", "Modifié")]);
                        date_edit(ui, &mut f.q, "CLUBLOG_QSO_UPLOAD_DATE");
                        ui.end_row();
                    });
                    ui.horizontal(|ui| {
                        ui.label("Envoi papier par");
                        qsl_combo(ui, &mut f.q, "QSL_SENT_VIA", "", VIA_VALUES);
                        ui.label("Manager");
                        let mut v = ex(&f.q, "QSL_VIA").to_string();
                        if ui.add(egui::TextEdit::singleline(&mut v).desired_width(80.0)).changed() {
                            set_ex(&mut f.q, "QSL_VIA", &v.to_uppercase());
                        }
                    });
                });

                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui.add(egui::Button::new(RichText::new(if f.editing { "Enregistrer les modifications" } else { "Enregistrer (Entrée)" }).strong())).clicked() {
                        save = true;
                    }
                    if ui.button(if f.editing { "Annuler" } else { "Effacer (Échap)" }).clicked()
                        || ui.input(|i| i.key_pressed(Key::Escape))
                    {
                        f.next();
                    }
                });
                if f.editing {
                    let station = format!("Station : {}  {}  {}", f.q.station_callsign, f.q.my_gridsquare, ex(&f.q, "APP_ONDELOG_PROFILE"));
                    ui.label(RichText::new(station).weak());
                }
                if save {
                    self.save_form();
                }

                // QSO précédents avec cet indicatif
                let call = self.form.q.call.trim().to_uppercase();
                if call.len() >= 3 {
                    if self.dupe_cache.0 != call {
                        let list = self.qsos.iter().enumerate().filter(|(_, q)| q.call == call).map(|(i, _)| i).take(200).collect();
                        self.dupe_cache = (call.clone(), list);
                    }
                    let list = &self.dupe_cache.1;
                    ui.separator();
                    if list.is_empty() {
                        ui.colored_label(Color32::from_rgb(60, 180, 75), "Nouvel indicatif");
                    } else {
                        let same = list.iter().any(|&i| self.qsos[i].band == self.form.q.band && self.qsos[i].mode == self.form.q.mode);
                        if same && !self.form.editing {
                            ui.colored_label(Color32::from_rgb(230, 120, 0), "Doublon : déjà contacté sur cette bande et ce mode");
                        }
                        ui.label(format!("Déjà contacté {} fois :", list.len()));
                        for &i in list.iter().take(12) {
                            let q = &self.qsos[i];
                            ui.label(RichText::new(format!("{}  {:>5} {:<5} {}", &q.start[..16], q.band, q.mode, q.name)).monospace().small());
                        }
                        if let Some(&i) = list.first() {
                            let q = &self.qsos[i];
                            if !self.form.editing && self.form.q.name.is_empty() && !q.name.is_empty() {
                                if ui.small_button(format!("Reprendre nom/QTH/locator ({})", q.name)).clicked() {
                                    self.form.q.name = q.name.clone();
                                    self.form.q.qth = q.qth.clone();
                                    self.form.q.gridsquare = q.gridsquare.clone();
                                }
                            }
                        }
                    }
                }
            });
        });
    }

    fn log_table(&mut self, ctx: &egui::Context) {
        self.refresh_view();
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label("Rechercher");
                ui.add(egui::TextEdit::singleline(&mut self.search).hint_text("indicatif, nom, locator, date, bande…").desired_width(220.0));
                egui::ComboBox::from_id_salt("filter").selected_text(self.filter.label()).width(260.0).show_ui(ui, |ui| {
                    for v in ViewFilter::ALL {
                        ui.selectable_value(&mut self.filter, v, v.label());
                    }
                });
                ui.label(format!("{} affichés", self.view.len()));
                if !self.selected.is_empty() {
                    ui.separator();
                    ui.label(format!("{} sélectionnés", self.selected.len()));
                    if ui.small_button("Désélectionner").clicked() {
                        self.selected.clear();
                    }
                    if ui.small_button("Supprimer…").clicked() {
                        self.confirm_delete = true;
                    }
                }
            });
            ui.separator();

            let mut clicked: Option<(usize, bool)> = None;
            let mut dbl: Option<usize> = None;
            let row_h = ui.text_style_height(&egui::TextStyle::Body) + 4.0;
            let view = &self.view;
            let qsos = &self.qsos;
            let selected = &self.selected;
            TableBuilder::new(ui)
                .striped(true)
                .resizable(true)
                .sense(egui::Sense::click())
                .cell_layout(Layout::left_to_right(Align::Center))
                .column(Column::initial(130.0).at_least(90.0))
                .column(Column::initial(90.0).at_least(60.0))
                .column(Column::initial(50.0))
                .column(Column::initial(80.0))
                .column(Column::initial(55.0))
                .column(Column::initial(40.0))
                .column(Column::initial(40.0))
                .column(Column::initial(110.0))
                .column(Column::initial(65.0))
                .column(Column::initial(90.0))
                .column(Column::initial(45.0))
                .column(Column::initial(45.0))
                .column(Column::remainder().at_least(80.0))
                .header(row_h + 2.0, |mut h| {
                    for t in ["Date UTC", "Indicatif", "Bande", "Fréq.", "Mode", "Env.", "Reçu", "Nom", "Locator", "Station", "QSL E", "QSL R", "Commentaire"] {
                        h.col(|ui| {
                            ui.strong(t);
                        });
                    }
                })
                .body(|body| {
                    body.rows(row_h, view.len(), |mut row| {
                        let vi = row.index();
                        let q = &qsos[view[vi]];
                        row.set_selected(selected.contains(&q.uuid));
                        row.col(|ui| {
                            ui.label(RichText::new(&q.start[..16]).monospace());
                        });
                        row.col(|ui| {
                            ui.label(RichText::new(&q.call).strong());
                        });
                        row.col(|ui| {
                            ui.label(&q.band);
                        });
                        row.col(|ui| {
                            if q.freq > 0.0 {
                                ui.label(format!("{:.4}", q.freq));
                            }
                        });
                        row.col(|ui| {
                            ui.label(&q.mode);
                        });
                        row.col(|ui| {
                            ui.label(&q.rst_sent);
                        });
                        row.col(|ui| {
                            ui.label(&q.rst_rcvd);
                        });
                        row.col(|ui| {
                            ui.label(&q.name);
                        });
                        row.col(|ui| {
                            ui.label(&q.gridsquare);
                        });
                        row.col(|ui| {
                            ui.label(&q.station_callsign);
                        });
                        row.col(|ui| {
                            ui.label(qsl_summary(q, true));
                        });
                        row.col(|ui| {
                            ui.colored_label(Color32::from_rgb(60, 180, 75), qsl_summary(q, false));
                        });
                        row.col(|ui| {
                            ui.label(&q.comment);
                        });
                        let r = row.response();
                        if r.double_clicked() {
                            dbl = Some(vi);
                        } else if r.clicked() {
                            clicked = Some((vi, false));
                        }
                    });
                });

            let mods = ctx.input(|i| i.modifiers);
            if let Some(vi) = dbl {
                let q = self.qsos[self.view[vi]].clone();
                self.form.load(&q);
            } else if let Some((vi, _)) = clicked {
                let uuid = self.qsos[self.view[vi]].uuid.clone();
                if mods.shift {
                    if let Some(a) = self.last_clicked {
                        let (lo, hi) = (a.min(vi), a.max(vi));
                        for i in lo..=hi.min(self.view.len() - 1) {
                            self.selected.insert(self.qsos[self.view[i]].uuid.clone());
                        }
                    }
                } else if mods.command {
                    if !self.selected.remove(&uuid) {
                        self.selected.insert(uuid);
                    }
                } else if self.selected.len() == 1 && self.selected.contains(&uuid) {
                    self.selected.clear();
                } else {
                    self.selected.clear();
                    self.selected.insert(uuid);
                }
                self.last_clicked = Some(vi);
            }
        });
        if !self.selected.is_empty() && ctx.input(|i| i.key_pressed(Key::Delete)) && !ctx.wants_keyboard_input() {
            self.confirm_delete = true;
        }
    }

    // ----------------------------------------------------------------------------- fenêtres

    fn windows(&mut self, ctx: &egui::Context) {
        if self.confirm_delete {
            egui::Window::new("Confirmer la suppression").collapsible(false).resizable(false).show(ctx, |ui| {
                ui.label(format!("Supprimer {} QSO ? La suppression sera aussi synchronisée sur l'autre PC.", self.selected.len()));
                ui.horizontal(|ui| {
                    if ui.button("Supprimer").clicked() {
                        let n = self.update_many(|q| q.deleted = true);
                        self.selected.clear();
                        self.confirm_delete = false;
                        self.toast(format!("{n} QSO supprimés"));
                    }
                    if ui.button("Annuler").clicked() {
                        self.confirm_delete = false;
                    }
                });
            });
        }

        if self.stats_win {
            let mut open = true;
            egui::Window::new("Statistiques").open(&mut open).show(ctx, |ui| {
                let mut by_band: BTreeMap<&str, usize> = BTreeMap::new();
                let mut by_mode: BTreeMap<&str, usize> = BTreeMap::new();
                let mut calls = std::collections::HashSet::new();
                let (mut pr, mut lr, mut er) = (0, 0, 0);
                for &i in &self.view {
                    let q = &self.qsos[i];
                    *by_band.entry(q.band.as_str()).or_default() += 1;
                    *by_mode.entry(q.mode.as_str()).or_default() += 1;
                    calls.insert(q.call.as_str());
                    pr += matches!(ex(q, "QSL_RCVD"), "Y" | "V") as usize;
                    lr += matches!(ex(q, "LOTW_QSL_RCVD"), "Y" | "V") as usize;
                    er += matches!(ex(q, "EQSL_QSL_RCVD"), "Y" | "V") as usize;
                }
                ui.label(format!("Vue actuelle : {} QSO, {} indicatifs différents", self.view.len(), calls.len()));
                ui.label(format!("QSL reçues : papier {pr}, LoTW {lr}, eQSL {er}"));
                ui.separator();
                ui.columns(2, |c| {
                    c[0].strong("Par bande");
                    for (b, n) in &by_band {
                        c[0].label(format!("{b:>6} : {n}"));
                    }
                    c[1].strong("Par mode");
                    for (m, n) in &by_mode {
                        c[1].label(format!("{m:>6} : {n}"));
                    }
                });
            });
            self.stats_win = open;
        }

        if let Some((idx, mut p)) = self.profiles_win.take() {
            let mut keep = true;
            let mut sel = idx;
            egui::Window::new("Profils de station").collapsible(false).resizable(false).open(&mut keep).show(ctx, |ui| {
                ui.label("Un profil par situation : station fixe, portable (/P), mobile, opération depuis un autre pays (EA/F4XXX)…");
                ui.separator();
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(170.0);
                        for (i, pr) in self.profiles.iter().enumerate() {
                            if ui.selectable_label(sel == Some(i), &pr.name).clicked() {
                                sel = Some(i);
                                p = pr.clone();
                            }
                        }
                        if ui.button("+ Nouveau profil").clicked() {
                            sel = None;
                            p = Profile { name: "Nouveau profil".into(), ..p.clone() };
                        }
                    });
                    ui.separator();
                    ui.vertical(|ui| {
                        egui::Grid::new("pf").num_columns(2).show(ui, |ui| {
                            ui.label("Nom du profil");
                            ui.add_enabled(sel.is_none(), egui::TextEdit::singleline(&mut p.name));
                            ui.end_row();
                            for (l, v, hint) in [
                                ("Indicatif utilisé", &mut p.station_callsign, "F4XXX, F4XXX/P, EA/F4XXX"),
                                ("Opérateur", &mut p.operator, "votre indicatif personnel"),
                                ("Locator", &mut p.my_gridsquare, "JN18EU"),
                                ("Ville / QTH", &mut p.my_city, ""),
                                ("Pays", &mut p.my_country, "France"),
                                ("N° DXCC", &mut p.my_dxcc, "227 = France"),
                                ("Référence SOTA", &mut p.my_sota_ref, ""),
                                ("Référence POTA", &mut p.my_pota_ref, ""),
                                ("Poste", &mut p.my_rig, ""),
                                ("Antenne", &mut p.my_antenna, ""),
                                ("Puissance (W)", &mut p.tx_pwr, ""),
                            ] {
                                ui.label(l);
                                ui.add(egui::TextEdit::singleline(v).hint_text(hint));
                                ui.end_row();
                            }
                        });
                        ui.horizontal(|ui| {
                            let exists = sel.is_none() && self.profiles.iter().any(|x| x.name == p.name.trim());
                            if ui.add_enabled(!p.name.trim().is_empty() && !exists, egui::Button::new("Enregistrer")).clicked() {
                                p.name = p.name.trim().to_string();
                                p.station_callsign = p.station_callsign.trim().to_uppercase();
                                p.deleted = false;
                                self.db.save_profile(&mut p);
                                let name = p.name.clone();
                                self.local_changed();
                                sel = self.profiles.iter().position(|x| x.name == name);
                                if self.active_profile().is_none() {
                                    self.set_active_profile(&name);
                                }
                                self.toast(format!("Profil « {name} » enregistré"));
                            }
                            if ui.button("Utiliser ce profil").clicked() && sel.is_some() {
                                let name = p.name.clone();
                                self.set_active_profile(&name);
                                self.form.q.tx_pwr = p.tx_pwr.clone();
                            }
                            if sel.is_some() && self.profiles.len() > 1 && ui.button("Supprimer").clicked() {
                                p.deleted = true;
                                self.db.save_profile(&mut p);
                                self.local_changed();
                                if self.active_profile().is_none() {
                                    let n = self.profiles[0].name.clone();
                                    self.set_active_profile(&n);
                                }
                                sel = Some(0);
                                p = self.profiles[0].clone();
                            }
                            if exists {
                                ui.colored_label(Color32::from_rgb(230, 120, 0), "Ce nom existe déjà");
                            }
                        });
                    });
                });
            });
            if keep {
                self.profiles_win = Some((sel, p));
            }
        }

        if let Some(mut s) = self.settings_win.take() {
            let mut keep = true;
            egui::Window::new("Paramètres").collapsible(false).default_width(520.0).show(ctx, |ui| {
                egui::ScrollArea::vertical().max_height(560.0).show(ui, |ui| {
                    ui.heading("Ce PC");
                    egui::Grid::new("g0").num_columns(2).show(ui, |ui| {
                        ui.label("Nom de ce PC");
                        ui.text_edit_singleline(&mut s.device_name);
                        ui.end_row();
                    });
                    ui.separator();

                    ui.heading("Synchronisation sur le réseau local");
                    ui.checkbox(&mut s.sync_enabled, "Synchroniser automatiquement avec les autres PC du réseau");
                    egui::Grid::new("g1").num_columns(2).show(ui, |ui| {
                        ui.label("Clé de synchro");
                        ui.horizontal(|ui| {
                            ui.add(egui::TextEdit::singleline(&mut s.sync_key).password(true).desired_width(200.0));
                            if ui.button("Générer").clicked() {
                                s.sync_key = hex::encode(rand::random::<[u8; 12]>());
                            }
                            if ui.button("Copier").clicked() {
                                ui.ctx().copy_text(s.sync_key.clone());
                            }
                        });
                        ui.end_row();
                        ui.label("Port (UDP + TCP)");
                        ui.add(egui::DragValue::new(&mut s.sync_port).range(1024..=65535));
                        ui.end_row();
                        ui.label("Intervalle (s)");
                        ui.add(egui::DragValue::new(&mut s.sync_interval_s).range(10..=3600));
                        ui.end_row();
                    });
                    ui.label(RichText::new("Saisissez la même clé sur le portable et le fixe. Chaque nouveau QSO est transmis immédiatement à l'autre PC s'il est allumé.").weak());
                    ui.separator();

                    ui.heading("Sauvegarde Nextcloud");
                    ui.checkbox(&mut s.nc_enabled, "Sauvegarder automatiquement quand je suis au domicile");
                    egui::Grid::new("g2").num_columns(2).show(ui, |ui| {
                        ui.label("Adresse du serveur");
                        ui.add(egui::TextEdit::singleline(&mut s.nc_url).hint_text("https://cloud.mondomaine.fr"));
                        ui.end_row();
                        ui.label("Utilisateur");
                        ui.text_edit_singleline(&mut s.nc_user);
                        ui.end_row();
                        ui.label("Mot de passe d'application");
                        ui.add(egui::TextEdit::singleline(&mut s.nc_password).password(true));
                        ui.end_row();
                        ui.label("Dossier distant");
                        ui.text_edit_singleline(&mut s.nc_folder);
                        ui.end_row();
                        ui.label("Wi-Fi du domicile (SSID)");
                        ui.horizontal(|ui| {
                            ui.add(egui::TextEdit::singleline(&mut s.home_ssids).hint_text("Livebox-1234, Freebox-ABC").desired_width(200.0));
                            if ui.button("Wi-Fi actuel").clicked() {
                                match backup::current_ssid() {
                                    Some(ssid) => {
                                        if !s.home_ssids.split(',').any(|x| x.trim() == ssid) {
                                            if !s.home_ssids.trim().is_empty() {
                                                s.home_ssids.push_str(", ");
                                            }
                                            s.home_ssids.push_str(&ssid);
                                        }
                                    }
                                    None => self.toast = Some(("Aucun Wi-Fi détecté (connexion filaire ?)".into(), Instant::now())),
                                }
                            }
                        });
                        ui.end_row();
                        ui.label("Sauvegarde au plus toutes les (min)");
                        ui.add(egui::DragValue::new(&mut s.nc_interval_min).range(5..=1440));
                        ui.end_row();
                        ui.label("Nombre de sauvegardes gardées");
                        ui.add(egui::DragValue::new(&mut s.nc_keep).range(1..=500));
                        ui.end_row();
                    });
                    ui.label(RichText::new("Créez un mot de passe d'application dans Nextcloud : Paramètres personnels > Sécurité > Appareils et sessions. Sans SSID renseigné, le domicile est détecté dès que le serveur répond. Avec un PC fixe en filaire, seul le serveur est testé.").weak());
                    ui.separator();

                    ui.heading("Contrôle du poste (Hamlib rigctld)");
                    ui.checkbox(&mut s.rig_enabled, "Lire la fréquence et le mode du poste");
                    egui::Grid::new("g3").num_columns(2).show(ui, |ui| {
                        ui.label("Hôte");
                        ui.text_edit_singleline(&mut s.rig_host);
                        ui.end_row();
                        ui.label("Port");
                        ui.add(egui::DragValue::new(&mut s.rig_port));
                        ui.end_row();
                    });
                    ui.label(RichText::new("Lancez rigctld (fourni avec Hamlib), par exemple : rigctld -m 3073 -r /dev/ttyUSB0 (Linux) ou rigctld.exe -m 3073 -r COM3 (Windows).").weak());
                });
                ui.separator();
                ui.horizontal(|ui| {
                    if ui.button(RichText::new("Enregistrer").strong()).clicked() {
                        let old_port = self.shared.settings().sync_port;
                        s.save();
                        *self.shared.settings.write().unwrap() = s.clone();
                        self.shared.sync_now.store(true, Ordering::SeqCst);
                        if s.nc_enabled {
                            self.shared.backup_now.store(true, Ordering::SeqCst);
                        }
                        self.toast(if old_port != s.sync_port {
                            "Paramètres enregistrés. Redémarrez OndeLog pour appliquer le nouveau port."
                        } else {
                            "Paramètres enregistrés"
                        });
                        keep = false;
                    }
                    if ui.button("Annuler").clicked() {
                        keep = false;
                    }
                });
            });
            if keep {
                self.settings_win = Some(s);
            }
        }
    }
}

/// Importe un texte ADIF ; retourne (ajoutés, doublons ignorés)
fn import_text(db: &mut Db, existing: &[Qso], dev: &str, text: &str) -> rusqlite::Result<(usize, usize)> {
    let existing: std::collections::HashSet<(String, String, String, String)> = existing
        .iter()
        .map(|q| (q.call.clone(), q.start[..16.min(q.start.len())].to_string(), q.band.clone(), q.mode.clone()))
        .collect();
    let now = db::now_ms();
    let mut new = vec![];
    let mut dupes = 0;
    for rec in adif::parse(text) {
        let Some(mut q) = adif::record_to_qso(rec) else { continue };
        let k = (q.call.clone(), q.start[..16].to_string(), q.band.clone(), q.mode.clone());
        if q.uuid.is_empty() {
            if existing.contains(&k) {
                dupes += 1;
                continue;
            }
            q.uuid = uuid::Uuid::new_v4().to_string();
        }
        q.updated_at = now;
        q.updated_by = dev.to_string();
        new.push(q);
    }
    let n = db.merge_many(&new)?;
    Ok((n, dupes + new.len() - n))
}

fn qsl_combo(ui: &mut egui::Ui, q: &mut Qso, field: &str, date_field: &str, values: &[(&str, &str)]) {
    let cur = ex(q, field).to_string();
    let label = values.iter().find(|(v, _)| *v == cur).map(|(_, l)| *l).unwrap_or(cur.as_str()).to_string();
    let mut v = cur.clone();
    egui::ComboBox::from_id_salt(field).selected_text(label).width(74.0).show_ui(ui, |ui| {
        for (val, l) in values {
            ui.selectable_value(&mut v, val.to_string(), *l);
        }
    });
    if v != cur {
        set_ex(q, field, &v);
        if v == "Y" && !date_field.is_empty() && ex(q, date_field).is_empty() {
            set_ex(q, date_field, &today());
        }
    }
}

fn date_edit(ui: &mut egui::Ui, q: &mut Qso, field: &str) {
    let mut v = ex(q, field).to_string();
    if ui.add(egui::TextEdit::singleline(&mut v).hint_text("AAAAMMJJ").desired_width(72.0)).changed() {
        set_ex(q, field, v.trim());
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if self.shared.data_version.load(Ordering::SeqCst) != self.seen_version {
            self.reload();
        }
        self.menu(ctx);
        self.status_bar(ctx);
        self.entry_panel(ctx);
        self.log_table(ctx);
        self.windows(ctx);
        // horloge : un rafraîchissement par seconde suffit (pas de consommation CPU inutile)
        ctx.request_repaint_after(std::time::Duration::from_millis(1000));
    }
}

fn main() -> eframe::Result {
    let settings = Settings::load();
    // Import en ligne de commande : ondelog --import carnet.adi  (pratique pour reprendre un carnet existant)
    let args: Vec<String> = std::env::args().collect();
    if let Some(i) = args.iter().position(|a| a == "--import") {
        let path = args.get(i + 1).expect("usage : ondelog --import fichier.adi");
        let text = String::from_utf8_lossy(&std::fs::read(path).expect("fichier illisible")).to_string();
        let mut db = Db::open(&db::db_path()).expect("base");
        let existing = db.all_active();
        let (n, d) = import_text(&mut db, &existing, &settings.device_id, &text).expect("import");
        println!("{n} QSO importés, {d} doublons ignorés");
        return Ok(());
    }
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("OndeLog — carnet de trafic")
            .with_inner_size([1280.0, 760.0])
            .with_min_inner_size([900.0, 500.0]),
        ..Default::default()
    };
    eframe::run_native("OndeLog", options, Box::new(|cc| Ok(Box::new(App::new(cc, settings)))))
}

//! Fenêtre « Mémoires et scan » : canaux du poste (lecture, modification, écriture), CSV, et scan logiciel
//! des mémoires ou d'une plage de fréquences, avec arrêt sur signal.
use super::{theme, App};
use crate::cat::RigCmd;
use crate::mem::{self, Mem};
use eframe::egui::{self, RichText};
use egui_extras::{Column, TableBuilder};
use std::time::{Duration, Instant};

pub const STEPS: &[(&str, u64)] = &[
    ("12,5 kHz", 12_500),
    ("25 kHz", 25_000),
    ("6,25 kHz", 6_250),
    ("5 kHz", 5_000),
    ("1 kHz", 1_000),
    ("100 Hz", 100),
];
/// seuils d'arrêt du scan, en dB par rapport à S9
pub const THRESHOLDS: &[(&str, f32)] = &[
    ("S1", -48.0),
    ("S3", -36.0),
    ("S5", -24.0),
    ("S7", -12.0),
    ("S9", 0.0),
    ("S9+20", 20.0),
];

pub struct MemUi {
    pub open: bool,
    pub list: Vec<Mem>,
    pub sel: Option<usize>,
    pub group: u32,
    pub template: String,
    pub busy: bool,
    pub scan_src: usize,
    pub from: String,
    pub to: String,
    pub step: usize,
    pub thr: usize,
    pub listen: u32,
    pub scan: Option<Scan>,
}

impl Default for MemUi {
    fn default() -> Self {
        let list = mem::load();
        let template = list
            .iter()
            .find(|m| m.raw.len() > 20)
            .map(|m| m.raw.clone())
            .unwrap_or_default();
        MemUi {
            open: false,
            list,
            sel: None,
            group: 1,
            template,
            busy: false,
            scan_src: 0,
            from: "145.200".into(),
            to: "145.800".into(),
            step: 0,
            thr: 1,
            listen: 5,
            scan: None,
        }
    }
}

pub struct Scan {
    /// (Hz, mode Hamlib à imposer)
    pub list: Vec<(u64, Option<String>, String)>,
    pub idx: usize,
    /// prochaine décision
    pub next: Instant,
    /// en écoute sur un signal (fin de l'écoute si le signal disparaît)
    pub hold: Option<Instant>,
}

impl App {
    fn mem_save(&mut self) {
        mem::save(&self.mem.list);
    }

    /// Rappel d'une mémoire : en mode mémoire du poste si elle y est écrite (le poste affiche son nom),
    /// sinon fréquence et mode réglés sur le VFO
    pub(crate) fn mem_recall(&mut self, m: &Mem) {
        let s = self.shared.settings();
        let model = crate::cat::model(&s.cat_model);
        if s.rig_backend == "cat" && mem::rig_supported(model.proto) && !m.dirty {
            self.shared.rig_cmd(RigCmd::MemSelect { model: s.cat_model.clone(), group: self.mem.group, ch: m.ch });
        } else if s.rig_backend == "hamlib" && !m.dirty {
            self.shared.rig_cmd(RigCmd::MemSelect { model: s.cat_model.clone(), group: self.mem.group, ch: m.ch });
        } else {
            self.shared.rig_cmd(RigCmd::Freq(m.hz as f64 / 1e6));
            self.shared.rig_cmd(RigCmd::Mode(m.rig_mode().into()));
        }
    }

    fn scan_tick(&mut self, ctx: &egui::Context) {
        let Some(sc) = &mut self.mem.scan else { return };
        ctx.request_repaint_after(Duration::from_millis(100));
        let now = Instant::now();
        if now < sc.next || sc.list.is_empty() {
            return;
        }
        let thr = THRESHOLDS[self.mem.thr.min(THRESHOLDS.len() - 1)].1;
        let rig = self.shared.status.lock().unwrap().rig.clone();
        let sig = rig
            .as_ref()
            .and_then(|r| if r.tx { None } else { r.smeter })
            .unwrap_or(-60.0);
        // on vient de régler la fréquence : la mesure est valable
        if sig >= thr {
            sc.hold = Some(now + Duration::from_secs(self.mem.listen as u64));
            sc.next = now + Duration::from_millis(250);
            return;
        }
        if let Some(h) = sc.hold {
            if now < h {
                sc.next = now + Duration::from_millis(250);
                return;
            }
            sc.hold = None;
        }
        sc.idx = (sc.idx + 1) % sc.list.len();
        let (hz, mode, _) = sc.list[sc.idx].clone();
        self.shared.rig_cmd(RigCmd::Freq(hz as f64 / 1e6));
        if let Some(m) = mode {
            self.shared.rig_cmd(RigCmd::Mode(m));
        }
        // temps pour accorder puis lire le S-mètre
        sc.next = now + Duration::from_millis(450);
    }

    pub(crate) fn mem_window(&mut self, ctx: &egui::Context) {
        self.scan_tick(ctx);
        // résultats du poste
        {
            let mut st = self.shared.status.lock().unwrap();
            if let Some(v) = st.mem_read.take() {
                self.mem.busy = false;
                if !v.is_empty() {
                    // sauvegarde de ce qui était dans le poste avant toute modification
                    let dir = crate::settings::data_dir().join("sauvegardes");
                    let _ = std::fs::create_dir_all(&dir);
                    if let Ok(b) = mem::to_csv(&v) {
                        let _ = std::fs::write(
                            dir.join(format!(
                                "memoires-poste-{}.csv",
                                chrono::Local::now().format("%Y%m%d-%H%M%S")
                            )),
                            b,
                        );
                    }
                    if let Some(t) = v.iter().find(|m| m.raw.len() > 20) {
                        self.mem.template = t.raw.clone();
                    }
                    self.mem.list = v;
                    self.mem.sel = None;
                    mem::save(&self.mem.list);
                }
            }
            if let Some(r) = st.mem_written.take() {
                self.mem.busy = false;
                for (ch, ok) in r {
                    if ok {
                        if let Some(m) = self.mem.list.iter_mut().find(|m| m.ch == ch) {
                            m.dirty = false;
                        }
                    }
                }
                mem::save(&self.mem.list);
            }
        }
        if !self.mem.open {
            return;
        }
        let s = self.shared.settings();
        let model = crate::cat::model(&s.cat_model);
        let on_rig = s.rig_backend == "cat" && mem::rig_supported(model.proto);
        let rig_on = self.shared.status.lock().unwrap().rig.is_some();
        let msg = self.shared.status.lock().unwrap().mem_msg.clone();
        let mut open = true;
        let mut recall: Option<Mem> = None;
        let mut changed = false;
        egui::Window::new(crate::i18n::tr("💾 Mémoires et scan")).open(&mut open).default_size([760.0, 620.0]).resizable(true).default_rect(crate::theme::full_rect()).show(ctx, |ui| {
            ui.set_min_height(crate::theme::full_rect().height() - 70.0);
            ui.set_min_width(700.0);
            // le tableau prend la hauteur de la fenêtre, moins les boutons et le scan dessous
            let h = (ui.available_height() - 300.0).max(260.0);
            let n = self.mem.list.len();
            let full_w = ui.available_width();
            ui.allocate_ui(egui::vec2(full_w, h + 26.0), |ui| {
            ui.set_min_height(h + 26.0);
            TableBuilder::new(ui)
                .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
                .striped(true)
                .max_scroll_height(h)
                .min_scrolled_height(h)
                .sense(egui::Sense::click())
                .column(Column::exact(52.0))
                .column(Column::initial(130.0))
                .column(Column::initial(120.0))
                .column(Column::initial(92.0))
                .column(Column::initial(110.0))
                .column(Column::remainder().at_least(170.0).clip(true))
                .header(22.0, |mut hd| {
                    for t in ["Canal", "Nom", "Fréquence", "Mode", "Relais", "Tonalité"] {
                        hd.col(|ui| {
                            ui.label(RichText::new(crate::i18n::tr(t)).strong());
                        });
                    }
                })
                .body(|body| {
                    body.rows(24.0, n, |mut row| {
                        let i = row.index();
                        row.set_selected(self.mem.sel == Some(i));
                        let m = &mut self.mem.list[i];
                        let before = m.clone();
                        row.col(|ui| {
                            let r = ui.add(egui::Label::new(RichText::new(crate::i18n::tr(format!("▶ {:>3}", m.ch))).monospace().color(if m.dirty { theme::AMBER() } else { theme::TEXT() })).sense(egui::Sense::click()).selectable(false));
                            if r.clicked() {
                                self.mem.sel = Some(i);
                                recall = Some(m.clone());
                            }
                            r.on_hover_text(crate::i18n::tr("Clic : rappeler la mémoire sur le poste"));
                        });
                        row.col(|ui| {
                            ui.add(egui::TextEdit::singleline(&mut m.name).desired_width(f32::INFINITY));
                        });
                        row.col(|ui| {
                            let mut f = mem::fmt_hz(m.hz);
                            let r = ui.add(egui::TextEdit::singleline(&mut f).font(egui::TextStyle::Monospace).desired_width(f32::INFINITY));
                            if r.lost_focus() {
                                if let Some(hz) = mem::parse_hz(&f) {
                                    if hz != m.hz {
                                        m.hz = hz;
                                        if m.offset == 0 {
                                            m.offset = mem::repeater_offset(hz);
                                        }
                                    }
                                }
                            } else if r.changed() {
                                // on garde la saisie en cours : appliquée à la sortie du champ
                                if let Some(hz) = mem::parse_hz(&f) {
                                    m.hz = hz;
                                }
                            }
                        });
                        row.col(|ui| {
                            egui::ComboBox::from_id_salt(("mm", i)).width(80.0).selected_text(crate::i18n::tr(&m.mode)).show_ui(ui, |ui| {
                                for md in mem::MODES {
                                    ui.selectable_value(&mut m.mode, md.to_string(), crate::i18n::tr(*md));
                                }
                            });
                        });
                        row.col(|ui| {
                            let label = match m.shift.as_str() {
                                "+" => format!("+{} kHz", m.offset / 1000),
                                "-" => format!("−{} kHz", m.offset / 1000),
                                _ => "simplex".into(),
                            };
                            egui::ComboBox::from_id_salt(("ms", i)).width(100.0).selected_text(crate::i18n::tr(label)).show_ui(ui, |ui| {
                                ui.selectable_value(&mut m.shift, String::new(), crate::i18n::tr("simplex"));
                                ui.selectable_value(&mut m.shift, "-".into(), crate::i18n::tr("− (décalage négatif)"));
                                ui.selectable_value(&mut m.shift, "+".into(), crate::i18n::tr("+ (décalage positif)"));
                                ui.separator();
                                let mut k = (m.offset / 1000) as u32;
                                ui.horizontal(|ui| {
                                    ui.label(crate::i18n::tr("Décalage"));
                                    if ui.add(egui::DragValue::new(&mut k).range(0..=10_000).suffix(" kHz")).changed() {
                                        m.offset = k as u64 * 1000;
                                    }
                                });
                            });
                        });
                        row.col(|ui| {
                            egui::ComboBox::from_id_salt(("mt", i)).width(70.0).selected_text(crate::i18n::tr(if m.tone_mode.is_empty() { "aucune" } else { &m.tone_mode })).show_ui(ui, |ui| {
                                ui.selectable_value(&mut m.tone_mode, String::new(), crate::i18n::tr("aucune"));
                                ui.selectable_value(&mut m.tone_mode, "Tone".into(), crate::i18n::tr("Tone (émission)"));
                                ui.selectable_value(&mut m.tone_mode, "TSQ".into(), crate::i18n::tr("TSQ (émission et réception)"));
                                ui.selectable_value(&mut m.tone_mode, "DCS".into(), crate::i18n::tr("DCS"));
                            });
                            if m.tone_mode == "Tone" || m.tone_mode == "TSQ" {
                                egui::ComboBox::from_id_salt(("mf", i)).width(60.0).selected_text(crate::i18n::tr(format!("{:.1}", m.tone))).show_ui(ui, |ui| {
                                    for t in mem::CTCSS {
                                        ui.selectable_value(&mut m.tone, *t, crate::i18n::tr(format!("{t:.1} Hz")));
                                    }
                                });
                            }
                        });
                        if *m != before {
                            m.dirty = true;
                            changed = true;
                        }
                        if row.response().clicked() {
                            self.mem.sel = Some(i);
                            recall = Some(m.clone());
                        }
                    });
                });
            if n == 0 {
                ui.label(RichText::new(crate::i18n::tr("Aucun canal. « Lire les mémoires du poste », « Importer CSV » ou « Ajouter un canal ». Clic sur le numéro ou la ligne : rappeler la mémoire sur le poste.")).color(theme::MUTED()));
            }
            });
            ui.add_space(4.0);
            let w = (ui.available_width() - 16.0) / 3.0;
            let tip = if !on_rig {
                "Lecture et écriture dans le poste : Icom et Yaesu récents en CAT natif. Pour les autres postes, la liste reste sur le PC : double-clic pour rappeler un canal."
            } else if !rig_on {
                "Le poste n'est pas connecté"
            } else {
                ""
            };
            ui.horizontal(|ui| {
                let can = on_rig && rig_on && !self.mem.busy;
                if ui.add_enabled(can, egui::Button::new(crate::i18n::tr("Lire les mémoires du poste")).min_size(egui::vec2(w, 26.0))).on_disabled_hover_text(crate::i18n::tr(tip)).clicked() {
                    self.mem.busy = true;
                    self.shared.status(|st| st.mem_msg = "Lecture des mémoires…".into());
                    self.shared.rig_cmd(RigCmd::MemRead { group: self.mem.group });
                }
                let dirty: Vec<Mem> = self.mem.list.iter().filter(|m| m.dirty).cloned().collect();
                if ui
                    .add_enabled(can && !dirty.is_empty(), egui::Button::new(crate::i18n::tr(format!("Écrire dans le poste ({})", dirty.len()))).min_size(egui::vec2(w, 26.0)))
                    .on_hover_text(crate::i18n::tr("Écrit les canaux modifiés (en orange), puis les relit pour vérifier. Les mémoires du poste sont sauvegardées en CSV à chaque lecture."))
                    .clicked()
                {
                    self.mem.busy = true;
                    self.shared.status(|st| st.mem_msg = "Écriture des mémoires…".into());
                    self.shared.rig_cmd(RigCmd::MemWrite { group: self.mem.group, mems: dirty, template: self.mem.template.clone() });
                }
                if ui.add(egui::Button::new(crate::i18n::tr("Ajouter un canal")).min_size(egui::vec2(w, 26.0))).clicked() {
                    let ch = self.mem.list.iter().map(|m| m.ch).max().unwrap_or(0) + 1;
                    let (hz, mode) = self
                        .shared
                        .status
                        .lock()
                        .unwrap()
                        .rig
                        .as_ref()
                        .map(|r| ((r.freq * 1e6).round() as u64, r.mode.clone()))
                        .unwrap_or((145_500_000, "FM".into()));
                    let mode = match mode.as_str() {
                        "PKTUSB" => "DATA-U",
                        "PKTLSB" => "DATA-L",
                        "PKTFM" => "DATA-FM",
                        "CWR" => "CW-R",
                        "RTTY" => "RTTY-L",
                        "RTTYR" => "RTTY-U",
                        m if mem::MODES.contains(&m) => m,
                        _ => "USB",
                    };
                    self.mem.list.push(Mem { ch, hz, mode: mode.into(), offset: mem::repeater_offset(hz), tone: 88.5, dirty: true, ..Default::default() });
                    self.mem.sel = Some(self.mem.list.len() - 1);
                    changed = true;
                }
            });
            ui.horizontal(|ui| {
                if ui.add(egui::Button::new(crate::i18n::tr("Importer CSV…")).min_size(egui::vec2(w, 26.0))).clicked() {
                    if let Some(p) = rfd::FileDialog::new().add_filter("CSV", &["csv", "CSV", "txt"]).pick_file() {
                        match std::fs::read(&p).map_err(|e| e.to_string()).and_then(|b| mem::from_csv(&b)) {
                            Ok(v) => {
                                let n = v.len();
                                for m in v {
                                    if let Some(x) = self.mem.list.iter_mut().find(|x| x.ch == m.ch) {
                                        let raw = std::mem::take(&mut x.raw);
                                        *x = Mem { raw, ..m };
                                    } else {
                                        self.mem.list.push(m);
                                    }
                                }
                                self.mem.list.sort_by_key(|m| m.ch);
                                changed = true;
                                self.toast(format!("{n} canaux importés (en orange : à écrire dans le poste)"));
                            }
                            Err(e) => self.toast(format!("Import CSV : {e}")),
                        }
                    }
                }
                if ui.add(egui::Button::new(crate::i18n::tr("Exporter CSV…")).min_size(egui::vec2(w, 26.0))).clicked() {
                    if let Some(p) = rfd::FileDialog::new().set_file_name("memoires.csv").add_filter("CSV", &["csv"]).save_file() {
                        match mem::to_csv(&self.mem.list).and_then(|b| std::fs::write(&p, b).map_err(|e| e.to_string())) {
                            Ok(()) => self.toast(format!("Exporté : {}", p.display())),
                            Err(e) => self.toast(format!("Export CSV : {e}")),
                        }
                    }
                }
                if ui.add_enabled(self.mem.sel.is_some(), egui::Button::new(crate::i18n::tr("Retirer le canal de la liste")).min_size(egui::vec2(w, 26.0))).on_hover_text(crate::i18n::tr("Le retire de la liste du PC ; le poste n'est pas modifié")).clicked() {
                    if let Some(i) = self.mem.sel.take() {
                        if i < self.mem.list.len() {
                            self.mem.list.remove(i);
                            changed = true;
                        }
                    }
                }
            });
            ui.horizontal(|ui| {
                ui.label(RichText::new(crate::i18n::tr(format!("{} canaux", self.mem.list.len()))).small().color(theme::MUTED()));
                if matches!(s.cat_model.as_str(), "ic705" | "ic905" | "ic9700") {
                    ui.label(crate::i18n::tr(if s.cat_model == "ic9700" { "Bande (1 = 144, 2 = 430, 3 = 1200)" } else { "Groupe" }));
                    ui.add(egui::DragValue::new(&mut self.mem.group).range(if s.cat_model == "ic9700" { 1..=3 } else { 0..=99 }));
                }
                if !msg.is_empty() {
                    ui.label(RichText::new(crate::i18n::tr(&msg)).small().color(if self.mem.busy { theme::AMBER() } else { theme::MUTED() }));
                }
            });
            ui.separator();
            ui.label(RichText::new(crate::i18n::tr("Scan")).strong().color(theme::ORANGE()));
            egui::Grid::new("scan").num_columns(4).spacing([8.0, 6.0]).show(ui, |ui| {
                ui.label(crate::i18n::tr("Source"));
                egui::ComboBox::from_id_salt("ssrc").width(220.0).selected_text(crate::i18n::tr(if self.mem.scan_src == 0 { "Mémoires du tableau" } else { "Plage de fréquences" })).show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.mem.scan_src, 0, crate::i18n::tr("Mémoires du tableau"));
                    ui.selectable_value(&mut self.mem.scan_src, 1, crate::i18n::tr("Plage de fréquences"));
                });
                ui.label(crate::i18n::tr("Seuil"));
                egui::ComboBox::from_id_salt("sthr").width(80.0).selected_text(crate::i18n::tr(THRESHOLDS[self.mem.thr].0)).show_ui(ui, |ui| {
                    for (i, (t, _)) in THRESHOLDS.iter().enumerate() {
                        ui.selectable_value(&mut self.mem.thr, i, crate::i18n::tr(*t));
                    }
                });
                ui.end_row();
                ui.add_enabled(self.mem.scan_src == 1, egui::Label::new(crate::i18n::tr("De (MHz)")));
                ui.add_enabled(self.mem.scan_src == 1, egui::TextEdit::singleline(&mut self.mem.from).desired_width(120.0));
                ui.label(crate::i18n::tr("Écoute"));
                ui.add(egui::DragValue::new(&mut self.mem.listen).range(1..=60).suffix(" s"));
                ui.end_row();
                ui.add_enabled(self.mem.scan_src == 1, egui::Label::new(crate::i18n::tr("À (MHz)")));
                ui.add_enabled(self.mem.scan_src == 1, egui::TextEdit::singleline(&mut self.mem.to).desired_width(120.0));
                ui.add_enabled(self.mem.scan_src == 1, egui::Label::new(crate::i18n::tr("Pas")));
                ui.add_enabled_ui(self.mem.scan_src == 1, |ui| {
                    egui::ComboBox::from_id_salt("sstep").width(90.0).selected_text(crate::i18n::tr(STEPS[self.mem.step].0)).show_ui(ui, |ui| {
                        for (i, (t, _)) in STEPS.iter().enumerate() {
                            ui.selectable_value(&mut self.mem.step, i, crate::i18n::tr(*t));
                        }
                    });
                });
                ui.end_row();
            });
            ui.horizontal(|ui| {
                if let Some(sc) = &self.mem.scan {
                    let cur = sc.list.get(sc.idx).cloned();
                    let holding = sc.hold.is_some();
                    if ui.add(theme::primary("Arrêter le scan")).clicked() {
                        self.mem.scan = None;
                    }
                    if let Some((hz, _, name)) = cur {
                        let state = if holding { "arrêt sur signal" } else { "recherche" };
                        ui.label(RichText::new(crate::i18n::tr(format!("{}  {name}  · {state}", mem::fmt_hz(hz)))).monospace().color(if holding { theme::GREEN() } else { theme::CYAN() }));
                    }
                } else if ui.add_enabled(rig_on, egui::Button::new(crate::i18n::tr("Démarrer le scan"))).on_disabled_hover_text(crate::i18n::tr("Le poste n'est pas connecté")).on_hover_text(crate::i18n::tr("Le scan s'arrête sur un signal au-dessus du seuil, l'écoute tant qu'il est là, puis repart après la durée d'écoute")).clicked() {
                    let list: Vec<(u64, Option<String>, String)> = if self.mem.scan_src == 0 {
                        self.mem.list.iter().map(|m| (m.hz, Some(m.rig_mode().to_string()), format!("{} {}", m.ch, m.name))).collect()
                    } else {
                        match (mem::parse_hz(&self.mem.from), mem::parse_hz(&self.mem.to)) {
                            (Some(a), Some(b)) if b > a => {
                                let st = STEPS[self.mem.step].1;
                                let n = ((b - a) / st + 1).min(20_000);
                                (0..n).map(|k| (a + k * st, None, String::new())).collect()
                            }
                            _ => vec![],
                        }
                    };
                    if list.is_empty() {
                        self.toast("Scan : aucune fréquence (tableau vide ou plage incorrecte)");
                    } else {
                        self.mem.scan = Some(Scan { idx: list.len() - 1, list, next: Instant::now(), hold: None });
                    }
                }
            });
        });
        if let Some(m) = recall {
            self.mem.scan = None;
            self.mem_recall(&m);
            self.toast(format!("Mémoire {} {} rappelée", m.ch, m.name));
        }
        if changed {
            self.mem_save();
        }
        if !open {
            self.mem.open = false;
            self.mem.scan = None;
        }
    }
}

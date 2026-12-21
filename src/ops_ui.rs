//! Interface des opérations (activations POTA, SOTA…) : barre d'outils, liste latérale, bandeau,
//! fiche d'opération, données hors ligne et champ « Réf. P2P ».
use super::{ex, App};
use crate::db::Operation;
use crate::{contest, refs, theme};
use eframe::egui::{self, Color32, RichText};

impl App {
    /// Menu « Opération » (activations)
    pub(crate) fn op_menu(&mut self, ui: &mut egui::Ui) {
        ui.menu_button(crate::i18n::tr("Opération"), |ui| {
            let cur = self.active_op().cloned();
            if ui.button(crate::i18n::tr("📣 Auto-spot (POTA, SOTA, WWFF)…")).clicked() {
                ui.close_menu();
                self.autospot.open = true;
            }
            ui.menu_button(crate::i18n::tr("Choisir l'opération active"), |ui| {
                let active = cur.as_ref().map(|o| o.uuid.clone()).unwrap_or_default();
                if ui
                    .radio(
                        active.is_empty(),
                        crate::i18n::tr(format!("Trafic courant (sans opération) · {} QSO", self.qsos.len())),
                    )
                    .clicked()
                {
                    ui.close_menu();
                    self.set_active_op("");
                }
                let ops = self.ops.clone();
                if !ops.is_empty() {
                    ui.separator();
                }
                for o in &ops {
                    let n = self.op_count(&o.uuid);
                    let thr = refs::program(&o.program).map(|p| p.threshold).unwrap_or(0) as usize;
                    let title = if o.title.is_empty() {
                        o.refs.clone()
                    } else {
                        o.title.clone()
                    };
                    let mut label = format!("{} · {title} · {n} QSO", fr_date(&o.date));
                    if thr > 0 {
                        label.push_str(&format!(" ({n}/{thr})"));
                    }
                    if ui.radio(o.uuid == active, crate::i18n::tr(label)).clicked() {
                        ui.close_menu();
                        self.set_active_op(&o.uuid);
                    }
                }
            });
            let busy = self.fill.progress.lock().unwrap().is_some();
            let what = if cur.is_some() { "de l'opération" } else { "de la sélection ou de la vue" };
            if ui
                .add_enabled(!busy, egui::Button::new(crate::i18n::tr(format!("Compléter les QSO {what} (recherche d'indicatif)"))))
                .on_hover_text(crate::i18n::tr("Après une activation sans internet : remplit nom, QTH et locator des QSO qui n'en ont pas, par QRZ.com, HamQTH ou QRZCQ"))
                .clicked()
            {
                ui.close_menu();
                self.fill_start();
            }
            if ui
                .button(crate::i18n::tr("Données hors ligne (POTA, SOTA, WWFF…)…"))
                .clicked()
            {
                ui.close_menu();
                self.offline_win = true;
            }
            if ui
                .add_enabled(
                    cur.is_some(),
                    egui::Button::new(crate::i18n::tr("Dupliquer l'opération en cours…")),
                )
                .clicked()
            {
                ui.close_menu();
                self.new_operation(cur.clone());
            }
            if ui
                .add_enabled(
                    cur.is_some(),
                    egui::Button::new(crate::i18n::tr("Exporter l'opération (ADIF)…")),
                )
                .clicked()
            {
                ui.close_menu();
                if let Some(o) = &cur {
                    let list: Vec<_> = self
                        .qsos
                        .iter()
                        .filter(|q| ex(q, "APP_ONDELOG_OP") == o.uuid)
                        .cloned()
                        .collect();
                    let name = format!(
                        "{}-{}.adi",
                        o.refs.replace([',', '/', ' '], "_"),
                        o.date.replace('-', "")
                    );
                    self.export_adif(list, &name);
                }
            }
            if ui
                .add_enabled(
                    cur.as_ref().map(contest::is_contest).unwrap_or(false),
                    egui::Button::new(crate::i18n::tr("Exporter le concours (Cabrillo)…")),
                )
                .on_disabled_hover_text(crate::i18n::tr("L'opération active doit être un concours"))
                .clicked()
            {
                ui.close_menu();
                if let Some(o) = &cur {
                    self.export_cabrillo(o);
                }
            }
            let prog = cur.as_ref().map(|o| o.program.clone()).filter(|p| crate::progexport::PROGRAMS.contains(&p.as_str()));
            if ui
                .add_enabled(prog.is_some(), egui::Button::new(crate::i18n::tr(format!("Exporter pour {} (fichiers à envoyer)…", prog.clone().unwrap_or_else(|| "POTA / WWFF / SOTA".into())))))
                .on_hover_text(crate::i18n::tr("POTA : un fichier ADIF par parc et par jour UTC (CALL@PARC-AAAAMMJJ.adi) ; WWFF : un fichier ADIF par référence ; SOTA : fichier CSV V2 de la base SOTA"))
                .on_disabled_hover_text(crate::i18n::tr("L'opération active doit être une activation POTA, WWFF ou SOTA"))
                .clicked()
            {
                ui.close_menu();
                if let Some(o) = &cur {
                    self.export_program(o);
                }
            }
            if ui.button(crate::i18n::tr("📋 Fiche de préparation (matériel, carte, créneaux)…")).clicked() {
                ui.close_menu();
                self.prep.open = true;
            }
            if ui
                .add_enabled(
                    cur.is_some(),
                    egui::Button::new(crate::i18n::tr("Modifier l'opération en cours…")),
                )
                .clicked()
            {
                ui.close_menu();
                self.op_win = cur.clone();
            }
            if ui.button(crate::i18n::tr("Nouvelle opération…")).clicked() {
                ui.close_menu();
                self.new_operation(None);
            }
            if cur.is_some()
                && ui
                    .button(crate::i18n::tr("Revenir au trafic courant (sans opération)"))
                    .clicked()
            {
                ui.close_menu();
                self.set_active_op("");
            }
            if ui
                .add_enabled(
                    cur.is_some(),
                    egui::Button::new(crate::i18n::tr("Supprimer l'opération en cours…")),
                )
                .clicked()
            {
                ui.close_menu();
                self.confirm_delete_op = cur.as_ref().map(|o| o.uuid.clone());
            }
        });
    }

    /// Lance la recherche groupée sur les QSO de l'opération active (sinon la sélection ou la vue)
    pub(crate) fn fill_start(&mut self) {
        let list: Vec<crate::db::Qso> = match self.active_op() {
            Some(o) => {
                let id = o.uuid.clone();
                self.qsos.iter().filter(|q| !q.deleted && ex(q, "APP_ONDELOG_OP") == id).cloned().collect()
            }
            None => self.targets(),
        };
        let todo: Vec<_> = list
            .into_iter()
            .filter(|q| {
                q.name.trim().is_empty()
                    || q.qth.trim().is_empty()
                    || q.gridsquare.trim().is_empty()
                    || (ex(q, "STATE").is_empty()
                        && crate::awards::qso_dxcc(q).map(|d| crate::awards::is_us(d) || crate::awards::is_fr(d)).unwrap_or(false))
            })
            .collect();
        if todo.is_empty() {
            return self.toast("Tous ces QSO ont déjà nom, QTH, locator et État / département");
        }
        let mut calls: Vec<String> = todo.iter().map(|q| q.call.trim().to_uppercase()).collect();
        calls.sort();
        calls.dedup();
        let n = calls.len();
        self.fill.start(
            self.shared.settings(),
            todo.iter().map(|q| q.uuid.clone()).collect(),
            calls,
            self.shared.ctx.clone(),
        );
        self.toast(format!("Recherche de {n} indicatifs…"));
    }

    /// Applique les résultats de la recherche groupée (champs vides seulement)
    pub(crate) fn fill_poll(&mut self) {
        let Some((uuids, found, errors)) = self.fill.result.lock().unwrap().take() else {
            return;
        };
        let set: std::collections::HashSet<String> = uuids.into_iter().collect();
        let dev = self.device_id();
        let mut n = 0;
        let _ = self.db.conn.execute_batch("BEGIN");
        let list: Vec<crate::db::Qso> = self.qsos.iter().filter(|q| set.contains(&q.uuid)).cloned().collect();
        for mut q in list {
            let Some(i) = found.get(&q.call.trim().to_uppercase()) else { continue };
            let before = (q.name.clone(), q.qth.clone(), q.gridsquare.clone(), q.extra.clone());
            if q.name.trim().is_empty() {
                q.name = i.full_name();
            }
            if q.qth.trim().is_empty() {
                q.qth = i.qth.clone();
            }
            if q.gridsquare.trim().is_empty() {
                q.gridsquare = i.grid.clone();
            }
            if ex(&q, "STATE").is_empty() {
                if let Some(sub) = crate::awards::qso_dxcc(&q).and_then(|d| crate::awards::subdivision(d, &i.state, &i.zip)) {
                    q.extra.insert("STATE".into(), sub);
                }
            }
            if ex(&q, "IOTA").is_empty() {
                if let Some(io) = crate::awards::norm_iota(&i.iota) {
                    q.extra.insert("IOTA".into(), io);
                }
            }
            if (q.name.clone(), q.qth.clone(), q.gridsquare.clone(), q.extra.clone()) != before {
                let _ = self.db.save_local(&mut q, &dev);
                n += 1;
            }
        }
        let _ = self.db.conn.execute_batch("COMMIT");
        if n > 0 {
            self.local_changed();
        }
        let mut t = format!("Recherche terminée : {n} QSO complétés");
        if errors > 0 {
            t.push_str(&format!(", {errors} indicatifs introuvables ou sans réponse (internet ?)"));
        }
        self.toast(t);
    }

    /// Fichier Cabrillo du concours, à envoyer au comité du concours
    pub(crate) fn export_cabrillo(&mut self, o: &Operation) {
        let n = contest::op_qsos(&self.qsos, &o.uuid).count();
        if n == 0 {
            return self.toast("Aucun QSO dans ce concours");
        }
        // indicatif et locator : ceux de l'opération, sinon les plus fréquents dans ses QSO, sinon le profil
        let most = |f: &dyn Fn(&crate::db::Qso) -> String| {
            let mut m: std::collections::BTreeMap<String, usize> = Default::default();
            for q in contest::op_qsos(&self.qsos, &o.uuid) {
                let v = f(q);
                if !v.is_empty() {
                    *m.entry(v).or_default() += 1;
                }
            }
            m.into_iter().max_by_key(|x| x.1).map(|x| x.0).unwrap_or_default()
        };
        let prof = self.active_profile().cloned().unwrap_or_default();
        let pick = |a: &str, b: String, c: &str| {
            if !a.trim().is_empty() {
                a.trim().to_uppercase()
            } else if !b.is_empty() {
                b
            } else {
                c.trim().to_uppercase()
            }
        };
        let call = pick(&o.station_callsign, most(&|q| q.station_callsign.trim().to_uppercase()), &prof.station_callsign);
        let grid = pick(&o.my_gridsquare, most(&|q| q.my_gridsquare.trim().to_uppercase()), &prof.my_gridsquare);
        let text = contest::cabrillo(o, &o.contest, &self.qsos, &call, &grid, crate::updater::VERSION);
        let name = format!("{}.log", call.replace('/', "_"));
        let Some(path) = rfd::FileDialog::new()
            .add_filter("Cabrillo", &["log", "cbr"])
            .set_file_name(&name)
            .save_file()
        else {
            return;
        };
        match std::fs::write(&path, text) {
            Ok(_) => self.toast(format!("Cabrillo : {n} QSO exportés vers {}", path.display())),
            Err(e) => self.toast(format!("Erreur d'export : {e}")),
        }
    }

    pub(crate) fn new_operation(&mut self, from: Option<Operation>) {
        let prof = self.active_profile().cloned().unwrap_or_default();
        let mut o = from.unwrap_or_else(|| Operation {
            program: "POTA".into(),
            station_callsign: prof.station_callsign.clone(),
            operator: prof.operator.clone(),
            my_gridsquare: prof.my_gridsquare.clone(),
            tx_pwr: prof.tx_pwr.clone(),
            ..Default::default()
        });
        o.uuid.clear();
        o.updated_at = 0;
        o.date = chrono::Utc::now().format("%Y-%m-%d").to_string();
        self.op_win = Some(o);
    }

    /// Liste latérale des opérations
    #[allow(dead_code)]
    pub(crate) fn ops_panel(&mut self, ctx: &egui::Context) {
        let active = self.shared.settings().active_op;
        let mut choose: Option<String> = None;
        let mut edit: Option<Operation> = None;
        egui::SidePanel::left("ops")
            .resizable(true)
            .default_width(250.0)
            .min_width(190.0)
            .show(ctx, |ui| {
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new(crate::i18n::tr("👥 Opérations")).strong().size(16.0));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .small_button("+")
                            .on_hover_text(crate::i18n::tr("Nouvelle opération"))
                            .clicked()
                        {
                            self.new_operation(None);
                        }
                    });
                });
                ui.separator();
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let item = |ui: &mut egui::Ui,
                                    sel: bool,
                                    title: &str,
                                    sub: &str,
                                    badge: Option<(String, Color32)>|
                         -> egui::Response {
                            let w = ui.available_width();
                            let (rect, resp) =
                                ui.allocate_exact_size(egui::vec2(w, 46.0), egui::Sense::click());
                            let p = ui.painter();
                            if sel {
                                p.rect(
                                    rect,
                                    6.0,
                                    theme::tint(Color32::from_rgb(26, 115, 207)),
                                    egui::Stroke::new(1.0_f32, theme::tint(Color32::from_rgb(79, 182, 255))),
                                    egui::StrokeKind::Inside,
                                );
                            } else if resp.hovered() {
                                p.rect_filled(rect, 6.0, if theme::graphite() { theme::tint(Color32::from_rgb(52, 58, 66)) } else { theme::tint(Color32::from_rgb(15, 52, 98)) });
                            }
                            p.text(
                                rect.left_center() + egui::vec2(8.0, 0.0),
                                egui::Align2::LEFT_CENTER,
                                "📅",
                                egui::FontId::proportional(20.0),
                                theme::tint(Color32::from_rgb(120, 190, 255)),
                            );
                            let x = rect.left() + 36.0;
                            let clip = rect.shrink2(egui::vec2(2.0, 0.0));
                            let pc = ui.painter_at(clip);
                            pc.text(
                                egui::pos2(x, rect.top() + 6.0),
                                egui::Align2::LEFT_TOP,
                                title,
                                egui::FontId::proportional(14.0),
                                theme::tint(Color32::WHITE),
                            );
                            pc.text(
                                egui::pos2(x, rect.bottom() - 6.0),
                                egui::Align2::LEFT_BOTTOM,
                                sub,
                                egui::FontId::proportional(11.0),
                                theme::tint(Color32::from_rgb(207, 228, 251)),
                            );
                            if let Some((b, c)) = badge {
                                pc.text(
                                    rect.right_bottom() - egui::vec2(8.0, 6.0),
                                    egui::Align2::RIGHT_BOTTOM,
                                    b,
                                    egui::FontId::proportional(11.0),
                                    c,
                                );
                            }
                            resp
                        };
                        let n_all = self.qsos.len();
                        if item(
                            ui,
                            active.is_empty(),
                            "Trafic courant",
                            &format!("sans opération · {n_all} QSO au carnet"),
                            None,
                        )
                        .clicked()
                        {
                            choose = Some(String::new());
                        }
                        for o in &self.ops {
                            let n = self.op_count(&o.uuid);
                            let thr = refs::program(&o.program).map(|p| p.threshold).unwrap_or(0)
                                as usize;
                            let badge = (thr > 0).then(|| {
                                (
                                    format!("{n}/{thr}"),
                                    if n >= thr { theme::GREEN() } else { theme::AMBER() },
                                )
                            });
                            let date = fr_date(&o.date);
                            let sub = format!(
                                "{date} · {n} QSO · {}",
                                if o.refs.is_empty() {
                                    &o.program
                                } else {
                                    &o.refs
                                }
                            );
                            let title = if o.title.is_empty() {
                                o.refs.clone()
                            } else {
                                o.title.clone()
                            };
                            let r = item(ui, o.uuid == active, &title, &sub, badge);
                            if r.clicked() {
                                choose = Some(o.uuid.clone());
                            }
                            if r.double_clicked() {
                                edit = Some(o.clone());
                            }
                            r.context_menu(|ui| {
                                if ui.button(crate::i18n::tr("Modifier…")).clicked() {
                                    edit = Some(o.clone());
                                    ui.close_menu();
                                }
                                if ui.button(crate::i18n::tr("Supprimer…")).clicked() {
                                    self.confirm_delete_op = Some(o.uuid.clone());
                                    ui.close_menu();
                                }
                            });
                        }
                    });
            });
        if let Some(id) = choose {
            self.set_active_op(&id);
        }
        if let Some(o) = edit {
            self.op_win = Some(o);
        }
    }

    /// Bandeau de l'opération en cours
    pub(crate) fn op_header(&mut self, ctx: &egui::Context) {
        let Some(o) = self.active_op().cloned() else {
            return;
        };
        let n = self.op_count(&o.uuid);
        let thr = refs::program(&o.program).map(|p| p.threshold).unwrap_or(0) as usize;
        let rig = self.shared.status.lock().unwrap().rig.clone();
        let frame = egui::Frame::default()
            .fill(theme::BG())
            .inner_margin(egui::Margin {
                left: 8,
                right: 8,
                top: 6,
                bottom: 0,
            });
        egui::TopBottomPanel::top("ophead")
            .frame(frame)
            .show(ctx, |ui| {
                egui::Frame::default()
                    .fill(if theme::graphite() { theme::CARD() } else { theme::tint(Color32::from_rgb(12, 42, 82)) })
                    .stroke(egui::Stroke::new(1.0_f32, theme::BORDER()))
                    .corner_radius(8)
                    .inner_margin(egui::Margin::symmetric(10, 6))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("📅")
                                    .size(26.0)
                                    .color(theme::tint(Color32::from_rgb(120, 190, 255))),
                            );
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 0.0;
                                let title = if o.title.is_empty() {
                                    o.refs.clone()
                                } else {
                                    o.title.clone()
                                };
                                ui.label(
                                    RichText::new(crate::i18n::tr(format!(
                                        "{title} — {}",
                                        o.station_callsign.to_uppercase()
                                    )))
                                    .size(19.0)
                                    .strong()
                                    .color(theme::tint(Color32::WHITE)),
                                );
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 4.0;
                                    ui.label(RichText::new(crate::i18n::tr(format!("{n} QSO ·"))).small());
                                    let refs_txt = if contest::is_contest(&o) {
                                        format!("Concours {} · prochain n° {:03}", o.refs, contest::next_serial(&self.qsos, &o.uuid))
                                    } else {
                                        format!("{} {}", o.program, o.refs)
                                    };
                                    ui.label(
                                        RichText::new(crate::i18n::tr(refs_txt))
                                            .small()
                                            .strong()
                                            .color(theme::ORANGE()),
                                    );
                                    if thr > 0 {
                                        let c = if n >= thr { theme::GREEN() } else { theme::AMBER() };
                                        ui.label(
                                            RichText::new(crate::i18n::tr(format!("{n}/{thr}")))
                                                .small()
                                                .strong()
                                                .color(c),
                                        );
                                        if n >= thr {
                                            ui.label(
                                                RichText::new(crate::i18n::tr("activation validée"))
                                                    .small()
                                                    .color(theme::GREEN()),
                                            );
                                        }
                                    }
                                });
                            });
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    let (dot, txt) = match &rig {
                                        Some(_) => (theme::GREEN(), "CAT actif"),
                                        None => (theme::MUTED(), "CAT inactif"),
                                    };
                                    ui.label(RichText::new(crate::i18n::tr(txt)).small());
                                    ui.label(RichText::new("●").color(dot));
                                    ui.separator();
                                    ui.label(
                                        RichText::new(
                                            crate::i18n::tr(chrono::Utc::now().format("%H:%M:%S UTC").to_string()),
                                        )
                                        .size(16.0)
                                        .strong(),
                                    );
                                    ui.label(
                                        RichText::new("🕑")
                                            .size(16.0)
                                            .color(theme::tint(Color32::from_rgb(120, 190, 255))),
                                    );
                                    ui.separator();
                                    let pwr = if self.form.q.tx_pwr.is_empty() {
                                        String::new()
                                    } else {
                                        format!(" {} W", self.form.q.tx_pwr)
                                    };
                                    let fm = match &rig {
                                        Some(r) => format!(
                                            "{:.3} MHz · {}{pwr}",
                                            r.freq,
                                            crate::bands::hamlib_mode(&r.mode)
                                        ),
                                        None => format!(
                                            "{} MHz · {}{pwr}",
                                            self.form.freq, self.form.q.mode
                                        ),
                                    };
                                    ui.label(RichText::new(crate::i18n::tr(fm)).size(16.0).strong());
                                },
                            );
                        });
                    });
            });
    }

    pub(crate) fn ops_windows(&mut self, ctx: &egui::Context) {
        // --- fiche d'opération
        if let Some(mut o) = self.op_win.take() {
            let mut open = true;
            let mut save = false;
            let title = if o.uuid.is_empty() {
                "Nouvelle opération"
            } else {
                "Modifier l'opération"
            };
            egui::Window::new(crate::i18n::tr(title))
                .open(&mut open)
                .collapsible(false)
                .resizable(false)
                .default_width(520.0)
                .show(ctx, |ui| {
                    egui::Grid::new("opgrid")
                        .num_columns(2)
                        .spacing([10.0, 8.0])
                        .show(ui, |ui| {
                            ui.label(crate::i18n::tr("Programme"));
                            egui::ComboBox::from_id_salt("opprog")
                                .selected_text(crate::i18n::tr(if o.program == contest::KEY {
                                    "Concours (contest, export Cabrillo)"
                                } else {
                                    refs::program(&o.program)
                                        .map(|p| p.label)
                                        .unwrap_or("Aucun (sortie libre)")
                                }))
                                .width(340.0)
                                .show_ui(ui, |ui| {
                                    ui.selectable_value(
                                        &mut o.program,
                                        String::new(),
                                        crate::i18n::tr("Aucun (sortie libre)"),
                                    );
                                    ui.selectable_value(
                                        &mut o.program,
                                        contest::KEY.to_string(),
                                        crate::i18n::tr("Concours (contest, export Cabrillo)"),
                                    );
                                    for p in refs::PROGRAMS {
                                        ui.selectable_value(
                                            &mut o.program,
                                            p.key.to_string(),
                                            crate::i18n::tr(p.label),
                                        );
                                    }
                                });
                            ui.end_row();
                            let is_contest = o.program == contest::KEY;
                            if is_contest {
                                ui.label(crate::i18n::tr("Concours"));
                                ui.horizontal(|ui| {
                                    ui.add(
                                        egui::TextEdit::singleline(&mut o.refs)
                                            .hint_text(crate::i18n::tr("identifiant Cabrillo, ex. CQ-WPX-SSB"))
                                            .desired_width(170.0),
                                    );
                                    let cur = o.refs.trim().to_uppercase();
                                    let sel = contest::PRESETS
                                        .iter()
                                        .find(|p| p.0 == cur)
                                        .map(|p| p.1)
                                        .unwrap_or("Choisir…");
                                    egui::ComboBox::from_id_salt("oppreset")
                                        .selected_text(crate::i18n::tr(sel))
                                        .width(160.0)
                                        .show_ui(ui, |ui| {
                                            for p in contest::PRESETS {
                                                if ui.selectable_label(cur == p.0, crate::i18n::tr(p.1)).clicked() {
                                                    o.refs = p.0.to_string();
                                                    o.contest.serial = p.2;
                                                    if !p.3.is_empty() && !p.2 {
                                                        o.contest.exch.clear();
                                                    }
                                                    o.contest.cat_mode = if p.0.ends_with("-CW") {
                                                        "CW"
                                                    } else if p.0.ends_with("-RTTY") {
                                                        "RTTY"
                                                    } else if p.0.ends_with("-SSB") {
                                                        "SSB"
                                                    } else {
                                                        "MIXED"
                                                    }
                                                    .into();
                                                    if o.title.is_empty() || o.title.starts_with("Concours ") {
                                                        o.title = format!("Concours {}", p.1);
                                                    }
                                                }
                                            }
                                        });
                                });
                                ui.end_row();
                            }
                            let ex_txt = refs::program(&o.program).map(|p| p.example).unwrap_or("");
                            let before = o.refs.clone();
                            if !is_contest {
                            ui.label(
                                crate::i18n::tr(refs::program(&o.program)
                                    .map(|p| p.kind)
                                    .unwrap_or("Référence(s)")),
                            );
                            ui.add(
                                egui::TextEdit::singleline(&mut o.refs)
                                    .hint_text(crate::i18n::tr(format!(
                                        "ex. {ex_txt} ; plusieurs : séparées par des virgules"
                                    )))
                                    .desired_width(340.0),
                            );
                            ui.end_row();
                            }
                            // suggestions depuis la base hors ligne
                            let last = o.refs.rsplit(',').next().unwrap_or("").trim().to_string();
                            if let Some(db) = &self.refdb {
                                if !o.program.is_empty() && !is_contest && last.len() >= 2 {
                                    let exact = db.find(&o.program, &last);
                                    match exact {
                                        Some(r) => {
                                            ui.label("");
                                            ui.label(RichText::new(crate::i18n::tr(r.label())).color(theme::GREEN()));
                                            ui.end_row();
                                            if before != o.refs || o.my_gridsquare.is_empty() {
                                                if !r.grid.is_empty() && o.my_gridsquare.is_empty()
                                                {
                                                    o.my_gridsquare = r.grid.clone();
                                                }
                                            }
                                        }
                                        None => {
                                            let hits = db.search(&o.program, &last, 8);
                                            if !hits.is_empty() {
                                                ui.label("");
                                                ui.vertical(|ui| {
                                                    for h in hits {
                                                        if ui
                                                            .selectable_label(false, crate::i18n::tr(h.label()))
                                                            .clicked()
                                                        {
                                                            let mut parts: Vec<String> = o
                                                                .refs
                                                                .split(',')
                                                                .map(|s| s.trim().to_string())
                                                                .collect();
                                                            parts.pop();
                                                            parts.push(h.reference.clone());
                                                            o.refs = parts.join(", ");
                                                            if !h.grid.is_empty() {
                                                                o.my_gridsquare = h.grid.clone();
                                                            }
                                                            if o.title.is_empty() {
                                                                o.title = format!(
                                                                    "{} {} {}",
                                                                    o.program, h.reference, h.name
                                                                );
                                                            }
                                                        }
                                                    }
                                                });
                                                ui.end_row();
                                            }
                                        }
                                    }
                                }
                            }
                            ui.label(crate::i18n::tr("Titre"));
                            ui.horizontal(|ui| {
                                ui.add(
                                    egui::TextEdit::singleline(&mut o.title)
                                        .hint_text(crate::i18n::tr("ex. POTA FR-2477 Parc du Paradou"))
                                        .desired_width(250.0),
                                );
                                if ui.button(crate::i18n::tr("Automatique")).clicked() {
                                    let first =
                                        o.refs.split(',').next().unwrap_or("").trim().to_string();
                                    let name = self
                                        .refdb
                                        .as_ref()
                                        .and_then(|d| d.find(&o.program, &first))
                                        .map(|r| r.name)
                                        .unwrap_or_default();
                                    o.title = format!("{} {} {}", o.program, o.refs, name)
                                        .trim()
                                        .to_string();
                                }
                            });
                            ui.end_row();
                            ui.label(crate::i18n::tr("Indicatif utilisé"));
                            ui.horizontal(|ui| {
                                ui.add(
                                    egui::TextEdit::singleline(&mut o.station_callsign)
                                        .hint_text(crate::i18n::tr("F4XXX/P"))
                                        .desired_width(140.0),
                                );
                                let c = o.station_callsign.trim().to_uppercase();
                                if !c.is_empty()
                                    && !c.ends_with("/P")
                                    && ui.button(crate::i18n::tr("ajouter /P")).clicked()
                                {
                                    o.station_callsign = format!("{c}/P");
                                }
                            });
                            ui.end_row();
                            ui.label(crate::i18n::tr("Opérateur"));
                            ui.add(
                                egui::TextEdit::singleline(&mut o.operator).desired_width(140.0),
                            );
                            ui.end_row();
                            ui.label(crate::i18n::tr("Locator"));
                            ui.add(
                                egui::TextEdit::singleline(&mut o.my_gridsquare)
                                    .desired_width(100.0),
                            );
                            ui.end_row();
                            ui.label(crate::i18n::tr("Puissance (W)"));
                            ui.add(egui::TextEdit::singleline(&mut o.tx_pwr).desired_width(60.0));
                            ui.end_row();
                            ui.label(crate::i18n::tr("Date"));
                            ui.add(egui::TextEdit::singleline(&mut o.date).desired_width(100.0));
                            ui.end_row();
                            ui.label(crate::i18n::tr("Notes"));
                            ui.add(
                                egui::TextEdit::multiline(&mut o.notes)
                                    .desired_rows(2)
                                    .desired_width(340.0),
                            );
                            ui.end_row();
                        });
                    if o.program == contest::KEY {
                        contest_settings(ui, &mut o.contest, &o.refs);
                    }
                    if let Some(p) = refs::program(&o.program) {
                        let mut t = String::new();
                        if p.threshold > 0 {
                            t = format!("Validation : {} QSO. ", p.threshold);
                        }
                        t.push_str(p.note);
                        if !t.is_empty() {
                            ui.label(RichText::new(crate::i18n::tr(t)).small().color(theme::MUTED()));
                        }
                    }
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if ui.add(theme::primary("Enregistrer et activer")).clicked() {
                            save = true;
                        }
                        ui.label(
                            RichText::new(crate::i18n::tr("Les nouveaux QSO seront rattachés à cette opération."))
                                .small()
                                .color(theme::MUTED()),
                        );
                    });
                });
            if save {
                o.refs = o
                    .refs
                    .split(',')
                    .map(|r| r.trim().to_uppercase())
                    .filter(|r| !r.is_empty())
                    .collect::<Vec<_>>()
                    .join(", ");
                if o.program == contest::KEY {
                    o.refs = o.refs.replace(", ", "-").replace(' ', "-");
                } else if let Some(db) = &self.refdb {
                    o.refs = o
                        .refs
                        .split(", ")
                        .map(|r| db.expand(&o.program, r, "").0)
                        .collect::<Vec<_>>()
                        .join(", ");
                }
                o.station_callsign = o.station_callsign.trim().to_uppercase();
                o.my_gridsquare = o.my_gridsquare.trim().to_string();
                if o.title.trim().is_empty() {
                    o.title = format!("{} {}", o.program, o.refs).trim().to_string();
                }
                let changed_refs = self
                    .ops
                    .iter()
                    .find(|x| x.uuid == o.uuid)
                    .map(|x| x.refs != o.refs || x.program != o.program)
                    .unwrap_or(false);
                self.db.save_operation(&mut o);
                // références modifiées : on corrige les QSO déjà rattachés
                if changed_refs {
                    let o2 = o.clone();
                    let dev = self.device_id();
                    let list: Vec<_> = self
                        .qsos
                        .iter()
                        .filter(|q| ex(q, "APP_ONDELOG_OP") == o2.uuid)
                        .cloned()
                        .collect();
                    for mut q in list {
                        o2.apply(&mut q);
                        let _ = self.db.save_local(&mut q, &dev);
                    }
                }
                self.local_changed();
                self.set_active_op(&o.uuid);
                self.toast(format!("Opération « {} » active", o.title));
            } else if open {
                self.op_win = Some(o);
            }
        }

        // --- suppression d'une opération
        if let Some(id) = self.confirm_delete_op.clone() {
            let n = self.op_count(&id);
            let title = self
                .ops
                .iter()
                .find(|o| o.uuid == id)
                .map(|o| o.title.clone())
                .unwrap_or_default();
            let mut close = false;
            egui::Window::new(crate::i18n::tr("Supprimer l'opération"))
                .collapsible(false)
                .resizable(false)
                .show(ctx, |ui| {
                    ui.label(crate::i18n::tr(format!("Supprimer l'opération « {title} » ?")));
                    ui.label(
                        RichText::new(crate::i18n::tr(format!(
                            "Ses {n} QSO restent dans le carnet, avec leurs références."
                        )))
                        .color(theme::MUTED()),
                    );
                    ui.horizontal(|ui| {
                        if ui
                            .button(RichText::new(crate::i18n::tr("Supprimer")).color(theme::RED()))
                            .clicked()
                        {
                            if let Some(mut o) = self.ops.iter().find(|o| o.uuid == id).cloned() {
                                o.deleted = true;
                                self.db.save_operation(&mut o);
                            }
                            if self.shared.settings().active_op == id {
                                self.set_active_op("");
                            }
                            self.local_changed();
                            close = true;
                        }
                        if ui.button(crate::i18n::tr("Annuler")).clicked() {
                            close = true;
                        }
                    });
                });
            if close {
                self.confirm_delete_op = None;
            }
        }

        // --- données hors ligne
        if self.offline_win {
            let mut open = true;
            let job = self.refs_job.clone();
            let (running, msg, queue) = {
                let j = job.lock().unwrap();
                (j.running, j.msg.clone(), j.queue.clone())
            };
            if running {
                ctx.request_repaint_after(std::time::Duration::from_millis(300));
            }
            let parc_key = self.shared.settings().parc_key;
            let mut start: Vec<String> = vec![];
            egui::Window::new(crate::i18n::tr("🌐 Données hors ligne")).open(&mut open).default_size([860.0, 560.0]).default_rect(crate::theme::full_rect()).show(ctx, |ui| {
            ui.set_min_height(crate::theme::full_rect().height() - 70.0);
                ui.label(crate::i18n::tr("Téléchargez les listes à la maison : elles servent ensuite sur le terrain, sans réseau."));
                ui.label(crate::i18n::tr("POTA et WWFF changent souvent : une mise à jour par mois est conseillée."));
                ui.label(crate::i18n::tr("DFCF, DMF, DPLF, IOTA, ARLHS et WCA ne publient pas de liste téléchargeable : saisissez la référence à la main, ou importez un fichier CSV (référence ; nom ; latitude ; longitude)."));
                ui.add_space(6.0);
                let Some(db) = &self.refdb else {
                    ui.colored_label(theme::RED(), crate::i18n::tr("Base des références impossible à ouvrir."));
                    return;
                };
                egui::Grid::new("offline").striped(true).num_columns(4).spacing([16.0, 6.0]).min_col_width(80.0).show(ui, |ui| {
                    ui.label(RichText::new(crate::i18n::tr("Programme")).strong());
                    ui.label(RichText::new(crate::i18n::tr("Références")).strong());
                    ui.label(RichText::new(crate::i18n::tr("Mise à jour")).strong());
                    ui.label("");
                    ui.end_row();
                    for p in refs::PROGRAMS {
                        ui.label(crate::i18n::tr(p.label));
                        ui.label(crate::i18n::tr(fmt_thousands(db.count(p.key))));
                        let downloadable = !p.url.is_empty();
                        ui.label(crate::i18n::tr(db.updated(p.key).unwrap_or_else(|| if downloadable { "jamais".into() } else { "saisie manuelle".into() })));
                        if downloadable {
                            let busy = queue.iter().any(|k| k == p.key);
                            if ui.add_enabled(!busy, egui::Button::new(crate::i18n::tr(if busy { "En attente…" } else { "Télécharger" })).min_size(egui::vec2(130.0, 0.0))).clicked() {
                                start.push(p.key.to_string());
                            }
                        } else if ui.add(egui::Button::new(crate::i18n::tr("Importer CSV…")).min_size(egui::vec2(130.0, 0.0))).clicked() {
                            if let Some(path) = rfd::FileDialog::new().add_filter("CSV", &["csv", "txt", "CSV"]).pick_file() {
                                match std::fs::read(&path) {
                                    Ok(b) => {
                                        let rows = refs::parse_user_csv(p.key, &b);
                                        let n = rows.len();
                                        match refs::RefDb::open().and_then(|mut d| d.replace(p.key, rows.into_iter())) {
                                            Ok(_) => job.lock().unwrap().msg = format!("{} : {n} références importées", p.key),
                                            Err(e) => job.lock().unwrap().msg = format!("Erreur : {e}"),
                                        }
                                    }
                                    Err(e) => job.lock().unwrap().msg = format!("Lecture impossible : {e}"),
                                }
                            }
                        }
                        ui.end_row();
                    }
                    ui.label(crate::i18n::tr("Pays des indicatifs (DXCC) et drapeaux"));
                    ui.label(crate::i18n::tr(format!("{} entités", crate::dxcc::count())));
                    ui.label(crate::i18n::tr("intégrés au logiciel"));
                    ui.label("");
                    ui.end_row();
                });
                ui.add_space(6.0);
                egui::Frame::default().stroke(egui::Stroke::new(1.0_f32, theme::BORDER())).corner_radius(6).inner_margin(6).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        if running {
                            ui.spinner();
                        }
                        ui.label(crate::i18n::tr(if msg.is_empty() { " ".to_string() } else { msg.clone() }));
                    });
                });
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui.add_enabled(!running, theme::primary("Tout télécharger")).clicked() {
                        start = refs::PROGRAMS
                            .iter()
                            .filter(|p| !p.url.is_empty() && (p.key != "PARC" || !parc_key.is_empty()))
                            .map(|p| p.key.to_string())
                            .collect();
                    }
                    ui.label(RichText::new(crate::i18n::tr("PARC demande une clé API personnelle (Paramètres › Recherche).")).small().color(theme::MUTED()));
                });
            });
            if !start.is_empty() {
                refs::download(job, start, parc_key, ctx.clone());
            }
            self.offline_win = open;
        }
    }
}

/// Ligne « Réf. P2P » du formulaire de saisie : programme + référence, avec suggestions
pub(crate) fn p2p_row(
    ui: &mut egui::Ui,
    prog: &mut String,
    reference: &mut String,
    db: Option<&refs::RefDb>,
) {
    ui.label(crate::i18n::tr("Activation")).on_hover_text(
        crate::i18n::tr("La station contactée est en activation (parc, sommet, château…) : sa référence. Remplie toute seule si elle est spotée."),
    );
    ui.horizontal(|ui| {
        egui::ComboBox::from_id_salt("p2pprog")
            .selected_text(crate::i18n::tr(if prog.is_empty() {
                "—"
            } else {
                prog.as_str()
            }))
            .width(78.0)
            .show_ui(ui, |ui| {
                ui.selectable_value(prog, String::new(), "—");
                for p in refs::PROGRAMS {
                    ui.selectable_value(prog, p.key.to_string(), crate::i18n::tr(p.key));
                }
            });
        let ex_txt = refs::program(prog).map(|p| p.example).unwrap_or("");
        ui.add_enabled(
            !prog.is_empty(),
            egui::TextEdit::singleline(reference)
                .hint_text(crate::i18n::tr(ex_txt))
                .desired_width(f32::INFINITY),
        );
    });
    ui.end_row();
    if let (Some(db), false) = (db, prog.is_empty() || reference.trim().len() < 2) {
        let (full, hit) = db.expand(prog, reference, "");
        match hit {
            Some(h) => {
                ui.label("");
                ui.label(RichText::new(crate::i18n::tr(h.label())).small().color(theme::GREEN()));
                ui.end_row();
            }
            None => {
                let hits = db.search(prog, reference, 5);
                ui.label("");
                ui.vertical(|ui| {
                    if hits.is_empty() {
                        ui.label(
                            RichText::new(crate::i18n::tr(format!("→ {full}")))
                                .small()
                                .color(theme::MUTED()),
                        );
                    }
                    for h in hits {
                        if ui
                            .selectable_label(false, RichText::new(crate::i18n::tr(h.label())).small())
                            .clicked()
                        {
                            *reference = h.reference.clone();
                        }
                    }
                });
                ui.end_row();
            }
        }
    }
}

pub(crate) fn fr_date(d: &str) -> String {
    match (d.get(0..4), d.get(5..7), d.get(8..10)) {
        (Some(y), Some(m), Some(j)) => format!("{j}/{m}/{y}"),
        _ => d.to_string(),
    }
}

fn fmt_thousands(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push('\u{202f}');
        }
        out.push(c);
    }
    out
}

/// Réglages du concours dans la fiche d'opération : échange, catégories Cabrillo, opérateurs
fn contest_settings(ui: &mut egui::Ui, c: &mut contest::Contest, id: &str) {
    ui.add_space(4.0);
    ui.label(RichText::new(crate::i18n::tr("Concours")).strong());
    let hint = contest::PRESETS
        .iter()
        .find(|p| p.0 == id.trim().to_uppercase())
        .map(|p| p.3)
        .unwrap_or("");
    egui::Grid::new("opcontest").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
        ui.label(crate::i18n::tr("Échange envoyé"));
        ui.horizontal(|ui| {
            ui.checkbox(&mut c.serial, crate::i18n::tr("numéro de série (001, 002…)"));
            ui.add(
                egui::TextEdit::singleline(&mut c.exch)
                    .hint_text(crate::i18n::tr(if hint.is_empty() { "partie fixe, ex. 06" } else { hint }))
                    .desired_width(150.0),
            );
        });
        ui.end_row();
        let combo = |ui: &mut egui::Ui, id: &str, v: &mut String, list: &[(&str, &str)]| {
            let sel = list.iter().find(|x| x.0 == v.as_str()).map(|x| x.1).unwrap_or(v.as_str()).to_string();
            egui::ComboBox::from_id_salt(id).selected_text(crate::i18n::tr(sel)).width(230.0).show_ui(ui, |ui| {
                for x in list {
                    ui.selectable_value(v, x.0.to_string(), crate::i18n::tr(x.1));
                }
            });
        };
        ui.label(crate::i18n::tr("Catégorie"));
        ui.horizontal(|ui| {
            combo(ui, "c_op", &mut c.cat_operator, contest::CAT_OPERATOR);
            combo(ui, "c_tx", &mut c.cat_transmitter, contest::CAT_TRANSMITTER);
        });
        ui.end_row();
        ui.label("");
        ui.horizontal(|ui| {
            combo(ui, "c_pw", &mut c.cat_power, contest::CAT_POWER);
            combo(ui, "c_as", &mut c.cat_assisted, contest::CAT_ASSISTED);
        });
        ui.end_row();
        ui.label(crate::i18n::tr("Bande / mode"));
        ui.horizontal(|ui| {
            let b: Vec<(&str, &str)> = contest::CAT_BAND.iter().map(|x| (*x, *x)).collect();
            combo(ui, "c_bd", &mut c.cat_band, &b);
            let m: Vec<(&str, &str)> = contest::CAT_MODE.iter().map(|x| (*x, *x)).collect();
            combo(ui, "c_md", &mut c.cat_mode, &m);
        });
        ui.end_row();
        ui.label(crate::i18n::tr("Opérateurs"));
        ui.add(
            egui::TextEdit::singleline(&mut c.operators)
                .hint_text(crate::i18n::tr("multi-opérateur : F4JCF F4ABC F5XYZ"))
                .desired_width(340.0),
        );
        ui.end_row();
        ui.label(crate::i18n::tr("Club"));
        ui.add(egui::TextEdit::singleline(&mut c.club).desired_width(340.0));
        ui.end_row();
        ui.label(crate::i18n::tr("Nom"));
        ui.add(egui::TextEdit::singleline(&mut c.name).desired_width(340.0));
        ui.end_row();
        ui.label(crate::i18n::tr("Adresse"));
        ui.add(egui::TextEdit::multiline(&mut c.address).desired_rows(2).desired_width(340.0));
        ui.end_row();
        ui.label(crate::i18n::tr("E-mail"));
        ui.add(egui::TextEdit::singleline(&mut c.email).desired_width(340.0));
        ui.end_row();
    });
    ui.label(
        RichText::new(
            crate::i18n::tr("Multi-opérateur : chaque PC du réseau saisit dans la même opération ; numéros de série et \
             doublons sont partagés par la synchro. L'opérateur au micro se choisit sous la saisie."),
        )
        .small()
        .color(theme::MUTED()),
    );
}

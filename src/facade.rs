//! Façade de la station (haut de la fenêtre principale), sur le modèle d'une façade de poste :
//! bandeau (opération, poste, GPS, horloge), afficheur de fréquence avec plan de bandes et mini waterfall,
//! trois galvanomètres à aiguille (S-mètre, ROS, puissance), tension et courant, puis réglages audio ou waterfall.
use eframe::egui::{self, Color32, RichText, Stroke};

use crate::{cat, contest, refs, settings::Settings, theme};

/// Titre de panneau en capitales, à la manière des plaques d'une façade
pub fn plate(ui: &mut egui::Ui, text: &str) {
    ui.label(
        RichText::new(crate::i18n::tr(text).to_uppercase())
            .size(11.5)
            .strong()
            .color(theme::MUTED()),
    );
}

/// Cadre d'un bloc de la façade
fn block() -> egui::Frame {
    theme::card().inner_margin(egui::Margin::symmetric(10, 7))
}

/// Galvanomètre à aiguille. frac : position de l'aiguille 0..1 (None : aiguille au repos).
#[allow(clippy::too_many_arguments)]
pub fn gauge(
    ui: &mut egui::Ui,
    size: egui::Vec2,
    id: &str,
    big: &str,
    sub: &str,
    caption: &str,
    frac: Option<f32>,
    ticks: &[(f32, &str)],
    red_from: f32,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::hover());
    let target = frac.unwrap_or(0.0).clamp(0.0, 1.05);
    let f = ui.ctx().animate_value_with_time(egui::Id::new(("gauge", id)), target, 0.18);
    if !ui.is_rect_visible(rect) {
        return resp;
    }
    let p = ui.painter_at(rect);
    let t = theme::tint;
    // boîtier
    p.rect_filled(rect, 8.0, t(Color32::from_rgb(24, 26, 30)));
    p.rect_stroke(rect, 8.0, Stroke::new(1.0_f32, t(Color32::from_rgb(78, 84, 92))), egui::StrokeKind::Inside);
    // cadran : juste assez haut pour l'arc, centré dans la place disponible
    let half = 50f32.to_radians();
    let room = egui::Rect::from_min_max(rect.min + egui::vec2(7.0, 7.0), egui::pos2(rect.right() - 7.0, rect.bottom() - 20.0));
    let r = ((room.width() / 2.0 - 10.0) / half.sin()).min((room.height() - 14.0) / 1.12).max(20.0);
    let fh = (r * 1.12 + 14.0).min(room.height());
    let face = egui::Rect::from_min_size(egui::pos2(room.left(), room.top() + (room.height() - fh) / 2.0), egui::vec2(room.width(), fh));
    let cream = if theme::sun() { Color32::WHITE } else { t(Color32::from_rgb(240, 228, 192)) };
    p.rect_filled(face, 5.0, cream);
    // léger éclairage du cadran par le haut
    p.rect_filled(
        egui::Rect::from_min_max(face.min, egui::pos2(face.right(), face.top() + face.height() * 0.35)),
        egui::CornerRadius { nw: 5, ne: 5, sw: 0, se: 0 },
        Color32::from_white_alpha(if theme::night() { 0 } else { 26 }),
    );
    let ink = t(Color32::from_rgb(34, 30, 26));
    let red = t(Color32::from_rgb(196, 38, 28));
    let pivot = egui::pos2(face.center().x, face.bottom() - 6.0);
    let at = |fr: f32, k: f32| {
        let a = -half + 2.0 * half * fr;
        pivot + egui::vec2(a.sin(), -a.cos()) * r * k
    };
    let arc = |from: f32, to: f32, k: f32| -> Vec<egui::Pos2> { (0..=40).map(|i| at(from + (to - from) * i as f32 / 40.0, k)).collect() };
    p.add(egui::Shape::line(arc(0.0, 1.0, 0.80), Stroke::new(1.3_f32, ink)));
    if red_from < 1.0 {
        p.add(egui::Shape::line(arc(red_from, 1.0, 0.84), Stroke::new(4.0_f32, red)));
    }
    let fsz = (r * 0.13).clamp(8.5, 11.0);
    for (fr, lab) in ticks {
        let c = if *fr >= red_from - 1e-3 && red_from < 1.0 { red } else { ink };
        p.line_segment([at(*fr, 0.80), at(*fr, 0.91)], Stroke::new(1.4_f32, c));
        p.text(at(*fr, 1.07), egui::Align2::CENTER_CENTER, *lab, egui::FontId::proportional(fsz), c);
    }
    p.text(pivot - egui::vec2(0.0, r * 0.38), egui::Align2::CENTER_CENTER, big, egui::FontId::proportional((r * 0.27).clamp(13.0, 22.0)), ink);
    if !sub.is_empty() {
        p.text(pivot - egui::vec2(0.0, r * 0.19), egui::Align2::CENTER_CENTER, sub, egui::FontId::proportional(fsz - 0.5), ink);
    }
    // aiguille et son axe
    p.line_segment([pivot, at(f.min(1.04), 0.93)], Stroke::new(2.0_f32, t(Color32::from_rgb(20, 20, 22))));
    p.circle_filled(pivot, 8.0, t(Color32::from_rgb(44, 46, 50)));
    p.circle_filled(pivot, 3.0, t(Color32::from_rgb(150, 150, 150)));
    p.text(
        egui::pos2(rect.center().x, rect.bottom() - 10.0),
        egui::Align2::CENTER_CENTER,
        caption,
        egui::FontId::proportional(11.0),
        theme::MUTED(),
    );
    resp
}

/// Petit afficheur numérique (tension, courant)
fn readout(ui: &mut egui::Ui, w: f32, title: &str, val: &str, unit: &str, col: Color32, tip: &str) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        plate(ui, title);
        egui::Frame::new()
            .fill(theme::tint(Color32::from_rgb(14, 15, 17)))
            .stroke(Stroke::new(1.0_f32, theme::BORDER()))
            .corner_radius(5)
            .inner_margin(egui::Margin::symmetric(8, 3))
            .show(ui, |ui| {
                ui.set_width(w - 16.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    ui.label(RichText::new(crate::i18n::tr(val)).font(egui::FontId::monospace(22.0)).color(col));
                    ui.label(RichText::new(unit).size(13.0).color(col));
                });
            })
            .response
            .on_hover_text(crate::i18n::tr(tip));
    });
}

const QRP: &[&str] = &["ic705", "ft817", "ft818", "kx3", "kx2", "ftdx10qrp"];

impl super::App {
    pub(crate) fn facade(&mut self, ctx: &egui::Context, rig: &Option<cat::RigState>, cfg: &Settings, wf_msg: &String, wf_max: f32) {
        egui::TopBottomPanel::top("station")
            .frame(egui::Frame::default().fill(theme::BG()).inner_margin(egui::Margin::same(8)))
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
                ui.horizontal(|ui| self.facade_strip(ui, rig, cfg));
                ui.horizontal(|ui| {
                    let h = 150.0;
                    // --- Fréquence, plan de bandes, mini waterfall
                    block().show(ui, |ui| {
                        ui.set_width(352.0);
                        ui.set_height(h);
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 4.0;
                            plate(ui, "Fréquence");
                            match rig {
                                Some(r) => {
                                    ui.horizontal(|ui| {
                                        self.freq_display(ui, r.freq);
                                        ui.label(RichText::new("MHz").size(15.0).color(theme::CYAN()));
                                    });
                                }
                                None => {
                                    ui.label(RichText::new("--.---.---").font(egui::FontId::monospace(34.0)).color(theme::MUTED()));
                                }
                            }
                            self.freq_pills(ui, rig, cfg);
                            if let Some(r) = rig {
                                if let Some(f) = crate::band_plan_bar(ui, r.freq, r.tx) {
                                    self.shared.rig_cmd(cat::RigCmd::Freq(f));
                                }
                            }
                            let left = ui.available_height().max(18.0);
                            if cfg.wf_enabled && !cfg.station_audio {
                                // le grand waterfall est déjà affiché à droite
                            } else if let (true, Some(tx)) = (cfg.wf_enabled, &self.wf_tex) {
                                ui.add(egui::Image::new(egui::load::SizedTexture::new(tx.id(), egui::vec2(ui.available_width(), left))).corner_radius(4.0))
                                    .on_hover_text(crate::i18n::tr("Waterfall (audio du poste)"));
                            }
                        });
                    });
                    // --- Galvanomètres
                    let gw = ((ui.available_width() - 128.0 - 360.0 - 44.0) / 3.0).clamp(112.0, 180.0);
                    block().inner_margin(egui::Margin::same(7)).show(ui, |ui| {
                        ui.set_height(h + 6.0);
                        ui.horizontal_centered(|ui| {
                            ui.spacing_mut().item_spacing.x = 7.0;
                            let tx = rig.as_ref().map(|r| r.tx).unwrap_or(false);
                            let sz = egui::vec2(gw, h);
                            // S-mètre
                            let sm = rig.as_ref().and_then(|r| if r.tx { None } else { r.smeter });
                            let s_frac = sm.map(|db| if db <= 0.0 { ((db + 54.0) / 54.0 * 0.6).max(0.0) } else { 0.6 + (db / 60.0).min(1.0) * 0.4 });
                            let s_txt = sm.map(|db| if db <= 0.0 { format!("S{}", ((db + 54.0) / 6.0).round().clamp(0.0, 9.0) as i32) } else { format!("S9+{db:.0}") });
                            let s_cap = format!("{} {}", crate::i18n::tr("S-MÈTRE"), s_txt.unwrap_or_default());
                            gauge(ui, sz, "s", "S", "", s_cap.trim(), s_frac, &[(0.0, "1"), (0.2, "3"), (0.333, "5"), (0.467, "7"), (0.6, "9"), (0.733, "+20"), (0.867, "+40"), (1.0, "+60")], 0.6)
                                .on_hover_text(crate::i18n::tr("S-mètre (en réception)"));
                            // ROS
                            let swr = rig.as_ref().and_then(|r| r.swr).filter(|_| tx);
                            let w_cap = match swr {
                                Some(v) => format!("{} {}", crate::i18n::tr("ROS"), format!("{v:.1}").replace('.', crate::i18n::comma())),
                                None => crate::i18n::tr("ROS"),
                            };
                            let fr = crate::swr_frac;
                            gauge(ui, sz, "swr", "ROS", "SWR", &w_cap, swr.map(fr), &[(0.0, "1"), (fr(1.5), "1,5"), (fr(2.0), "2"), (fr(3.0), "3"), (1.0, "∞")], fr(2.0))
                                .on_hover_text(crate::i18n::tr("Rapport d'ondes stationnaires (en émission)"));
                            // Puissance
                            let max_w = if QRP.contains(&cfg.cat_model.as_str()) { 10.0 } else { 100.0 };
                            let po = rig.as_ref().and_then(|r| r.po).filter(|_| tx);
                            let p_cap = match po {
                                Some(w) => format!("{} {w:.0} W", crate::i18n::tr("PUISSANCE")),
                                None => crate::i18n::tr("PUISSANCE"),
                            };
                            let lab: Vec<String> = (0..=4).map(|i| format!("{}", (max_w * i as f32 / 4.0).round())).collect();
                            let ticks: Vec<(f32, &str)> = lab.iter().enumerate().map(|(i, l)| (i as f32 / 4.0, l.as_str())).collect();
                            gauge(ui, sz, "po", "PO", crate::i18n::tr("watts").as_str(), &p_cap, po.map(|w| w / max_w), &ticks, 1.0)
                                .on_hover_text(crate::i18n::tr("Puissance de sortie (en émission, valeur approchée lue sur le galvanomètre du poste)"));
                        });
                    });
                    // --- Tension et courant
                    block().show(ui, |ui| {
                        ui.set_width(104.0);
                        ui.set_height(h);
                        ui.vertical(|ui| {
                            let (v, na) = {
                                let st = self.shared.status.lock().unwrap();
                                (st.rig_volts, st.rig_volts_na)
                            };
                            let low = v.map(|v| v < cfg.bat_rig_low).unwrap_or(false);
                            let vt = v.map(|v| format!("{v:.1}").replace('.', crate::i18n::comma())).unwrap_or_else(|| "—".into());
                            let vtip = if na { "Ce poste ne donne pas sa tension par le CAT" } else { "Tension d'alimentation du poste (lue toutes les 20 s)" };
                            readout(ui, 104.0, "Tension", &vt, "V", if low { theme::RED() } else { theme::CYAN() }, vtip);
                            ui.add_space(10.0);
                            let id = rig.as_ref().and_then(|r| r.id).filter(|_| rig.as_ref().map(|r| r.tx).unwrap_or(false));
                            let it = id.map(|a| format!("{a:.1}").replace('.', crate::i18n::comma())).unwrap_or_else(|| "—".into());
                            readout(ui, 104.0, "Courant", &it, "A", theme::CYAN(), "Courant consommé en émission (valeur approchée lue sur le galvanomètre ID du poste)");
                        });
                    });
                    // --- Audio / DSP du poste, ou grand waterfall
                    let w = (ui.available_width() - 22.0).max(200.0);
                    block().inner_margin(egui::Margin::same(6)).show(ui, |ui| {
                        self.wf_block(ui, egui::vec2(w, h + 8.0), rig, cfg, wf_msg, wf_max);
                    });
                });
            });
    }

    /// Bandeau du haut : opération (ou station), poste, GPS, horloge et propagation
    fn facade_strip(&mut self, ui: &mut egui::Ui, rig: &Option<cat::RigState>, cfg: &Settings) {
        let h = 50.0;
        // --- Opération en cours ou station
        block().show(ui, |ui| {
            ui.set_height(h);
            ui.set_min_width(300.0);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                match self.active_op().cloned() {
                    Some(o) => {
                        let n = self.op_count(&o.uuid);
                        let thr = refs::program(&o.program).map(|p| p.threshold).unwrap_or(0) as usize;
                        plate(ui, "Opération en cours");
                        let title = if o.title.is_empty() { o.refs.clone() } else { o.title.clone() };
                        ui.label(RichText::new(crate::i18n::tr(format!("{title} — {}", o.station_callsign.to_uppercase()))).size(15.0).strong().color(theme::TEXT()));
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            ui.label(RichText::new(crate::i18n::tr(format!("{n} QSO ·"))).small());
                            let refs_txt = if contest::is_contest(&o) {
                                format!("Concours {} · prochain n° {:03}", o.refs, contest::next_serial(&self.qsos, &o.uuid))
                            } else {
                                format!("{} {}", o.program, o.refs)
                            };
                            ui.label(RichText::new(crate::i18n::tr(refs_txt)).small().strong().color(theme::ORANGE()));
                            if thr > 0 {
                                let c = if n >= thr { theme::GREEN() } else { theme::AMBER() };
                                ui.label(RichText::new(crate::i18n::tr(format!("{n}/{thr}"))).small().strong().color(c));
                                if n >= thr {
                                    ui.label(RichText::new(crate::i18n::tr("activation validée")).small().color(theme::GREEN()));
                                }
                            }
                        });
                    }
                    None => {
                        plate(ui, "Station");
                        let (call, name) = self.active_profile().map(|p| (p.station_callsign.to_uppercase(), p.name.clone())).unwrap_or_default();
                        ui.label(RichText::new(crate::i18n::tr(call)).size(15.0).strong().color(theme::TEXT()));
                        ui.label(RichText::new(crate::i18n::tr(format!("{name} · trafic courant"))).small().color(theme::MUTED()));
                    }
                }
            });
        });
        // --- Poste
        block().show(ui, |ui| {
            ui.set_height(h);
            ui.set_min_width(190.0);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                plate(ui, "Poste");
                let name = match cfg.rig_backend.as_str() {
                    "cat" => cat::model(&cfg.cat_model).name.to_string(),
                    "rigctld" => "Hamlib (rigctld)".into(),
                    "remote" => "Station distante".into(),
                    _ => "Non configuré".into(),
                };
                ui.label(RichText::new(crate::i18n::tr(name)).strong());
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    let (dot, txt) = match rig {
                        Some(r) if r.tx => (theme::RED(), "Émission"),
                        Some(_) => (theme::GREEN(), "CAT actif"),
                        None => (theme::MUTED(), "CAT inactif"),
                    };
                    ui.label(RichText::new("●").color(dot));
                    ui.label(RichText::new(crate::i18n::tr(txt)).small());
                    if cfg.rig_backend == "cat" && !cfg.cat_port.is_empty() {
                        ui.label(RichText::new(crate::i18n::tr(format!("· {}", cfg.cat_port))).small().color(theme::MUTED()));
                    }
                });
            });
        });
        // --- GPS
        let (fix, gmsg) = {
            let st = self.shared.status.lock().unwrap();
            (st.gps.clone(), st.gps_msg.clone())
        };
        let gps_on = !cfg.gps_source.is_empty() && cfg.gps_source != "none";
        let r = block()
            .show(ui, |ui| {
                ui.set_height(h);
                ui.set_min_width(120.0);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    plate(ui, "GNSS / GPS");
                    ui.horizontal(|ui| {
                        let (c, t) = match (&fix, gps_on) {
                            (Some(f), _) => (theme::GREEN(), f.grid()),
                            (None, true) => (theme::AMBER(), "recherche…".to_string()),
                            (None, false) => (theme::MUTED(), "non utilisé".to_string()),
                        };
                        ui.label(RichText::new("📡").size(18.0).color(c));
                        ui.label(RichText::new(crate::i18n::tr(t)).monospace().strong().color(c));
                    });
                });
            })
            .response
            .interact(egui::Sense::click());
        let tip = match &fix {
            Some(f) => format!("{:.5}, {:.5}{}", f.lat, f.lon, f.sats.map(|s| format!(" · {s} satellites")).unwrap_or_default()),
            None if !gmsg.is_empty() => gmsg,
            None => "Station › GPS pour brancher un récepteur GPS".into(),
        };
        if r.on_hover_text(crate::i18n::tr(tip)).clicked() {
            self.gps_open();
        }
        // --- Horloge et propagation, calée à droite
        let cw = 470.0;
        ui.add_space((ui.available_width() - cw - 22.0).max(0.0));
        block().show(ui, |ui| {
            ui.set_height(h);
            ui.set_width(cw);
            self.clock_strip(ui);
        });
    }

    /// Horloge UTC, heure locale, locator et propagation, sur une ligne
    fn clock_strip(&mut self, ui: &mut egui::Ui) {
        let now = chrono::Utc::now();
        let grid = self.active_profile().map(|p| p.my_gridsquare.clone()).unwrap_or_default();
        let (solar, solar_msg) = {
            let st = self.shared.status.lock().unwrap();
            (st.solar.clone(), st.solar_msg.clone())
        };
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                plate(ui, "Horloge UTC");
                ui.label(RichText::new(crate::i18n::tr(now.format("%H:%M:%S").to_string())).font(egui::FontId::monospace(26.0)).color(theme::CYAN()));
            });
            ui.separator();
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.horizontal(|ui| {
                    ui.label(RichText::new(crate::i18n::tr(format!("Locale {}", chrono::Local::now().format("%H:%M")))).monospace().size(12.5));
                    ui.label(RichText::new(crate::i18n::tr(now.format("%d/%m/%Y").to_string())).small().color(theme::MUTED()));
                    if !grid.is_empty() {
                        ui.label(RichText::new(crate::i18n::tr(grid.to_uppercase())).monospace().strong().color(theme::AMBER()));
                    }
                });
                let day = crate::solar::is_day(&grid);
                match &solar {
                    Some(s) => {
                        let r = ui
                            .horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 3.0;
                                for (k, v) in [("SFI", &s.sfi), ("A", &s.a), ("K", &s.k), ("SN", &s.sn)] {
                                    ui.label(RichText::new(crate::i18n::tr(k)).small().color(theme::MUTED()));
                                    ui.label(RichText::new(crate::i18n::tr(v)).small().strong());
                                }
                                ui.add_space(4.0);
                                let when = if day { "day" } else { "night" };
                                for g in crate::solar::BAND_GROUPS {
                                    let cond = s.bands.get(&(g.to_string(), when.to_string())).map(|x| x.as_str()).unwrap_or("");
                                    let col = match cond {
                                        "Good" => theme::GREEN(),
                                        "Fair" => theme::AMBER(),
                                        "Poor" => theme::RED(),
                                        _ => theme::MUTED(),
                                    };
                                    ui.label(RichText::new(crate::i18n::tr(g.replace("m-", "-").replace('m', ""))).small());
                                    ui.label(RichText::new("●").small().color(col));
                                }
                                ui.label(RichText::new(crate::i18n::tr(if day { "(jour)" } else { "(nuit)" })).small().color(theme::MUTED()));
                            })
                            .response;
                        let fr = |c: &str| match c {
                            "Good" => "bonne",
                            "Fair" => "moyenne",
                            "Poor" => "mauvaise",
                            _ => "?",
                        };
                        let details: Vec<String> = crate::solar::BAND_GROUPS
                            .iter()
                            .map(|g| {
                                let get = |t: &str| fr(s.bands.get(&(g.to_string(), t.to_string())).map(|x| x.as_str()).unwrap_or(""));
                                format!("{} : jour {}, nuit {}", g.replace("m-", "-"), get("day"), get("night"))
                            })
                            .collect();
                        let tip = format!(
                            "Flux solaire {}, indice A {}, indice K {}, taches {}, rayons X {}\nChamp géomagnétique : {}, bruit : {}\n\n{}\n\nSource hamqsl.com (N0NBH), mise à jour {}{}",
                            s.sfi, s.a, s.k, s.sn, s.xray, s.geomag, s.noise, details.join("\n"), s.updated,
                            if solar_msg.is_empty() { String::new() } else { format!("\n{solar_msg}") }
                        );
                        r.on_hover_text(crate::i18n::tr(tip));
                    }
                    None => {
                        ui.label(
                            RichText::new(crate::i18n::tr(if solar_msg.is_empty() { "Propagation : chargement…".to_string() } else { "Propagation indisponible".to_string() }))
                                .small()
                                .color(theme::MUTED()),
                        )
                        .on_hover_text(crate::i18n::tr(solar_msg));
                    }
                }
            });
        });
    }
}

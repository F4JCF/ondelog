//! Carte grand écran : une fenêtre à part (second écran, plein écran) avec les QSO du jour ou de
//! l'activation, les spots en direct, la ligne grise, l'heure en gros et les derniers QSO.
use super::carte_ui::{qso_pos, Proj};
use super::{bands, carte, draw_flag, dxcc, theme, App};
use chrono::Utc;
use eframe::egui::{self, Color32, Pos2, RichText, Sense, Stroke, Vec2};
use std::time::{Duration, Instant};

pub const FILTRES: &[(&str, &str)] = &[
    ("jour", "QSO d'aujourd'hui"),
    ("op", "QSO de l'activation en cours"),
    ("30j", "QSO des 30 derniers jours"),
];

pub struct BigMap {
    pub open: bool,
    full: bool,
    zoom: f32,
    center: (f64, f64),
    /// dernier QSO vu (uuid) et quand il est arrivé : animation
    last: Option<(String, Instant)>,
}

impl Default for BigMap {
    fn default() -> Self {
        BigMap { open: false, full: false, zoom: 1.0, center: (15.0, 0.0), last: None }
    }
}

/// Un spot placé sur la carte
struct MapSpot {
    pos: (f64, f64),
    call: String,
    band: String,
    why: Option<crate::dxalert::Why>,
    spot: crate::spots::Spot,
}

impl App {
    /// Position d'un spot : référence du programme si elle est connue, sinon centre du pays
    fn spot_pos(&self, s: &crate::spots::Spot) -> Option<(f64, f64)> {
        if s.source != "DX" && !s.reference.is_empty() {
            if let Some(db) = &self.refdb {
                let r = s.reference.split_whitespace().next().unwrap_or("");
                if let Some(i) = db.find(s.source, r) {
                    if let (Some(la), Some(lo)) = (i.lat, i.lon) {
                        return Some((la, lo));
                    }
                    if let Some(p) = crate::solar::grid_to_latlon(&i.grid) {
                        return Some(p);
                    }
                }
            }
        }
        dxcc::lookup(&s.call).and_then(|e| dxcc::position(e.dxcc))
    }

    pub(crate) fn bigmap_viewport(&mut self, ctx: &egui::Context) {
        if !self.bigmap.open {
            return;
        }
        self.carte_textures(ctx);
        let vid = egui::ViewportId::from_hash_of("ondelog_bigmap");
        let builder = egui::ViewportBuilder::default()
            .with_title(crate::i18n::tr("OndeLog — Carte grand écran"))
            .with_inner_size([1280.0, 760.0])
            .with_min_inner_size([640.0, 400.0]);
        ctx.show_viewport_immediate(vid, builder, |ctx, _class| {
            if ctx.input(|i| i.viewport().close_requested()) {
                self.bigmap.open = false;
                return;
            }
            if ctx.input(|i| i.key_pressed(egui::Key::F11)) {
                self.bigmap.full = !self.bigmap.full;
                ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(self.bigmap.full));
            }
            if self.bigmap.full && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.bigmap.full = false;
                ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
            }
            self.bigmap_ui(ctx);
            ctx.request_repaint_after(Duration::from_millis(500));
        });
    }

    fn bigmap_ui(&mut self, ctx: &egui::Context) {
        let mut s = self.shared.settings();
        let mut changed = false;
        let now = Utc::now();
        let day = now.format("%Y-%m-%d").to_string();
        let since30 = (now - chrono::Duration::days(30)).format("%Y-%m-%d").to_string();
        let op = self.active_op().map(|o| (o.uuid.clone(), if o.title.is_empty() { o.refs.clone() } else { o.title.clone() }));
        let filtre = if s.bigmap_filtre == "op" && op.is_none() { "jour".to_string() } else { s.bigmap_filtre.clone() };
        let mut idx: Vec<usize> = (0..self.qsos.len())
            .filter(|&i| {
                let q = &self.qsos[i];
                !q.deleted
                    && match filtre.as_str() {
                        "op" => op.as_ref().map(|o| super::ex(q, "APP_ONDELOG_OP") == o.0).unwrap_or(false),
                        "30j" => q.start.as_str() >= since30.as_str(),
                        _ => q.start.starts_with(&day),
                    }
            })
            .collect();
        idx.sort_by(|a, b| self.qsos[*a].start.cmp(&self.qsos[*b].start));
        // nouveau QSO : animation pendant une minute
        if let Some(&i) = idx.last() {
            let u = &self.qsos[i].uuid;
            if self.bigmap.last.as_ref().map(|l| &l.0 != u).unwrap_or(true) {
                let first = self.bigmap.last.is_none();
                self.bigmap.last = Some((u.clone(), if first { Instant::now() - Duration::from_secs(120) } else { Instant::now() }));
            }
        }
        let countries: std::collections::HashSet<u32> =
            idx.iter().filter_map(|&i| crate::awards::qso_dxcc(&self.qsos[i])).collect();
        let flags = (self.flags.id(), self.flags.size_vec2());

        // ---- bandeau du haut : heure, compteurs, options
        egui::TopBottomPanel::top("bm_top").frame(egui::Frame::new().fill(theme::PANEL()).inner_margin(10.0)).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(now.format("%H:%M:%S").to_string()).monospace().size(40.0).strong().color(theme::CYAN()));
                ui.vertical(|ui| {
                    ui.label(RichText::new("UTC").strong().color(theme::CYAN()));
                    ui.label(RichText::new(chrono::Local::now().format("%d/%m/%Y · %H:%M").to_string()).color(theme::MUTED()));
                });
                ui.add_space(24.0);
                ui.vertical(|ui| {
                    let title = match (&filtre[..], &op) {
                        ("op", Some(o)) => o.1.clone(),
                        ("30j", _) => crate::i18n::tr("30 derniers jours"),
                        _ => crate::i18n::tr("Aujourd'hui"),
                    };
                    ui.label(RichText::new(title).size(20.0).strong());
                    ui.label(RichText::new(crate::i18n::tr(format!("{} QSO · {} pays", idx.len(), countries.len()))).size(16.0).color(theme::ACCENT()));
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let t = if self.bigmap.full { "Quitter le plein écran (F11)" } else { "Plein écran (F11)" };
                    if ui.button(crate::i18n::tr(t)).clicked() {
                        self.bigmap.full = !self.bigmap.full;
                        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(self.bigmap.full));
                    }
                    changed |= ui.checkbox(&mut s.bigmap_labels, crate::i18n::tr("Indicatifs")).changed();
                    changed |= ui.checkbox(&mut s.bigmap_spots, crate::i18n::tr("Spots")).changed();
                    changed |= ui.checkbox(&mut s.carte_trajets, crate::i18n::tr("Trajets")).changed();
                    let cur = FILTRES.iter().find(|f| f.0 == s.bigmap_filtre).map(|f| f.1).unwrap_or(FILTRES[0].1);
                    egui::ComboBox::from_id_salt("bm_filtre").selected_text(crate::i18n::tr(cur)).width(230.0).show_ui(ui, |ui| {
                        for (k, l) in FILTRES {
                            changed |= ui.selectable_value(&mut s.bigmap_filtre, k.to_string(), crate::i18n::tr(*l)).changed();
                        }
                    });
                });
            });
        });
        if changed {
            s.save();
            *self.shared.settings.write().unwrap() = s.clone();
        }

        // ---- colonne de droite : derniers QSO et alertes DX
        egui::SidePanel::right("bm_side").exact_width(300.0).frame(egui::Frame::new().fill(theme::PANEL()).inner_margin(10.0)).show(ctx, |ui| {
            ui.label(RichText::new(crate::i18n::tr("Derniers QSO")).size(18.0).strong());
            ui.add_space(4.0);
            let fresh = self.bigmap.last.as_ref().map(|l| l.1.elapsed() < Duration::from_secs(60)).unwrap_or(false);
            for (n, &i) in idx.iter().rev().take(12).enumerate() {
                let q = &self.qsos[i];
                ui.horizontal(|ui| {
                    if let Some(e) = dxcc::lookup(&q.call) {
                        draw_flag(ui, flags, e.flag, 18.0);
                    }
                    let col = if n == 0 && fresh { theme::AMBER() } else { theme::TEXT() };
                    ui.label(RichText::new(&q.call).size(20.0).strong().color(col));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(RichText::new(q.start.get(11..16).unwrap_or("")).monospace().color(theme::MUTED()));
                        let [r, g, b] = carte::band_rgb(&q.band);
                        ui.label(RichText::new(format!("{} {}", q.band, q.mode)).color(Color32::from_rgb(r, g, b)));
                    });
                });
                if !q.name.trim().is_empty() || !q.qth.trim().is_empty() {
                    let t = [q.name.trim(), q.qth.trim()].iter().filter(|x| !x.is_empty()).cloned().collect::<Vec<_>>().join(" · ");
                    ui.label(RichText::new(t).small().color(theme::MUTED()));
                }
            }
            if idx.is_empty() {
                ui.label(RichText::new(crate::i18n::tr("Pas encore de QSO.")).color(theme::MUTED()));
            }
            let rules = self.dx_rules();
            if self.dxal.log.iter().any(|a| rules.shows(a)) {
                ui.add_space(10.0);
                ui.separator();
                ui.label(RichText::new(crate::i18n::tr("Alertes DX")).size(18.0).strong());
                let mut tune: Option<crate::spots::Spot> = None;
                for a in self.dxal.log.iter().rev().filter(|a| rules.shows(a)).take(6) {
                    let row = ui
                        .horizontal(|ui| {
                            // textes non sélectionnables : le double-clic va à la ligne
                            ui.style_mut().interaction.selectable_labels = false;
                            ui.label(RichText::new(crate::i18n::tr(a.why.badge())).small().strong().color(a.why.color()));
                            ui.label(RichText::new(&a.spot.call).strong());
                            ui.label(RichText::new(format!("{:.1}", a.spot.hz as f64 / 1000.0)).monospace().color(theme::CYAN()));
                            ui.label(RichText::new(&a.when).small().color(theme::MUTED()));
                        })
                        .response
                        .interact(Sense::click())
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text(crate::i18n::tr("Double-clic : accorder le poste sur cette station"));
                    if row.hovered() {
                        ui.painter().rect_stroke(row.rect.expand(2.0), 4.0, Stroke::new(1.0_f32, theme::CYAN().gamma_multiply(0.5)), egui::StrokeKind::Outside);
                    }
                    if row.double_clicked() {
                        tune = Some(a.spot.clone());
                    }
                }
                if let Some(sp) = tune {
                    self.tune_to_spot(&sp);
                }
            }
        });

        // ---- la carte
        let spots: Vec<MapSpot> = if s.bigmap_spots {
            let list: Vec<crate::spots::Spot> = {
                let g = self.spots.state.lock().unwrap();
                g.lists.values().flatten().cloned().collect()
            };
            let rules = self.dx_rules();
            list.iter()
                .filter_map(|sp| {
                    let pos = self.spot_pos(sp)?;
                    let band = bands::band_for(sp.hz as f64 / 1e6).unwrap_or("").to_string();
                    Some((sp, pos, band))
                })
                .collect::<Vec<_>>()
                .into_iter()
                .map(|(sp, pos, band)| MapSpot { pos, call: sp.call.clone(), band, why: self.dxal.badge(sp, &self.qsos, &rules), spot: sp.clone() })
                .collect()
        } else {
            vec![]
        };
        let home = self.carte_home();
        egui::CentralPanel::default().frame(egui::Frame::new().fill(theme::BG())).show(ctx, |ui| {
            let (resp, painter) = ui.allocate_painter(ui.available_size(), Sense::click_and_drag());
            let r = resp.rect;
            if resp.hovered() {
                let dy = ui.input(|i| i.smooth_scroll_delta.y);
                if dy != 0.0 {
                    let before = Proj::new(r, self.bigmap.zoom, &mut self.bigmap.center);
                    let hp = resp.hover_pos().unwrap_or(r.center());
                    let ll = before.latlon(hp);
                    self.bigmap.zoom = (self.bigmap.zoom * (dy / 300.0).exp()).clamp(1.0, 24.0);
                    let after = Proj::new(r, self.bigmap.zoom, &mut self.bigmap.center);
                    let ll2 = after.latlon(hp);
                    self.bigmap.center.0 += ll.0 - ll2.0;
                    self.bigmap.center.1 += ll.1 - ll2.1;
                }
            }
            if resp.dragged() {
                let p = Proj::new(r, self.bigmap.zoom, &mut self.bigmap.center);
                let d = resp.drag_delta();
                self.bigmap.center.1 -= (d.x / p.ww) as f64 * 360.0;
                self.bigmap.center.0 += (d.y / p.wh) as f64 * 180.0;
            }
            let pr = Proj::new(r, self.bigmap.zoom, &mut self.bigmap.center);
            // spot sous le pointeur (le plus proche, à 12 px près)
            let near_spot = |p: Pos2| {
                spots
                    .iter()
                    .map(|sp| (pr.pos(sp.pos.0, sp.pos.1).distance(p), sp))
                    .filter(|(d, _)| *d < 12.0)
                    .min_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal))
                    .map(|(_, sp)| sp.spot.clone())
            };
            let hover_spot = resp.hover_pos().and_then(near_spot);
            if let Some(sp) = &hover_spot {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                resp.clone().on_hover_text(crate::i18n::tr(format!("{} · {} kHz · {}\nDouble-clic : accorder le poste", sp.call, format!("{:.1}", sp.hz as f64 / 1000.0).replace('.', crate::i18n::comma()), sp.mode)));
            }
            let mut tune_spot: Option<crate::spots::Spot> = None;
            if resp.double_clicked() {
                match resp.interact_pointer_pos().and_then(near_spot) {
                    Some(sp) => tune_spot = Some(sp),
                    None => self.bigmap.zoom = 1.0,
                }
            }
            let painter = painter.with_clip_rect(r);
            self.paint_base(&painter, &pr, r);
            let path = |pts: &[(f64, f64)], stroke: Stroke| {
                for seg in carte::split_dateline(pts) {
                    let v: Vec<Pos2> = seg.iter().map(|&(la, lo)| pr.pos(la, lo)).collect();
                    if v.len() > 1 {
                        painter.add(egui::Shape::line(v, stroke));
                    }
                }
            };
            // spots : triangles, cerclés de la couleur de l'alerte
            for sp in &spots {
                let c = pr.pos(sp.pos.0, sp.pos.1);
                let [r_, g, b] = carte::band_rgb(&sp.band);
                let col = Color32::from_rgb(r_, g, b);
                let t = 6.0;
                painter.add(egui::Shape::convex_polygon(
                    vec![c + Vec2::new(0.0, -t), c + Vec2::new(t * 0.9, t * 0.6), c + Vec2::new(-t * 0.9, t * 0.6)],
                    col.gamma_multiply(0.85),
                    Stroke::new(1.0_f32, Color32::from_black_alpha(180)),
                ));
                if let Some(w) = sp.why {
                    painter.circle_stroke(c, 11.0, Stroke::new(2.0_f32, w.color()));
                }
                if s.bigmap_labels && (sp.why.is_some() || spots.len() <= 60) {
                    painter.text(c + Vec2::new(8.0, -8.0), egui::Align2::LEFT_BOTTOM, &sp.call, egui::FontId::proportional(12.0), theme::TEXT());
                }
            }
            // QSO
            let newest = idx.last().copied();
            for &i in &idx {
                let q = &self.qsos[i];
                let Some(p) = qso_pos(q) else { continue };
                let [r_, g, b] = carte::band_rgb(&q.band);
                if s.carte_trajets {
                    if let Some(h) = crate::solar::grid_to_latlon(&q.my_gridsquare).or(home) {
                        path(&carte::great_circle(h, p, 48), Stroke::new(1.2_f32, Color32::from_rgba_unmultiplied(r_, g, b, 90)));
                    }
                }
                let c = pr.pos(p.0, p.1);
                painter.circle(c, 5.0, Color32::from_rgb(r_, g, b), Stroke::new(1.0_f32, Color32::from_black_alpha(170)));
                if s.bigmap_labels && idx.len() <= 150 {
                    painter.text(c + Vec2::new(7.0, 0.0), egui::Align2::LEFT_CENTER, &q.call, egui::FontId::proportional(13.0), Color32::from_rgb(r_, g, b));
                }
            }
            // dernier QSO : trajet en orange et onde qui s'élargit pendant une minute
            if let (Some(i), Some(h)) = (newest, home) {
                if let Some(p) = qso_pos(&self.qsos[i]) {
                    let age = self.bigmap.last.as_ref().map(|l| l.1.elapsed().as_secs_f32()).unwrap_or(999.0);
                    if age < 60.0 {
                        path(&carte::great_circle(h, p, 128), Stroke::new(3.0_f32, theme::AMBER()));
                        let c = pr.pos(p.0, p.1);
                        let ph = (age % 1.5) / 1.5;
                        painter.circle_stroke(c, 8.0 + ph * 26.0, Stroke::new(3.0_f32, theme::AMBER().gamma_multiply(1.0 - ph)));
                        painter.text(c + Vec2::new(12.0, -12.0), egui::Align2::LEFT_BOTTOM, &self.qsos[i].call, egui::FontId::proportional(22.0), theme::AMBER());
                        ctx.request_repaint_after(Duration::from_millis(40));
                    }
                }
            }
            if let Some(h) = home {
                let c = pr.pos(h.0, h.1);
                painter.circle_filled(c, 6.0, theme::CYAN());
                painter.circle_stroke(c, 11.0, Stroke::new(2.0_f32, theme::CYAN()));
            }
            // légende
            let mut x = r.left() + 10.0;
            let y = r.bottom() - 14.0;
            for b in carte::LEGEND {
                let [r_, g, bl] = carte::band_rgb(b);
                painter.circle_filled(Pos2::new(x + 5.0, y), 5.0, Color32::from_rgb(r_, g, bl));
                let gal = painter.text(Pos2::new(x + 13.0, y), egui::Align2::LEFT_CENTER, *b, egui::FontId::proportional(13.0), theme::TEXT());
                x = gal.right() + 12.0;
            }
            if s.bigmap_spots {
                let t = crate::i18n::tr("● QSO   ▲ spot   ◯ alerte DX");
                painter.text(Pos2::new(x + 12.0, y), egui::Align2::LEFT_CENTER, t, egui::FontId::proportional(13.0), theme::MUTED());
            }
            if let Some(sp) = tune_spot {
                self.tune_to_spot(&sp);
            }
        });
    }
}

//! Fenêtre « Carte des QSO et ligne grise » : carte du monde (Natural Earth), nuit et crépuscules
//! en temps réel, QSO du carnet colorés par bande, trajet orthodromique vers la station en cours.
use super::{carte, theme, App};
use chrono::{Duration as CDuration, Utc};
use eframe::egui::{self, Color32, Pos2, Rect, RichText, Sense, Stroke, Vec2};
use std::time::{Duration, Instant};

const MAP_PNG: &[u8] = include_bytes!("../assets/carte.png");
const NIGHT_W: usize = 720;
const NIGHT_H: usize = 360;
const SEA: Color32 = Color32::from_rgb(10, 34, 66);
const LAND: Color32 = Color32::from_rgb(46, 78, 70);
const BORDER: Color32 = Color32::from_rgb(92, 128, 112);
const NIGHT: [u8; 3] = [0, 4, 16];

pub const FILTRES: &[(&str, &str)] = &[
    ("vue", "QSO affichés dans le carnet (filtre actuel)"),
    ("jour", "QSO d'aujourd'hui"),
    ("30j", "QSO des 30 derniers jours"),
    ("tout", "Tout le carnet"),
    ("aucun", "Aucun QSO (ligne grise seule)"),
];

/// Un point de la carte : un ou plusieurs QSO au même endroit
struct Spot {
    lat: f64,
    lon: f64,
    rgb: [u8; 3],
    from: Option<(f64, f64)>,
    qsos: Vec<usize>,
}

pub struct Carte {
    pub open: bool,
    land: Option<[egui::TextureHandle; 2]>,
    night: Option<egui::TextureHandle>,
    night_at: Option<Instant>,
    sub: (f64, f64),
    spots: Vec<Spot>,
    spots_at: Option<Instant>,
    spots_key: (usize, usize, String),
    zoom: f32,
    center: (f64, f64),
    /// QSO choisi sur la carte (index dans App.qsos)
    pub picked: Option<usize>,
}

impl Default for Carte {
    fn default() -> Self {
        Carte {
            open: false,
            land: None,
            night: None,
            night_at: None,
            sub: (0.0, 0.0),
            spots: vec![],
            spots_at: None,
            spots_key: (0, 0, String::new()),
            zoom: 1.0,
            center: (15.0, 0.0),
            picked: None,
        }
    }
}

fn load_land(ctx: &egui::Context) -> [egui::TextureHandle; 2] {
    let img = image::load_from_memory(MAP_PNG).expect("carte.png").to_luma8();
    let (w, h) = (img.width() as usize, img.height() as usize);
    let half = w / 2;
    let tile = |x0: usize| {
        let mut ci = egui::ColorImage::new([half, h], SEA);
        for y in 0..h {
            for x in 0..half {
                let v = img.as_raw()[y * w + x0 + x];
                ci.pixels[y * half + x] = if v > 200 {
                    LAND
                } else if v > 64 {
                    BORDER
                } else {
                    SEA
                };
            }
        }
        ci
    };
    let o = egui::TextureOptions::LINEAR;
    [ctx.load_texture("carte_o", tile(0), o), ctx.load_texture("carte_e", tile(half), o)]
}

fn night_image(sub: (f64, f64)) -> egui::ColorImage {
    let mut ci = egui::ColorImage::new([NIGHT_W, NIGHT_H], Color32::TRANSPARENT);
    for y in 0..NIGHT_H {
        let lat = 90.0 - (y as f64 + 0.5) * 180.0 / NIGHT_H as f64;
        for x in 0..NIGHT_W {
            let lon = -180.0 + (x as f64 + 0.5) * 360.0 / NIGHT_W as f64;
            let a = carte::night_alpha(carte::elevation(sub, lat, lon)) * 0.82;
            ci.pixels[y * NIGHT_W + x] =
                Color32::from_rgba_unmultiplied(NIGHT[0], NIGHT[1], NIGHT[2], (a * 255.0) as u8);
        }
    }
    ci
}

/// Position d'un QSO : locator s'il est connu, sinon centre du pays DXCC
pub fn qso_pos(q: &crate::db::Qso) -> Option<(f64, f64)> {
    crate::solar::grid_to_latlon(&q.gridsquare)
        .or_else(|| crate::dxcc::lookup(&q.call).and_then(|e| crate::dxcc::position(e.dxcc)))
}

fn hhmm(d: Option<chrono::DateTime<Utc>>) -> String {
    d.map(|d| d.format("%H:%M").to_string()).unwrap_or_else(|| "—".into())
}

/// Projection équirectangulaire de la carte dans le rectangle `r`
pub(crate) struct Proj {
    r: Rect,
    pub ww: f32,
    pub wh: f32,
    center: (f64, f64),
}

impl Proj {
    pub(crate) fn new(r: Rect, zoom: f32, center: &mut (f64, f64)) -> Proj {
        let ww = r.width().min(r.height() * 2.0) * zoom;
        let wh = ww / 2.0;
        // la carte reste dans le cadre
        let half_lon = (r.width() / ww * 180.0).min(180.0) as f64;
        let half_lat = (r.height() / wh * 90.0).min(90.0) as f64;
        center.1 = center.1.clamp(-180.0 + half_lon, 180.0 - half_lon);
        center.0 = center.0.clamp(-90.0 + half_lat, 90.0 - half_lat);
        Proj { r, ww, wh, center: *center }
    }
    pub(crate) fn pos(&self, lat: f64, lon: f64) -> Pos2 {
        Pos2::new(
            self.r.center().x + ((lon - self.center.1) / 360.0) as f32 * self.ww,
            self.r.center().y - ((lat - self.center.0) / 180.0) as f32 * self.wh,
        )
    }
    pub(crate) fn latlon(&self, p: Pos2) -> (f64, f64) {
        (
            self.center.0 - ((p.y - self.r.center().y) / self.wh) as f64 * 180.0,
            self.center.1 + ((p.x - self.r.center().x) / self.ww) as f64 * 360.0,
        )
    }
    pub(crate) fn world(&self, lon0: f64, lon1: f64) -> Rect {
        Rect::from_min_max(self.pos(90.0, lon0), self.pos(-90.0, lon1))
    }
}

impl App {
    pub(crate) fn carte_home(&self) -> Option<(f64, f64)> {
        let g = self.active_profile().map(|p| p.my_gridsquare.clone()).unwrap_or_default();
        crate::solar::grid_to_latlon(&g)
    }

    fn carte_spots(&mut self) {
        let s = self.shared.settings();
        let key = (self.qsos.len(), self.view.len(), s.carte_filtre.clone());
        let fresh = self.carte.spots_at.map(|t| t.elapsed() < Duration::from_secs(2)).unwrap_or(false);
        if fresh && key == self.carte.spots_key {
            return;
        }
        self.carte.spots_key = key;
        self.carte.spots_at = Some(Instant::now());
        let now = Utc::now();
        let day = now.format("%Y-%m-%d").to_string();
        let since30 = (now - CDuration::days(30)).format("%Y-%m-%d").to_string();
        let idx: Vec<usize> = match s.carte_filtre.as_str() {
            "aucun" => vec![],
            "vue" => self.view.clone(),
            f => (0..self.qsos.len())
                .filter(|&i| {
                    let q = &self.qsos[i];
                    !q.deleted
                        && match f {
                            "jour" => q.start.starts_with(&day),
                            "30j" => q.start.as_str() >= since30.as_str(),
                            _ => true,
                        }
                })
                .collect(),
        };
        let home = self.carte_home();
        let mut spots: Vec<Spot> = vec![];
        let mut at: std::collections::HashMap<(i32, i32, String), usize> = Default::default();
        for i in idx {
            let q = &self.qsos[i];
            let Some((lat, lon)) = qso_pos(q) else { continue };
            let k = ((lat * 10.0).round() as i32, (lon * 10.0).round() as i32, q.band.to_lowercase());
            if let Some(&j) = at.get(&k) {
                spots[j].qsos.push(i);
                continue;
            }
            at.insert(k, spots.len());
            spots.push(Spot {
                lat,
                lon,
                rgb: carte::band_rgb(&q.band),
                from: crate::solar::grid_to_latlon(&q.my_gridsquare).or(home),
                qsos: vec![i],
            });
        }
        self.carte.spots = spots;
    }

    /// Fond de carte et nuit (recalculée chaque minute)
    pub(crate) fn carte_textures(&mut self, ctx: &egui::Context) {
        if self.carte.land.is_none() {
            self.carte.land = Some(load_land(ctx));
        }
        let stale = self.carte.night_at.map(|t| t.elapsed() > Duration::from_secs(60)).unwrap_or(true);
        if stale {
            self.carte.sub = crate::solar::subsolar(Utc::now());
            let ci = night_image(self.carte.sub);
            match &mut self.carte.night {
                Some(t) => t.set(ci, egui::TextureOptions::LINEAR),
                None => self.carte.night = Some(ctx.load_texture("nuit", ci, egui::TextureOptions::LINEAR)),
            }
            self.carte.night_at = Some(Instant::now());
        }
    }

    /// Dessine terres, quadrillage, nuit et soleil
    pub(crate) fn paint_base(&self, painter: &egui::Painter, pr: &Proj, r: Rect) {
        painter.rect_filled(r, 0.0, theme::BG());
        let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
        if let Some([w, e]) = &self.carte.land {
            painter.image(w.id(), pr.world(-180.0, 0.0), uv, Color32::WHITE);
            painter.image(e.id(), pr.world(0.0, 180.0), uv, Color32::WHITE);
        }
        // quadrillage tous les 30°
        let grid = Stroke::new(0.5_f32, Color32::from_rgba_unmultiplied(160, 190, 225, 28));
        for k in -5..=5 {
            let x = pr.pos(0.0, k as f64 * 30.0).x;
            painter.line_segment([Pos2::new(x, pr.pos(90.0, 0.0).y), Pos2::new(x, pr.pos(-90.0, 0.0).y)], grid);
        }
        for k in -2..=2 {
            let y = pr.pos(k as f64 * 30.0, 0.0).y;
            painter.line_segment([Pos2::new(pr.pos(0.0, -180.0).x, y), Pos2::new(pr.pos(0.0, 180.0).x, y)], grid);
        }
        if let Some(n) = &self.carte.night {
            painter.image(n.id(), pr.world(-180.0, 180.0), uv, Color32::WHITE);
        }
        // soleil
        let sp = pr.pos(self.carte.sub.0, self.carte.sub.1);
        painter.circle_filled(sp, 6.0, theme::AMBER());
        for k in 0..8 {
            let a = k as f32 * std::f32::consts::FRAC_PI_4;
            let d = Vec2::new(a.cos(), a.sin());
            painter.line_segment([sp + d * 9.0, sp + d * 14.0], Stroke::new(1.5_f32, theme::AMBER()));
        }
    }

    pub(crate) fn carte_window(&mut self, ctx: &egui::Context) {
        if !self.carte.open {
            return;
        }
        self.carte_textures(ctx);
        ctx.request_repaint_after(Duration::from_secs(30));
        self.carte_spots();
        let mut open = true;
        egui::Window::new(crate::i18n::tr("🗺 Carte des QSO et ligne grise"))
            .open(&mut open)
            .default_size([1000.0, 620.0])
            .min_width(560.0)
            .resizable(true)
            .default_rect(crate::theme::full_rect()).show(ctx, |ui| {
            ui.set_min_height(crate::theme::full_rect().height() - 70.0);
            self.carte_ui(ui)
        });
        self.carte.open = open;
    }

    fn carte_ui(&mut self, ui: &mut egui::Ui) {
        let mut s = self.shared.settings();
        let mut changed = false;
        ui.horizontal(|ui| {
            ui.label(crate::i18n::tr("Afficher :"));
            let cur = FILTRES.iter().find(|f| f.0 == s.carte_filtre).map(|f| f.1).unwrap_or(FILTRES[0].1);
            egui::ComboBox::from_id_salt("carte_filtre").selected_text(crate::i18n::tr(cur)).width(270.0).show_ui(ui, |ui| {
                for (k, l) in FILTRES {
                    changed |= ui.selectable_value(&mut s.carte_filtre, k.to_string(), crate::i18n::tr(*l)).changed();
                }
            });
            changed |= ui.checkbox(&mut s.carte_trajets, crate::i18n::tr("Tracer les trajets")).changed();
            let n: usize = self.carte.spots.iter().map(|p| p.qsos.len()).sum();
            ui.label(RichText::new(crate::i18n::tr(format!("{n} QSO placés"))).color(theme::MUTED()));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button(crate::i18n::tr("Monde entier")).clicked() {
                    self.carte.zoom = 1.0;
                    self.carte.center = (15.0, 0.0);
                }
                ui.label(RichText::new(crate::i18n::tr(Utc::now().format("%H:%M UTC").to_string())).strong().color(theme::CYAN()));
            });
        });
        if changed {
            s.save();
            *self.shared.settings.write().unwrap() = s.clone();
            self.carte.spots_at = None;
            self.carte_spots();
        }

        let info_h = 54.0;
        let size = Vec2::new(ui.available_width(), (ui.available_height() - info_h).max(200.0));
        let (resp, painter) = ui.allocate_painter(size, Sense::click_and_drag());
        let r = resp.rect;
        // zoom à la molette autour du pointeur, déplacement à la souris
        if resp.hovered() {
            // les bulles d'aide n'apparaissent qu'après un instant d'immobilité : redessiner
            ui.ctx().request_repaint_after(Duration::from_millis(150));
            let dy = ui.input(|i| i.smooth_scroll_delta.y);
            if dy != 0.0 {
                let before = Proj::new(r, self.carte.zoom, &mut self.carte.center);
                let hp = resp.hover_pos().unwrap_or(r.center());
                let ll = before.latlon(hp);
                self.carte.zoom = (self.carte.zoom * (dy / 300.0).exp()).clamp(1.0, 24.0);
                let after = Proj::new(r, self.carte.zoom, &mut self.carte.center);
                let ll2 = after.latlon(hp);
                self.carte.center.0 += ll.0 - ll2.0;
                self.carte.center.1 += ll.1 - ll2.1;
            }
        }
        if resp.dragged() {
            let p = Proj::new(r, self.carte.zoom, &mut self.carte.center);
            let d = resp.drag_delta();
            self.carte.center.1 -= (d.x / p.ww) as f64 * 360.0;
            self.carte.center.0 += (d.y / p.wh) as f64 * 180.0;
        }
        if resp.double_clicked() {
            self.carte.zoom = 1.0;
        }
        let pr = Proj::new(r, self.carte.zoom, &mut self.carte.center);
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
        if s.carte_trajets && self.carte.spots.len() <= 1500 {
            for p in &self.carte.spots {
                if let Some(f) = p.from {
                    let [r_, g, b] = p.rgb;
                    path(&carte::great_circle(f, (p.lat, p.lon), 48), Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(r_, g, b, 70)));
                }
            }
        }
        // QSO
        let hover = resp.hover_pos();
        let mut near: Option<(f32, usize)> = None;
        for (i, p) in self.carte.spots.iter().enumerate() {
            let c = pr.pos(p.lat, p.lon);
            if !r.expand(6.0).contains(c) {
                continue;
            }
            let [r_, g, b] = p.rgb;
            let rad = if p.qsos.len() > 1 { 4.5 } else { 3.5 };
            painter.circle(c, rad, Color32::from_rgb(r_, g, b), Stroke::new(1.0_f32, Color32::from_black_alpha(160)));
            if let Some(h) = hover {
                let d = h.distance(c);
                if d < 8.0 && near.map(|n| d < n.0).unwrap_or(true) {
                    near = Some((d, i));
                }
            }
        }
        // station
        let home = self.carte_home();
        if let Some(h) = home {
            let c = pr.pos(h.0, h.1);
            painter.circle_filled(c, 5.0, theme::CYAN());
            painter.circle_stroke(c, 9.0, Stroke::new(1.5_f32, theme::CYAN()));
        }
        // cible : QSO choisi sur la carte, sinon indicatif en cours de saisie
        let target: Option<(String, (f64, f64))> = match self.carte.picked.and_then(|i| self.qsos.get(i)) {
            Some(q) => qso_pos(q).map(|p| (q.call.clone(), p)),
            None => {
                let q = &self.form.q;
                if q.call.trim().len() >= 3 {
                    qso_pos(q).map(|p| (q.call.trim().to_uppercase(), p))
                } else {
                    None
                }
            }
        };
        if let (Some(h), Some((_, t))) = (home, &target) {
            path(&carte::great_circle(h, *t, 128), Stroke::new(2.0_f32, theme::AMBER()));
            let c = pr.pos(t.0, t.1);
            painter.circle_stroke(c, 8.0, Stroke::new(2.0_f32, theme::AMBER()));
        }
        // survol et clic
        if let Some((_, i)) = near {
            let p = &self.carte.spots[i];
            let lines: Vec<String> = p
                .qsos
                .iter()
                .rev()
                .take(8)
                .map(|&k| {
                    let q = &self.qsos[k];
                    format!("{}  {}  {}  {}", q.call, crate::st16(&q.start), q.band, q.mode)
                })
                .collect();
            let more = if p.qsos.len() > 8 { format!("\n… et {} autres", p.qsos.len() - 8) } else { String::new() };
            let text = format!("{}{}", lines.join("\n"), more);
            egui::show_tooltip_at_pointer(ui.ctx(), ui.layer_id(), egui::Id::new("carte_tip"), |ui| ui.label(crate::i18n::tr(text)));
            if resp.clicked() {
                let k = *p.qsos.last().unwrap();
                self.carte.picked = Some(k);
                let q = self.qsos[k].clone();
                self.selected.clear();
                self.selected.insert(q.uuid.clone());
            }
        } else if resp.clicked() {
            self.carte.picked = None;
        } else if let Some(h) = hover {
            let (la, lo) = pr.latlon(h);
            if la.abs() <= 90.0 && lo.abs() <= 180.0 {
                let t = format!(
                    "{:.1}° {}  {:.1}° {}  ·  {}",
                    la.abs(),
                    if la >= 0.0 { "N" } else { "S" },
                    lo.abs(),
                    if lo >= 0.0 { "E" } else { "O" },
                    crate::refs::latlon_to_grid(la, lo)
                );
                let gal = painter.layout_no_wrap(t, egui::FontId::monospace(12.0), theme::TEXT());
                let pos = r.right_top() + Vec2::new(-8.0 - gal.size().x, 8.0);
                painter.rect_filled(Rect::from_min_size(pos, gal.size()).expand(4.0), 4.0, Color32::from_black_alpha(160));
                painter.galley(pos, gal, theme::TEXT());
            }
        }
        // légende
        let mut x = r.left() + 8.0;
        let y = r.bottom() - 12.0;
        for b in carte::LEGEND {
            let [r_, g, bl] = carte::band_rgb(b);
            painter.circle_filled(Pos2::new(x + 4.0, y), 4.0, Color32::from_rgb(r_, g, bl));
            let g = painter.text(Pos2::new(x + 11.0, y), egui::Align2::LEFT_CENTER, *b, egui::FontId::proportional(11.0), theme::TEXT());
            x = g.right() + 10.0;
        }

        // informations : soleil chez moi et chez la cible, distance et azimuts
        let now = Utc::now();
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            match home {
                Some(h) => {
                    let (lv, co) = carte::sun_times(h.0, h.1, now);
                    let elev = crate::solar::sun_elevation(h.0, h.1, now);
                    ui.label(RichText::new(crate::i18n::tr("● Ma station")).color(theme::CYAN()).strong());
                    ui.label(crate::i18n::tr(format!(
                        "lever {} · coucher {} UTC · soleil {:+.0}°",
                        hhmm(lv),
                        hhmm(co),
                        elev
                    )));
                }
                None => {
                    ui.label(RichText::new(crate::i18n::tr("Indiquez votre locator dans Station › Profils pour placer votre station.")).color(theme::AMBER()));
                }
            }
            if let Some((call, t)) = &target {
                ui.separator();
                let (lv, co) = carte::sun_times(t.0, t.1, now);
                ui.label(RichText::new(crate::i18n::tr(format!("◯ {call}"))).color(theme::AMBER()).strong());
                let mut txt = format!("lever {} · coucher {} UTC", hhmm(lv), hhmm(co));
                if let Some(h) = home {
                    let az = carte::bearing(h, *t);
                    txt += &format!(
                        " · {:.0} km · azimut {:.0}° (chemin long {:.0}°)",
                        carte::distance_km(h, *t),
                        az,
                        (az + 180.0) % 360.0
                    );
                }
                ui.label(crate::i18n::tr(txt));
                if let Some(h) = home {
                    if self.shared.settings().rot_backend != "none" {
                        let az = carte::bearing(h, *t).round();
                        if crate::rotor_ui::rotate_button(ui, az) {
                            self.rotor.send(crate::rotor::Cmd::Goto(az));
                        }
                    }
                }
            }
        });
        ui.label(
            RichText::new(crate::i18n::tr("Molette : zoom · glisser : déplacer · double-clic : monde entier · clic sur un point : choisir le QSO"))
                .small()
                .color(theme::MUTED()),
        );
    }
}

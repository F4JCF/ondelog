//! Fiche de préparation d'une activation (Opération › Fiche de préparation) : liste du matériel à cocher, carte
//! du parc ou du sommet (OpenStreetMap, gardée en cache pour le terrain), lever et coucher du soleil sur place,
//! propagation et créneaux conseillés par bande, puis une fiche A4 en PDF à imprimer ou à garder sur le téléphone.
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use chrono::{DateTime, Duration, NaiveDate, TimeZone, Utc};
use eframe::egui::{self, RichText};
use image::RgbaImage;
use serde::{Deserialize, Serialize};

use crate::{award, db, qsl, refs, solar, theme};

#[derive(Serialize, Deserialize, Default, Clone)]
#[serde(default)]
pub struct OpPrep {
    /// objets cochés (par leur nom)
    pub checked: Vec<String>,
    pub date: String,
    pub start: String,
    pub end: String,
    pub notes: String,
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct PrepData {
    /// liste de matériel commune à toutes les activations
    pub items: Vec<String>,
    /// préparation de chaque opération (uuid)
    pub ops: BTreeMap<String, OpPrep>,
}

impl Default for PrepData {
    fn default() -> Self {
        PrepData { items: DEFAULT_ITEMS.iter().map(|s| s.to_string()).collect(), ops: BTreeMap::new() }
    }
}

const DEFAULT_ITEMS: &[&str] = &[
    "Poste",
    "Micro / manipulateur",
    "Batterie du poste chargée",
    "Câble d'alimentation et fusible",
    "Antenne",
    "Câble coaxial",
    "Mât, support, haubans, piquets",
    "Boîte d'accord",
    "PC portable chargé",
    "Câble CAT / USB",
    "Souris GPS",
    "Téléphone (partage de connexion) et batterie externe",
    "Casque",
    "Carnet et crayon (secours)",
    "Autorisation / règlement du site",
    "Eau, vêtements, lampe frontale",
    "Trousse de secours",
];

fn path() -> PathBuf {
    crate::settings::data_dir().join("preparation.json")
}

impl PrepData {
    pub fn load() -> PrepData {
        std::fs::read_to_string(path()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    }
    pub fn save(&self) {
        if let Ok(t) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(path(), t);
        }
    }
}

/// Créneau conseillé pour une bande
#[derive(Clone, Debug)]
pub struct Slot {
    pub band: &'static str,
    pub text: String,
    /// 2 : bon, 1 : moyen, 0 : peu probable
    pub quality: u8,
}

fn hm(t: DateTime<Utc>) -> String {
    t.format("%H:%M").to_string()
}

/// Lever, coucher (UTC) et créneaux conseillés par bande, d'après le soleil sur place et l'état des bandes
/// (hamqsl.com) : bandes hautes en milieu de journée, 40 m le matin et en fin de journée, 80 m le soir.
pub fn slots(lat: f64, lon: f64, date: NaiveDate, sol: Option<&solar::Solar>) -> (Option<DateTime<Utc>>, Option<DateTime<Utc>>, Vec<Slot>) {
    let noon = Utc.from_utc_datetime(&date.and_hms_opt(12, 0, 0).unwrap_or_default());
    let (rise, set) = crate::carte::sun_times(lat, lon, noon);
    let cond = |g: &str, t: &str| -> u8 {
        match sol.and_then(|s| s.bands.get(&(g.to_string(), t.to_string()))).map(|x| x.as_str()) {
            Some("Good") => 2,
            Some("Fair") => 1,
            Some("Poor") => 0,
            _ => 1,
        }
    };
    let (Some(r), Some(s)) = (rise, set) else {
        return (rise, set, vec![]);
    };
    let h = Duration::hours;
    let span = |a: DateTime<Utc>, b: DateTime<Utc>| format!("{}–{}", hm(a), hm(b));
    let mut v = vec![];
    let q = cond("12m-10m", "day");
    let short = r + h(3) >= s - h(3);
    v.push(Slot {
        band: "10/12 m",
        text: if q == 0 {
            "peu probable (bandes fermées)".into()
        } else if short {
            format!("vers midi seulement ({} UTC), jours courts", hm(r + (s - r) / 2))
        } else {
            format!("{} UTC", span(r + h(3), s - h(3)))
        },
        quality: if short { q.min(1) } else { q },
    });
    let q = cond("17m-15m", "day");
    v.push(Slot { band: "15/17 m", text: format!("{} UTC", span(r + h(2), s - h(2))), quality: q });
    let q = cond("30m-20m", "day").max(cond("30m-20m", "night"));
    v.push(Slot { band: "20 m", text: format!("{} UTC (DX en fin de journée)", span(r + h(1), s + h(2))), quality: q });
    v.push(Slot { band: "30 m", text: format!("toute la journée, CW et numérique ; meilleur {} et {} UTC", span(r - h(1), r + h(2)), span(s - h(2), s + h(2))), quality: cond("30m-20m", "day") });
    let q = cond("80m-40m", "day").max(cond("80m-40m", "night"));
    v.push(Slot {
        band: "40 m",
        text: format!("{} et {} UTC ; la journée pour les QSO proches (France)", span(r - h(1), r + h(3)), span(s - h(3), s + h(2))),
        quality: q,
    });
    v.push(Slot { band: "80 m", text: format!("à partir de {} UTC (soir et nuit)", hm(s - h(1))), quality: cond("80m-40m", "night") });
    (rise, set, v)
}

// ---------- carte ----------

const TILE: u32 = 256;
const ZOOM: u32 = 12;

fn tile_xy(lat: f64, lon: f64, z: u32) -> (f64, f64) {
    let n = 2f64.powi(z as i32);
    let x = (lon + 180.0) / 360.0 * n;
    let lr = lat.to_radians();
    let y = (1.0 - (lr.tan() + 1.0 / lr.cos()).ln() / std::f64::consts::PI) / 2.0 * n;
    (x, y)
}

fn cache_dir() -> PathBuf {
    let d = crate::settings::data_dir().join("cartes");
    let _ = std::fs::create_dir_all(&d);
    d
}

/// Carte OpenStreetMap 768 × 768 centrée sur le point (zoom 12, environ 25 km de côté) ; tuiles en cache
pub fn osm_map(lat: f64, lon: f64, others: &[(f64, f64)]) -> Result<RgbaImage, String> {
    let (fx, fy) = tile_xy(lat, lon, ZOOM);
    let (cx, cy) = (fx.floor() as i64, fy.floor() as i64);
    let mut big = RgbaImage::new(TILE * 4, TILE * 4);
    let agent = ureq::AgentBuilder::new()
        .timeout(std::time::Duration::from_secs(15))
        .user_agent(&format!("OndeLog/{} (logiciel de log radioamateur)", env!("CARGO_PKG_VERSION")))
        .build();
    let n = 1i64 << ZOOM;
    for dy in -2..2i64 {
        for dx in -2..2i64 {
            let (tx, ty) = ((cx + dx).rem_euclid(n), cy + dy);
            if ty < 0 || ty >= n {
                continue;
            }
            let file = cache_dir().join(format!("{ZOOM}_{tx}_{ty}.png"));
            let bytes = match std::fs::read(&file) {
                Ok(b) => b,
                Err(_) => {
                    let url = format!("https://tile.openstreetmap.org/{ZOOM}/{tx}/{ty}.png");
                    let r = agent.get(&url).call().map_err(|e| format!("tuile OpenStreetMap : {e}"))?;
                    let mut b = vec![];
                    std::io::Read::read_to_end(&mut r.into_reader(), &mut b).map_err(|e| e.to_string())?;
                    let _ = std::fs::write(&file, &b);
                    b
                }
            };
            let t = image::load_from_memory(&bytes).map_err(|e| e.to_string())?.to_rgba8();
            image::imageops::overlay(&mut big, &t, ((dx + 2) * TILE as i64) as i64, ((dy + 2) * TILE as i64) as i64);
        }
    }
    // recadrage centré sur le point
    let px = ((fx - (cx - 2) as f64) * TILE as f64) as i64;
    let py = ((fy - (cy - 2) as f64) * TILE as f64) as i64;
    let size = 768i64;
    let x0 = (px - size / 2).clamp(0, (TILE * 4) as i64 - size);
    let y0 = (py - size / 2).clamp(0, (TILE * 4) as i64 - size);
    let mut img = image::imageops::crop_imm(&big, x0 as u32, y0 as u32, size as u32, size as u32).to_image();
    let to_px = |la: f64, lo: f64| {
        let (x, y) = tile_xy(la, lo, ZOOM);
        (((x - (cx - 2) as f64) * TILE as f64) as f32 - x0 as f32, ((y - (cy - 2) as f64) * TILE as f64) as f32 - y0 as f32)
    };
    for (la, lo) in others {
        let (x, y) = to_px(*la, *lo);
        award::disc(&mut img, x, y, 9.0, 0.0, [30, 90, 200, 230]);
        award::disc(&mut img, x, y, 4.0, 0.0, [255, 255, 255, 255]);
    }
    let (x, y) = to_px(lat, lon);
    award::disc(&mut img, x, y, 14.0, 0.0, [220, 30, 20, 240]);
    award::disc(&mut img, x, y, 6.0, 0.0, [255, 255, 255, 255]);
    let f = qsl::font(false);
    award::rect(&mut img, 0.0, 744.0, 768.0, 768.0, [255, 255, 255, 200]);
    qsl::draw_line(&mut img, &f, 15.0, 8.0, 748.0, "© les contributeurs d'OpenStreetMap", [40, 40, 40, 255], false);
    Ok(img)
}

/// Carte de secours sans internet : la région autour du point sur le fond mondial du logiciel
pub fn world_map(lat: f64, lon: f64) -> RgbaImage {
    static MAP: &[u8] = include_bytes!("../assets/carte.png");
    let w = image::load_from_memory(MAP).map(|i| i.to_luma8()).unwrap_or_else(|_| image::GrayImage::new(4096, 2048));
    let (ww, wh) = (w.width() as f64, w.height() as f64);
    let span = 8.0; // degrés de côté
    let size = 768u32;
    let mut img = RgbaImage::new(size, size);
    for y in 0..size {
        for x in 0..size {
            let lo = lon - span / 2.0 + span * x as f64 / size as f64;
            let la = lat + span / 2.0 - span * y as f64 / size as f64;
            let sx = (((lo + 180.0) / 360.0 * ww) as i64).rem_euclid(ww as i64) as u32;
            let sy = (((90.0 - la) / 180.0 * wh) as i64).clamp(0, wh as i64 - 1) as u32;
            let v = w.get_pixel(sx, sy).0[0];
            let c = if v > 200 {
                [232, 228, 214, 255]
            } else if v > 64 {
                [150, 150, 150, 255]
            } else {
                [190, 215, 240, 255]
            };
            img.put_pixel(x, y, image::Rgba(c));
        }
    }
    award::disc(&mut img, size as f32 / 2.0, size as f32 / 2.0, 12.0, 0.0, [220, 30, 20, 240]);
    award::disc(&mut img, size as f32 / 2.0, size as f32 / 2.0, 5.0, 0.0, [255, 255, 255, 255]);
    img
}

// ---------- fiche A4 ----------

pub struct Sheet<'a> {
    pub op: &'a db::Operation,
    pub ref_info: Option<&'a refs::RefInfo>,
    pub prep: &'a OpPrep,
    pub items: &'a [String],
    pub map: Option<&'a RgbaImage>,
    pub rise_set: (Option<DateTime<Utc>>, Option<DateTime<Utc>>),
    pub slots: &'a [Slot],
    pub solar_line: String,
    pub threshold: u32,
    pub nearby: &'a [(refs::RefInfo, f64)],
}

/// Fiche A4 portrait à 150 dpi (1240 × 1754)
pub fn render(s: &Sheet) -> RgbaImage {
    let (w, h) = (1240u32, 1754u32);
    let mut img = RgbaImage::from_pixel(w, h, image::Rgba([255, 255, 255, 255]));
    let f = qsl::font(false);
    let black = [0, 0, 0, 255];
    let grey = [90, 90, 90, 255];
    let blue = [20, 70, 160, 255];
    let m = 70.0;
    let mut y = 60.0;
    let line = |img: &mut RgbaImage, y: &mut f32, px: f32, t: &str, c: [u8; 4], bold: bool| {
        for l in award::wrap(t, px, w as f32 - 2.0 * m) {
            qsl::draw_line(img, &f, px, m, *y, &l, c, bold);
            *y += px * 1.35;
        }
    };
    let title = format!("{} {} — {}", s.op.program, s.op.refs, s.op.station_callsign.to_uppercase());
    line(&mut img, &mut y, 44.0, &title, blue, true);
    if let Some(r) = s.ref_info {
        line(&mut img, &mut y, 26.0, &r.name, black, false);
    }
    let mut info = vec![];
    if !s.prep.date.is_empty() {
        info.push(format!("Date : {}", s.prep.date));
    }
    if !s.prep.start.is_empty() || !s.prep.end.is_empty() {
        info.push(format!("prévu {} – {} UTC", s.prep.start, s.prep.end));
    }
    if !s.op.my_gridsquare.is_empty() {
        info.push(format!("locator {}", s.op.my_gridsquare));
    }
    if s.threshold > 0 {
        info.push(format!("{} QSO pour valider", s.threshold));
    }
    line(&mut img, &mut y, 22.0, &info.join("   ·   "), grey, false);
    y += 10.0;
    award::rect(&mut img, m, y, w as f32 - m, y + 3.0, blue);
    y += 20.0;
    // colonne gauche : matériel ; colonne droite : carte
    let col2 = 640.0;
    let top = y;
    qsl::draw_line(&mut img, &f, 26.0, m, y, "Matériel", blue, true);
    y += 40.0;
    for it in s.items {
        let done = s.prep.checked.contains(it);
        award::frame(&mut img, m, y + 3.0, m + 22.0, y + 25.0, 2.0, black);
        if done {
            qsl::draw_line(&mut img, &f, 22.0, m + 4.0, y + 1.0, "X", black, true);
        }
        for (i, l) in award::wrap(it, 21.0, col2 - m - 60.0).iter().enumerate() {
            qsl::draw_line(&mut img, &f, 21.0, m + 34.0, y + i as f32 * 26.0, l, black, false);
            if i > 0 {
                y += 26.0;
            }
        }
        y += 34.0;
    }
    if let Some(map) = s.map {
        let small = image::imageops::resize(map, 530, 530, image::imageops::FilterType::Triangle);
        image::imageops::overlay(&mut img, &small, col2 as i64, top as i64);
        award::frame(&mut img, col2, top, col2 + 530.0, top + 530.0, 2.0, grey);
        let mut ny = top + 545.0;
        if !s.nearby.is_empty() {
            qsl::draw_line(&mut img, &f, 20.0, col2, ny, "Références voisines (2-fer possible) :", blue, true);
            ny += 28.0;
            for (r, d) in s.nearby.iter().take(5) {
                qsl::draw_line(&mut img, &f, 18.0, col2, ny, &format!("{} {} · {:.1} km", r.reference, r.name, d), black, false);
                ny += 24.0;
            }
        }
        y = y.max(ny);
    }
    y += 20.0;
    award::rect(&mut img, m, y, w as f32 - m, y + 3.0, blue);
    y += 20.0;
    qsl::draw_line(&mut img, &f, 26.0, m, y, "Propagation et créneaux conseillés", blue, true);
    y += 42.0;
    if let (Some(r), Some(st)) = s.rise_set {
        line(&mut img, &mut y, 22.0, &format!("Soleil sur place : lever {} UTC, coucher {} UTC", hm(r), hm(st)), black, false);
    }
    if !s.solar_line.is_empty() {
        line(&mut img, &mut y, 20.0, &s.solar_line, grey, false);
    }
    y += 6.0;
    for sl in s.slots {
        let c = match sl.quality {
            2 => [0, 120, 0, 255],
            1 => [160, 100, 0, 255],
            _ => [180, 0, 0, 255],
        };
        award::disc(&mut img, m + 8.0, y + 13.0, 7.0, 0.0, c);
        qsl::draw_line(&mut img, &f, 21.0, m + 26.0, y, sl.band, black, true);
        for l in award::wrap(&sl.text, 21.0, w as f32 - 2.0 * m - 140.0) {
            qsl::draw_line(&mut img, &f, 21.0, m + 140.0, y, &l, black, false);
            y += 28.0;
        }
    }
    if !s.prep.notes.trim().is_empty() {
        y += 16.0;
        qsl::draw_line(&mut img, &f, 24.0, m, y, "Notes", blue, true);
        y += 36.0;
        line(&mut img, &mut y, 21.0, s.prep.notes.trim(), black, false);
    }
    qsl::draw_line(
        &mut img,
        &f,
        16.0,
        m,
        h as f32 - 50.0,
        &format!("Fiche préparée avec OndeLog le {} · propagation : hamqsl.com (N0NBH), à confirmer le jour même", Utc::now().format("%d/%m/%Y")),
        grey,
        false,
    );
    img
}

// ---------- fenêtre ----------

#[derive(Default)]
pub struct PrepUi {
    pub open: bool,
    data: Option<PrepData>,
    new_item: String,
    /// carte : (référence, image, texture, venant d'OpenStreetMap)
    map: Option<(String, RgbaImage, egui::TextureHandle, bool)>,
    map_job: Option<Arc<Mutex<Option<Result<RgbaImage, String>>>>>,
    map_msg: String,
}

impl super::App {
    pub(crate) fn prep_window(&mut self, ctx: &egui::Context) {
        if !self.prep.open {
            return;
        }
        let Some(op) = self.active_op().cloned() else {
            let mut open = true;
            egui::Window::new(crate::i18n::tr("📋 Fiche de préparation")).open(&mut open).default_rect(crate::theme::full_rect()).show(ctx, |ui| {
            ui.set_min_height(crate::theme::full_rect().height() - 70.0);
                ui.label(crate::i18n::tr("Créez ou choisissez d'abord l'activation (menu Opération), puis rouvrez la fiche."));
            });
            self.prep.open = open;
            return;
        };
        let data = self.prep.data.get_or_insert_with(PrepData::load);
        let mut p = data.ops.get(&op.uuid).cloned().unwrap_or_else(|| OpPrep { date: op.date.clone(), ..Default::default() });
        let first_ref = op.refs.split(',').next().unwrap_or("").trim().to_string();
        let ref_info = self.refdb.as_ref().and_then(|db| db.find(&op.program, &first_ref));
        let pos = ref_info
            .as_ref()
            .and_then(|r| r.lat.zip(r.lon))
            .or_else(|| solar::grid_to_latlon(&op.my_gridsquare));
        let nearby: Vec<(refs::RefInfo, f64)> = match (pos, self.refdb.as_ref()) {
            (Some((la, lo)), Some(db)) => db.nearest(la, lo, 8).into_iter().filter(|(r, d)| r.reference != first_ref && *d < 20.0).collect(),
            _ => vec![],
        };
        // carte : résultat du téléchargement
        let done = self.prep.map_job.as_ref().and_then(|job| job.lock().unwrap().take());
        {
            if let Some(r) = done {
                match r {
                    Ok(img) => {
                        let ci = egui::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw());
                        let tex = ctx.load_texture("prep_map", ci, egui::TextureOptions::LINEAR);
                        self.prep.map = Some((first_ref.clone(), img, tex, true));
                        self.prep.map_msg.clear();
                    }
                    Err(e) => self.prep.map_msg = format!("Carte OpenStreetMap indisponible ({e}) : carte simplifiée."),
                }
                self.prep.map_job = None;
            }
        }
        if let Some((la, lo)) = pos {
            if self.prep.map.as_ref().map(|m| m.0 != first_ref).unwrap_or(true) && self.prep.map_job.is_none() {
                // tuiles déjà en cache : carte détaillée tout de suite ; sinon carte simplifiée en attendant
                let others: Vec<(f64, f64)> = nearby.iter().filter_map(|(r, _)| r.lat.zip(r.lon)).collect();
                let (img, osm) = match cached_osm(la, lo, &others) {
                    Some(i) => (i, true),
                    None => (world_map(la, lo), false),
                };
                let ci = egui::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw());
                let tex = ctx.load_texture("prep_map", ci, egui::TextureOptions::LINEAR);
                self.prep.map = Some((first_ref.clone(), img, tex, osm));
            }
        }
        let sol = self.shared.status.lock().unwrap().solar.clone();
        let date = NaiveDate::parse_from_str(&p.date, "%Y-%m-%d").unwrap_or_else(|_| Utc::now().date_naive());
        let (rise, set, sl) = match pos {
            Some((la, lo)) => slots(la, lo, date, sol.as_ref()),
            None => (None, None, vec![]),
        };
        let solar_line = sol
            .as_ref()
            .map(|s| format!("Aujourd'hui : flux solaire {}, indice K {}, indice A {} (hamqsl.com, mis à jour {})", s.sfi, s.k, s.a, s.updated))
            .unwrap_or_default();
        let threshold = refs::program(&op.program).map(|x| x.threshold).unwrap_or(0) as u32;
        let mut open = true;
        let mut pdf = false;
        let mut fetch = false;
        let mut items = data.items.clone();
        let mut items_changed = false;
        egui::Window::new(crate::i18n::tr("📋 Fiche de préparation"))
            .id(egui::Id::new("prep_win"))
            .open(&mut open)
            .default_size([860.0, 640.0])
            .default_rect(crate::theme::full_rect()).show(ctx, |ui| {
            ui.set_min_height(crate::theme::full_rect().height() - 70.0);
              egui::ScrollArea::vertical().id_salt("prep_scroll").show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(format!("{} {} — {}", op.program, op.refs, op.station_callsign.to_uppercase())).size(18.0).strong());
                    if let Some(r) = &ref_info {
                        ui.label(RichText::new(&r.name).color(theme::MUTED()));
                    }
                });
                ui.horizontal(|ui| {
                    ui.label(crate::i18n::tr("Date"));
                    ui.add(egui::TextEdit::singleline(&mut p.date).desired_width(95.0));
                    ui.label(crate::i18n::tr("de"));
                    ui.add(egui::TextEdit::singleline(&mut p.start).hint_text("HH:MM").desired_width(55.0));
                    ui.label(crate::i18n::tr("à"));
                    ui.add(egui::TextEdit::singleline(&mut p.end).hint_text("HH:MM").desired_width(55.0));
                    ui.label("UTC");
                    if threshold > 0 {
                        ui.label(RichText::new(crate::i18n::tr(format!("· {threshold} QSO pour valider"))).color(theme::MUTED()));
                    }
                });
                ui.separator();
                ui.columns(2, |cols| {
                    let ui = &mut cols[0];
                    theme::section(ui, "Matériel");
                    egui::ScrollArea::vertical().id_salt("prep_items").max_height(330.0).show(ui, |ui| {
                        let mut remove = None;
                        for (i, it) in items.iter().enumerate() {
                            ui.horizontal(|ui| {
                                let mut on = p.checked.contains(it);
                                if ui.checkbox(&mut on, crate::i18n::tr(it)).changed() {
                                    if on {
                                        p.checked.push(it.clone());
                                    } else {
                                        p.checked.retain(|x| x != it);
                                    }
                                }
                                if ui.small_button("✖").on_hover_text(crate::i18n::tr("Retirer de la liste")).clicked() {
                                    remove = Some(i);
                                }
                            });
                        }
                        if let Some(i) = remove {
                            items.remove(i);
                            items_changed = true;
                        }
                    });
                    ui.horizontal(|ui| {
                        let r = ui.add(egui::TextEdit::singleline(&mut self.prep.new_item).hint_text(crate::i18n::tr("ajouter un objet…")).desired_width(200.0));
                        if (ui.button("+").clicked() || (r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)))) && !self.prep.new_item.trim().is_empty() {
                            items.push(self.prep.new_item.trim().to_string());
                            self.prep.new_item.clear();
                            items_changed = true;
                        }
                    });
                    ui.label(RichText::new(crate::i18n::tr(format!("{} / {} prêts", p.checked.iter().filter(|c| items.contains(c)).count(), items.len()))).small().color(theme::MUTED()));
                    ui.add_space(6.0);
                    theme::section(ui, "Notes");
                    ui.add(egui::TextEdit::multiline(&mut p.notes).desired_rows(3).desired_width(f32::INFINITY).hint_text(crate::i18n::tr("accès, parking, fréquences prévues…")));

                    let ui = &mut cols[1];
                    theme::section(ui, "Carte");
                    match &self.prep.map {
                        Some((_, _, tex, osm)) => {
                            ui.add(egui::Image::new((tex.id(), egui::vec2(330.0, 330.0))));
                            ui.horizontal(|ui| {
                                if !osm {
                                    if ui.add_enabled(self.prep.map_job.is_none(), egui::Button::new(crate::i18n::tr("🗺 Télécharger la carte détaillée (OpenStreetMap)"))).clicked() {
                                        fetch = true;
                                    }
                                } else {
                                    ui.label(RichText::new(crate::i18n::tr("© les contributeurs d'OpenStreetMap · gardée pour le terrain")).small().color(theme::MUTED()));
                                }
                                if self.prep.map_job.is_some() {
                                    ui.spinner();
                                }
                            });
                        }
                        None => {
                            ui.label(RichText::new(crate::i18n::tr("Position inconnue : téléchargez la liste du programme (Opération › Données hors ligne) ou indiquez le locator de l'opération.")).color(theme::MUTED()));
                        }
                    }
                    if !self.prep.map_msg.is_empty() {
                        ui.label(RichText::new(crate::i18n::tr(&self.prep.map_msg)).small().color(theme::AMBER()));
                    }
                    if !nearby.is_empty() {
                        ui.label(RichText::new(crate::i18n::tr("Références voisines (2-fer possible) :")).small().strong());
                        for (r, d) in nearby.iter().take(5) {
                            ui.label(RichText::new(format!("{} {} · {:.1} km", r.reference, r.name, d).replace('.', crate::i18n::comma())).small());
                        }
                    }
                });
                ui.separator();
                theme::section(ui, "Propagation et créneaux conseillés");
                if let (Some(r), Some(s)) = (rise, set) {
                    ui.label(crate::i18n::tr(format!("Soleil sur place : lever {} UTC, coucher {} UTC", hm(r), hm(s))));
                }
                if !solar_line.is_empty() {
                    ui.label(RichText::new(crate::i18n::tr(&solar_line)).small().color(theme::MUTED()));
                }
                egui::Grid::new("prep_slots").num_columns(2).striped(true).show(ui, |ui| {
                    for s in &sl {
                        let c = match s.quality {
                            2 => theme::GREEN(),
                            1 => theme::AMBER(),
                            _ => theme::RED(),
                        };
                        ui.label(RichText::new(format!("● {}", s.band)).color(c).strong());
                        ui.label(crate::i18n::tr(&s.text));
                        ui.end_row();
                    }
                });
                ui.separator();
                if ui.add(theme::primary("📄 Fiche A4 (PDF)…")).clicked() {
                    pdf = true;
                }
              });
            });
        let data = self.prep.data.as_mut().unwrap();
        if items_changed {
            data.items = items.clone();
        }
        let changed = data.ops.get(&op.uuid).map(|x| serde_json::to_string(x).ok() != serde_json::to_string(&p).ok()).unwrap_or(true);
        if changed || items_changed {
            data.ops.insert(op.uuid.clone(), p.clone());
            data.save();
        }
        if fetch {
            if let Some((la, lo)) = pos {
                let others: Vec<(f64, f64)> = nearby.iter().filter_map(|(r, _)| r.lat.zip(r.lon)).collect();
                let job = Arc::new(Mutex::new(None));
                let j2 = job.clone();
                let c2 = ctx.clone();
                std::thread::spawn(move || {
                    *j2.lock().unwrap() = Some(osm_map(la, lo, &others));
                    c2.request_repaint();
                });
                self.prep.map_job = Some(job);
            }
        }
        if pdf {
            let name = format!("Preparation_{}.pdf", op.refs.replace([',', '/', ' '], "_"));
            if let Some(path) = rfd::FileDialog::new().set_file_name(&name).add_filter("PDF", &["pdf"]).save_file() {
                let map = self.prep.map.as_ref().map(|m| &m.1);
                let sheet = Sheet {
                    op: &op,
                    ref_info: ref_info.as_ref(),
                    prep: &p,
                    items: &items,
                    map,
                    rise_set: (rise, set),
                    slots: &sl,
                    solar_line,
                    threshold,
                    nearby: &nearby,
                };
                let img = render(&sheet);
                match award::pdf_sized(&[img], &path, 595.28, 841.89) {
                    Ok(()) => {
                        qsl::open_file(&path);
                        self.toast("Fiche de préparation enregistrée");
                    }
                    Err(e) => self.toast(format!("Erreur : {e}")),
                }
            }
        }
        self.prep.open = open;
    }
}

/// Carte détaillée si toutes ses tuiles sont déjà en cache (pas de réseau)
fn cached_osm(lat: f64, lon: f64, others: &[(f64, f64)]) -> Option<RgbaImage> {
    let (fx, fy) = tile_xy(lat, lon, ZOOM);
    let (cx, cy) = (fx.floor() as i64, fy.floor() as i64);
    let n = 1i64 << ZOOM;
    for dy in -2..2i64 {
        for dx in -2..2i64 {
            let (tx, ty) = ((cx + dx).rem_euclid(n), cy + dy);
            if !cache_dir().join(format!("{ZOOM}_{tx}_{ty}.png")).exists() {
                return None;
            }
        }
    }
    osm_map(lat, lon, others).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn creneaux_et_fiche() {
        let d = NaiveDate::from_ymd_opt(2026, 6, 21).unwrap();
        let (r, s, v) = slots(43.7, 7.25, d, None);
        let (r, s) = (r.unwrap(), s.unwrap());
        // Nice en juin : lever vers 03:50 UTC, coucher vers 19:15 UTC
        assert!(r.format("%H").to_string() == "03", "{r}");
        assert!(s.format("%H").to_string() == "19", "{s}");
        assert_eq!(v.len(), 6);
        let (x, y) = tile_xy(0.0, 0.0, 1);
        assert!((x - 1.0).abs() < 1e-9 && (y - 1.0).abs() < 1e-9);
        let op = db::Operation { program: "POTA".into(), refs: "FR-2477".into(), station_callsign: "f4jcf/p".into(), ..Default::default() };
        let p = OpPrep { checked: vec!["Poste".into()], ..Default::default() };
        let items: Vec<String> = DEFAULT_ITEMS.iter().map(|s| s.to_string()).collect();
        let map = world_map(43.7, 7.25);
        let img = render(&Sheet {
            op: &op,
            ref_info: None,
            prep: &p,
            items: &items,
            map: Some(&map),
            rise_set: (Some(r), Some(s)),
            slots: &v,
            solar_line: String::new(),
            threshold: 10,
            nearby: &[],
        });
        assert_eq!(img.dimensions(), (1240, 1754));
        if let Ok(p) = std::env::var("ONDELOG_PREP_PNG") {
            img.save(p).unwrap();
        }
    }
}

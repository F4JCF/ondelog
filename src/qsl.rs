//! Cartes QSL personnalisées : modèle (fond, textes, images, tableau des QSO), rendu en image,
//! export PNG (une image par carte) et PDF A4 prêt à imprimer (3 cartes par page).
use crate::db::{Profile, Qso};
use crate::theme;
use ab_glyph::{Font, FontRef, PxScale, ScaleFont};
use eframe::egui::{self, RichText};
use image::{Rgba, RgbaImage};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

const INTER: &[u8] = include_bytes!("../assets/Inter.ttf");
const MONO: &[u8] = include_bytes!("../assets/JetBrainsMono.ttf");

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Item {
    /// "text" ou "image"
    pub kind: String,
    pub text: String,
    pub image: String,
    /// position (fractions de la carte) : point d'ancrage
    pub x: f32,
    pub y: f32,
    /// texte : hauteur en fraction de la hauteur de carte ; image : largeur en fraction de la largeur
    pub size: f32,
    pub color: [u8; 4],
    pub mono: bool,
    pub bold: bool,
    pub shadow: bool,
    /// 0 gauche, 1 centre, 2 droite
    pub align: u8,
}

impl Default for Item {
    fn default() -> Self {
        Item {
            kind: "text".into(),
            text: "Texte".into(),
            image: String::new(),
            x: 0.5,
            y: 0.5,
            size: 0.06,
            color: [255, 255, 255, 255],
            mono: false,
            bold: false,
            shadow: false,
            align: 0,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Table {
    pub visible: bool,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    /// hauteur du texte, fraction de la hauteur de carte
    pub size: f32,
    pub text: [u8; 4],
    pub header: [u8; 4],
    pub fill: [u8; 4],
    pub line: [u8; 4],
}

impl Default for Table {
    fn default() -> Self {
        Table {
            visible: true,
            x: 0.05,
            y: 0.58,
            w: 0.90,
            size: 0.042,
            text: [20, 24, 32, 255],
            header: [255, 255, 255, 255],
            fill: [255, 255, 255, 225],
            line: [40, 70, 120, 255],
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Template {
    pub width_mm: f32,
    pub height_mm: f32,
    pub bg_top: [u8; 3],
    pub bg_bottom: [u8; 3],
    pub bg_image: String,
    /// voile sombre sur la photo de fond (0 à 255) pour garder le texte lisible
    pub bg_veil: u8,
    pub qsos_per_card: usize,
    pub items: Vec<Item>,
    pub table: Table,
}

impl Default for Template {
    fn default() -> Self {
        let t = |text: &str,
                 x: f32,
                 y: f32,
                 size: f32,
                 color: [u8; 4],
                 align: u8,
                 bold: bool,
                 shadow: bool| Item {
            text: text.into(),
            x,
            y,
            size,
            color,
            align,
            bold,
            shadow,
            ..Default::default()
        };
        Template {
            width_mm: 140.0,
            height_mm: 90.0,
            bg_top: [12, 40, 86],
            bg_bottom: [36, 110, 170],
            bg_image: String::new(),
            bg_veil: 70,
            qsos_per_card: 3,
            items: vec![
                t(
                    "{MYCALL}",
                    0.05,
                    0.05,
                    0.22,
                    [255, 214, 90, 255],
                    0,
                    true,
                    true,
                ),
                t(
                    "{MYCITY} · {MYCOUNTRY}",
                    0.055,
                    0.30,
                    0.055,
                    [235, 242, 250, 255],
                    0,
                    false,
                    true,
                ),
                t(
                    "Locator {MYGRID}   ·   CQ {MYCQ}",
                    0.055,
                    0.38,
                    0.045,
                    [200, 220, 240, 255],
                    0,
                    false,
                    true,
                ),
                t(
                    "To Radio",
                    0.95,
                    0.07,
                    0.045,
                    [200, 220, 240, 255],
                    2,
                    false,
                    true,
                ),
                t(
                    "{CALL}",
                    0.95,
                    0.13,
                    0.11,
                    [255, 255, 255, 255],
                    2,
                    true,
                    true,
                ),
                t(
                    "Confirming QSO with you · {MYRIG} {PWR}",
                    0.05,
                    0.50,
                    0.04,
                    [235, 242, 250, 255],
                    0,
                    false,
                    true,
                ),
                t(
                    "{PSE_TNX} QSL · 73 de {OPERATOR}",
                    0.5,
                    0.91,
                    0.045,
                    [255, 255, 255, 255],
                    1,
                    true,
                    true,
                ),
            ],
            table: Table::default(),
        }
    }
}

impl Template {
    pub fn path() -> PathBuf {
        crate::settings::data_dir().join("qsl_modele.json")
    }
    pub fn load() -> Template {
        std::fs::read_to_string(Self::path())
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }
    pub fn save_to(&self, p: &Path) -> std::io::Result<()> {
        std::fs::write(p, serde_json::to_string_pretty(self).unwrap())
    }
    /// Mes modèles enregistrés : data_dir/qsl_modeles/<nom>.json
    pub fn models_dir() -> PathBuf {
        crate::settings::data_dir().join("qsl_modeles")
    }
    pub fn models() -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(Self::models_dir())
            .map(|d| {
                d.filter_map(|e| e.ok())
                    .filter_map(|e| {
                        let p = e.path();
                        (p.extension().map(|x| x == "json").unwrap_or(false))
                            .then(|| p.file_stem().map(|s| s.to_string_lossy().to_string()))
                            .flatten()
                    })
                    .collect()
            })
            .unwrap_or_default();
        v.sort();
        v
    }
    pub fn load_model(name: &str) -> Option<Template> {
        std::fs::read_to_string(Self::models_dir().join(format!("{name}.json")))
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
    }
    pub fn save_model(&self, name: &str) -> std::io::Result<()> {
        std::fs::create_dir_all(Self::models_dir())?;
        self.save_to(&Self::models_dir().join(format!("{name}.json")))
    }
    /// Nom du modèle par défaut
    pub fn default_name() -> Option<String> {
        std::fs::read_to_string(Self::models_dir().join("defaut.txt"))
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty() && Self::models_dir().join(format!("{s}.json")).exists())
    }
    pub fn set_default(name: &str) -> std::io::Result<()> {
        std::fs::create_dir_all(Self::models_dir())?;
        std::fs::write(Self::models_dir().join("defaut.txt"), name)
    }
    /// La carte par défaut, sinon le dernier modèle travaillé
    pub fn default_template() -> Template {
        Self::default_name().and_then(|n| Self::load_model(&n)).unwrap_or_else(Self::load)
    }

    /// taille en pixels à 300 dpi
    pub fn px(&self) -> (u32, u32) {
        (
            (self.width_mm / 25.4 * 300.0).round() as u32,
            (self.height_mm / 25.4 * 300.0).round() as u32,
        )
    }
}

// ---------------------------------------------------------------------------------------------
// Données d'une carte
// ---------------------------------------------------------------------------------------------

fn ex<'a>(q: &'a Qso, k: &str) -> &'a str {
    q.extra.get(k).map(|s| s.as_str()).unwrap_or("")
}

/// Regroupe les QSO par station contactée (et indicatif utilisé), dans l'ordre chronologique.
pub fn cards(qsos: &[Qso], per_card: usize) -> Vec<Vec<Qso>> {
    let mut list: Vec<Qso> = qsos.to_vec();
    // F4XXX, F4XXX/P et FR/F4XXX/P : trois indicatifs, donc des cartes séparées
    for q in &mut list {
        q.station_callsign = q.station_callsign.trim().to_uppercase();
    }
    list.sort_by(|a, b| {
        (&a.station_callsign, &a.call, &a.start).cmp(&(&b.station_callsign, &b.call, &b.start))
    });
    let mut out: Vec<Vec<Qso>> = vec![];
    for q in list {
        match out.last_mut() {
            Some(c)
                if c.len() < per_card.max(1)
                    && c[0].call == q.call
                    && c[0].station_callsign == q.station_callsign =>
            {
                c.push(q)
            }
            _ => out.push(vec![q]),
        }
    }
    out
}

pub fn fill(text: &str, card: &[Qso], prof: Option<&Profile>) -> String {
    let Some(q) = card.first() else {
        return text.to_string();
    };
    // le profil ne complète que les cartes de son propre indicatif : pas le QTH du fixe sur une carte F4XXX/P
    let same = |p: &&Profile| q.station_callsign.is_empty() || p.station_callsign.trim().eq_ignore_ascii_case(q.station_callsign.trim());
    let p = prof.filter(same).cloned().unwrap_or_default();
    let or = |a: &str, b: &str| {
        if a.is_empty() {
            b.to_string()
        } else {
            a.to_string()
        }
    };
    let mycall = or(&q.station_callsign, &p.station_callsign.to_uppercase());
    let dx = crate::dxcc::lookup(&q.call);
    let me = crate::dxcc::lookup(&mycall);
    let all_rcvd = card.iter().all(|q| ex(q, "QSL_RCVD") == "Y");
    let vars: Vec<(&str, String)> = vec![
        ("{MYCALL}", mycall.clone()),
        (
            "{OPERATOR}",
            or(ex(q, "OPERATOR"), &or(&p.operator.to_uppercase(), &mycall)),
        ),
        (
            "{MYGRID}",
            or(&q.my_gridsquare, &p.my_gridsquare.to_uppercase()),
        ),
        ("{MYCITY}", or(ex(q, "MY_CITY"), &p.my_city)),
        (
            "{MYCOUNTRY}",
            or(
                ex(q, "MY_COUNTRY"),
                &or(
                    &p.my_country,
                    &me.map(|e| e.name.clone()).unwrap_or_default(),
                ),
            ),
        ),
        (
            "{MYCQ}",
            or(
                ex(q, "MY_CQ_ZONE"),
                &me.map(|e| e.cq.clone()).unwrap_or_default(),
            ),
        ),
        ("{MYRIG}", or(ex(q, "MY_RIG"), &p.my_rig)),
        ("{MYANT}", or(ex(q, "MY_ANTENNA"), &p.my_antenna)),
        ("{PWR}", {
            let w = or(&q.tx_pwr, &p.tx_pwr);
            if w.is_empty() {
                w
            } else {
                format!("{w} W")
            }
        }),
        (
            "{MYSOTA}",
            or(ex(q, "MY_SOTA_REF"), &p.my_sota_ref.to_uppercase()),
        ),
        (
            "{MYPOTA}",
            or(ex(q, "MY_POTA_REF"), &p.my_pota_ref.to_uppercase()),
        ),
        ("{CALL}", q.call.clone()),
        ("{NAME}", q.name.clone()),
        ("{QTH}", q.qth.clone()),
        ("{GRID}", q.gridsquare.clone()),
        (
            "{COUNTRY}",
            or(
                ex(q, "COUNTRY"),
                &dx.map(|e| e.name.clone()).unwrap_or_default(),
            ),
        ),
        ("{DATE}", date(q)),
        ("{TIME}", q.start.get(11..16).unwrap_or("").to_string()),
        ("{BAND}", q.band.clone()),
        (
            "{FREQ}",
            if q.freq > 0.0 {
                format!("{:.3}", q.freq)
            } else {
                String::new()
            },
        ),
        ("{MODE}", q.mode.clone()),
        ("{RST}", q.rst_sent.clone()),
        ("{COMMENT}", q.comment.clone()),
        (
            "{PSE_TNX}",
            if all_rcvd { "TNX".into() } else { "PSE".into() },
        ),
    ];
    let mut s = text.to_string();
    for (k, v) in vars {
        s = s.replace(k, &v);
    }
    s
}

pub const PLACEHOLDERS: &str = "{MYCALL} {OPERATOR} {MYGRID} {MYCITY} {MYCOUNTRY} {MYCQ} {MYRIG} {MYANT} {PWR} {MYSOTA} {MYPOTA}\n\
{CALL} {NAME} {QTH} {GRID} {COUNTRY} {DATE} {TIME} {BAND} {FREQ} {MODE} {RST} {COMMENT} {PSE_TNX}";

fn date(q: &Qso) -> String {
    // "YYYY-MM-DD" -> "DD/MM/YYYY"
    match (q.start.get(0..4), q.start.get(5..7), q.start.get(8..10)) {
        (Some(y), Some(m), Some(d)) => format!("{d}/{m}/{y}"),
        _ => String::new(),
    }
}

// ---------------------------------------------------------------------------------------------
// Rendu
// ---------------------------------------------------------------------------------------------

/// Rectangle (x0, y0, x1, y1) en pixels de l'image rendue
pub type Bx = [f32; 4];

#[derive(Default)]
pub struct Renderer {
    images: HashMap<String, Option<image::DynamicImage>>,
    scaled: HashMap<(String, u32, u32), RgbaImage>,
}

fn blend(img: &mut RgbaImage, x: i32, y: i32, c: [u8; 4], cov: f32) {
    if x < 0 || y < 0 || x >= img.width() as i32 || y >= img.height() as i32 {
        return;
    }
    let a = (c[3] as f32 / 255.0) * cov.clamp(0.0, 1.0);
    let p = img.get_pixel_mut(x as u32, y as u32);
    for i in 0..3 {
        p.0[i] = (p.0[i] as f32 * (1.0 - a) + c[i] as f32 * a).round() as u8;
    }
    p.0[3] = 255;
}

fn fill_rect(img: &mut RgbaImage, b: Bx, c: [u8; 4]) {
    for y in b[1].max(0.0) as i32..b[3].min(img.height() as f32) as i32 {
        for x in b[0].max(0.0) as i32..b[2].min(img.width() as f32) as i32 {
            blend(img, x, y, c, 1.0);
        }
    }
}

pub(crate) fn font(mono: bool) -> FontRef<'static> {
    FontRef::try_from_slice(if mono { MONO } else { INTER }).expect("police")
}

pub(crate) fn text_width(f: &FontRef, px: f32, s: &str) -> f32 {
    let sf = f.as_scaled(PxScale::from(px));
    let mut w = 0.0;
    let mut prev = None;
    for ch in s.chars() {
        let id = sf.glyph_id(ch);
        if let Some(p) = prev {
            w += sf.kern(p, id);
        }
        w += sf.h_advance(id);
        prev = Some(id);
    }
    w
}

pub(crate) fn draw_line(
    img: &mut RgbaImage,
    f: &FontRef,
    px: f32,
    x: f32,
    top: f32,
    s: &str,
    c: [u8; 4],
    bold: bool,
) {
    let sf = f.as_scaled(PxScale::from(px));
    let base = top + sf.ascent();
    let offsets: &[f32] = if bold {
        &[0.0, 0.33, 0.66, 1.0]
    } else {
        &[0.0]
    };
    let emb = (px * 0.035).max(0.6);
    let mut caret = x;
    let mut prev = None;
    for ch in s.chars() {
        let id = sf.glyph_id(ch);
        if let Some(p) = prev {
            caret += sf.kern(p, id);
        }
        for o in offsets {
            let g = id.with_scale_and_position(px, ab_glyph::point(caret + o * emb, base));
            if let Some(out) = f.outline_glyph(g) {
                let b = out.px_bounds();
                out.draw(|gx, gy, cov| {
                    blend(
                        img,
                        b.min.x as i32 + gx as i32,
                        b.min.y as i32 + gy as i32,
                        c,
                        cov,
                    )
                });
            }
        }
        caret += sf.h_advance(id);
        prev = Some(id);
    }
}

impl Renderer {
    fn source(&mut self, path: &str) -> Option<&image::DynamicImage> {
        self.images
            .entry(path.to_string())
            .or_insert_with(|| image::open(path).ok())
            .as_ref()
    }

    /// Image redimensionnée (mise en cache) ; `cover` : remplit en recadrant
    fn scaled(&mut self, path: &str, w: u32, h: u32, cover: bool) -> Option<RgbaImage> {
        let key = (format!("{path}|{cover}"), w, h);
        if let Some(i) = self.scaled.get(&key) {
            return Some(i.clone());
        }
        let src = self.source(path)?.clone();
        let out = if cover {
            src.resize_to_fill(w, h, image::imageops::FilterType::Triangle)
                .to_rgba8()
        } else {
            src.resize_exact(w, h, image::imageops::FilterType::Triangle)
                .to_rgba8()
        };
        if self.scaled.len() > 24 {
            self.scaled.clear();
        }
        self.scaled.insert(key, out.clone());
        Some(out)
    }

    pub fn aspect(&mut self, path: &str) -> Option<f32> {
        self.source(path)
            .map(|i| i.height() as f32 / i.width().max(1) as f32)
    }

    /// Rend une carte en `w` pixels de large ; renvoie l'image et le cadre de chaque élément
    /// (les éléments du modèle, puis le tableau en dernier).
    pub fn render(
        &mut self,
        t: &Template,
        card: &[Qso],
        prof: Option<&Profile>,
        w: u32,
    ) -> (RgbaImage, Vec<Bx>) {
        let h = (w as f32 * t.height_mm / t.width_mm).round() as u32;
        let (wf, hf) = (w as f32, h as f32);
        let mut img = RgbaImage::new(w, h);
        for y in 0..h {
            let k = y as f32 / (h.max(2) - 1) as f32;
            let c: Vec<u8> = (0..3)
                .map(|i| (t.bg_top[i] as f32 * (1.0 - k) + t.bg_bottom[i] as f32 * k) as u8)
                .collect();
            for x in 0..w {
                img.put_pixel(x, y, Rgba([c[0], c[1], c[2], 255]));
            }
        }
        if !t.bg_image.is_empty() {
            if let Some(bg) = self.scaled(&t.bg_image, w, h, true) {
                image::imageops::overlay(&mut img, &bg, 0, 0);
                if t.bg_veil > 0 {
                    fill_rect(&mut img, [0.0, 0.0, wf, hf], [0, 0, 0, t.bg_veil]);
                }
            }
        }
        let mut boxes = vec![];
        for it in &t.items {
            let (x, y) = (it.x * wf, it.y * hf);
            if it.kind == "image" {
                let iw = (it.size * wf).max(4.0);
                let ih = iw * self.aspect(&it.image).unwrap_or(1.0);
                let x0 = match it.align {
                    1 => x - iw / 2.0,
                    2 => x - iw,
                    _ => x,
                };
                if let Some(im) = self.scaled(&it.image, iw as u32, ih as u32, false) {
                    image::imageops::overlay(&mut img, &im, x0 as i64, y as i64);
                } else {
                    fill_rect(&mut img, [x0, y, x0 + iw, y + ih], [128, 128, 128, 120]);
                }
                boxes.push([x0, y, x0 + iw, y + ih]);
                continue;
            }
            let f = font(it.mono);
            let px = (it.size * hf).max(4.0);
            let sf = f.as_scaled(PxScale::from(px));
            let lh = sf.height() + sf.line_gap();
            let text = fill(&it.text, card, prof);
            let mut bx = [f32::MAX, y, f32::MIN, y];
            for (i, line) in text.lines().enumerate() {
                let lw = text_width(&f, px, line);
                let x0 = match it.align {
                    1 => x - lw / 2.0,
                    2 => x - lw,
                    _ => x,
                };
                let top = y + i as f32 * lh;
                if it.shadow {
                    let d = (px * 0.05).max(1.0);
                    draw_line(
                        &mut img,
                        &f,
                        px,
                        x0 + d,
                        top + d,
                        line,
                        [0, 0, 0, 150],
                        it.bold,
                    );
                }
                draw_line(&mut img, &f, px, x0, top, line, it.color, it.bold);
                bx = [bx[0].min(x0), y, bx[2].max(x0 + lw), top + lh];
            }
            if bx[0] > bx[2] {
                bx = [x, y, x + px, y + lh];
            }
            boxes.push(bx);
        }
        // tableau des QSO
        let tb = &t.table;
        let (tx, ty, tw) = (tb.x * wf, tb.y * hf, tb.w * wf);
        let px = (tb.size * hf).max(4.0);
        let row = px * 1.65;
        let rows = t.qsos_per_card.max(1);
        let bx = [tx, ty, tx + tw, ty + row * (rows + 1) as f32];
        if tb.visible {
            let f = font(false);
            let cols: [(&str, f32); 7] = [
                ("Date", 0.17),
                ("UTC", 0.10),
                ("MHz", 0.14),
                ("Bande", 0.11),
                ("Mode", 0.13),
                ("RST", 0.10),
                ("QSL", 0.25),
            ];
            fill_rect(&mut img, bx, tb.fill);
            fill_rect(&mut img, [bx[0], bx[1], bx[2], bx[1] + row], tb.line);
            let lw = (px * 0.06).max(1.0);
            let mut cx = tx;
            for (ci, (name, cw)) in cols.iter().enumerate() {
                let w = cw * tw;
                let txt_w = text_width(&f, px, name);
                draw_line(
                    &mut img,
                    &f,
                    px,
                    cx + (w - txt_w) / 2.0,
                    ty + (row - px * 1.2) / 2.0,
                    name,
                    tb.header,
                    true,
                );
                for (ri, q) in card.iter().take(rows).enumerate() {
                    let v = match ci {
                        0 => date(q),
                        1 => q.start.get(11..16).unwrap_or("").to_string(),
                        2 => {
                            if q.freq > 0.0 {
                                format!("{:.3}", q.freq)
                            } else {
                                String::new()
                            }
                        }
                        3 => q.band.clone(),
                        4 => q.mode.clone(),
                        5 => q.rst_sent.clone(),
                        _ => {
                            if ex(q, "QSL_RCVD") == "Y" {
                                "TNX".into()
                            } else {
                                "PSE".into()
                            }
                        }
                    };
                    let vw = text_width(&f, px, &v);
                    draw_line(
                        &mut img,
                        &f,
                        px,
                        cx + (w - vw) / 2.0,
                        ty + row * (ri + 1) as f32 + (row - px * 1.2) / 2.0,
                        &v,
                        tb.text,
                        false,
                    );
                }
                if ci > 0 {
                    fill_rect(
                        &mut img,
                        [cx - lw / 2.0, bx[1] + row, cx + lw / 2.0, bx[3]],
                        tb.line,
                    );
                }
                cx += w;
            }
            for r in 2..=rows {
                let y = ty + row * r as f32;
                fill_rect(
                    &mut img,
                    [bx[0], y - lw / 2.0, bx[2], y + lw / 2.0],
                    tb.line,
                );
            }
            // cadre
            fill_rect(&mut img, [bx[0], bx[1], bx[2], bx[1] + lw], tb.line);
            fill_rect(&mut img, [bx[0], bx[3] - lw, bx[2], bx[3]], tb.line);
            fill_rect(&mut img, [bx[0], bx[1], bx[0] + lw, bx[3]], tb.line);
            fill_rect(&mut img, [bx[2] - lw, bx[1], bx[2], bx[3]], tb.line);
        }
        boxes.push(bx);
        (img, boxes)
    }
}

// ---------------------------------------------------------------------------------------------
// Export
// ---------------------------------------------------------------------------------------------

fn safe(s: &str) -> String {
    s.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c
            } else {
                '-'
            }
        })
        .collect()
}

pub fn export_png(
    r: &mut Renderer,
    t: &Template,
    cards: &[Vec<Qso>],
    prof: Option<&Profile>,
    dir: &Path,
) -> Result<usize, String> {
    let (w, _) = t.px();
    for (i, c) in cards.iter().enumerate() {
        let (img, _) = r.render(t, c, prof, w);
        let q = &c[0];
        let name = format!(
            "QSL_{}_{}_{:03}.png",
            safe(&q.call),
            q.start.get(0..10).unwrap_or("").replace('-', ""),
            i + 1
        );
        img.save(dir.join(name)).map_err(|e| e.to_string())?;
    }
    Ok(cards.len())
}

/// PDF A4 portrait, 3 cartes par page, centrées, avec un filet gris pour la découpe.
pub fn export_pdf(
    r: &mut Renderer,
    t: &Template,
    cards: &[Vec<Qso>],
    prof: Option<&Profile>,
    path: &Path,
) -> Result<usize, String> {
    let mm = 72.0 / 25.4;
    let (cw, ch) = (t.width_mm * mm, t.height_mm * mm);
    let (pw, ph) = (595.28_f32, 841.89_f32);
    let per_page = ((ph - 20.0 * mm) / (ch + 6.0 * mm)).floor().max(1.0) as usize;
    let (w, _) = t.px();
    let mut objs: Vec<Vec<u8>> = vec![];
    // 1 : catalogue, 2 : pages ; la suite est ajoutée au fil des pages
    objs.push(b"<< /Type /Catalog /Pages 2 0 R >>".to_vec());
    objs.push(vec![]);
    let mut page_ids = vec![];
    for chunk in cards.chunks(per_page) {
        let mut content = String::new();
        let mut xobjs = String::new();
        let total_h = chunk.len() as f32 * ch + (chunk.len() as f32 - 1.0) * 6.0 * mm;
        let mut y = ph - (ph - total_h) / 2.0 - ch;
        let x = (pw - cw) / 2.0;
        for c in chunk {
            let (img, _) = r.render(t, c, prof, w);
            let rgb = image::DynamicImage::ImageRgba8(img).to_rgb8();
            let mut jpg = vec![];
            image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpg, 92)
                .encode_image(&rgb)
                .map_err(|e| e.to_string())?;
            let mut o = format!(
                "<< /Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode /Length {} >>\nstream\n",
                rgb.width(),
                rgb.height(),
                jpg.len()
            )
            .into_bytes();
            o.extend_from_slice(&jpg);
            o.extend_from_slice(b"\nendstream");
            objs.push(o);
            let id = objs.len();
            xobjs.push_str(&format!("/Im{id} {id} 0 R "));
            content.push_str(&format!(
                "q {cw:.2} 0 0 {ch:.2} {x:.2} {y:.2} cm /Im{id} Do Q\n"
            ));
            content.push_str(&format!(
                "q 0.6 G 0.3 w {:.2} {:.2} {:.2} {:.2} re S Q\n",
                x - 0.5,
                y - 0.5,
                cw + 1.0,
                ch + 1.0
            ));
            y -= ch + 6.0 * mm;
        }
        let mut cs = format!("<< /Length {} >>\nstream\n", content.len()).into_bytes();
        cs.extend_from_slice(content.as_bytes());
        cs.extend_from_slice(b"endstream");
        objs.push(cs);
        let cid = objs.len();
        objs.push(
            format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {pw} {ph}] /Resources << /XObject << {xobjs}>> >> /Contents {cid} 0 R >>").into_bytes(),
        );
        page_ids.push(objs.len());
    }
    objs[1] = format!(
        "<< /Type /Pages /Kids [{}] /Count {} >>",
        page_ids
            .iter()
            .map(|i| format!("{i} 0 R"))
            .collect::<Vec<_>>()
            .join(" "),
        page_ids.len()
    )
    .into_bytes();
    let mut out = b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n".to_vec();
    let mut offsets = vec![];
    for (i, o) in objs.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n", i + 1).as_bytes());
        out.extend_from_slice(o);
        out.extend_from_slice(b"\nendobj\n");
    }
    let xref = out.len();
    out.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", objs.len() + 1).as_bytes());
    for off in offsets {
        out.extend_from_slice(format!("{off:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
            objs.len() + 1
        )
        .as_bytes(),
    );
    std::fs::write(path, out).map_err(|e| e.to_string())?;
    Ok(cards.len())
}

// ---------------------------------------------------------------------------------------------
// Éditeur
// ---------------------------------------------------------------------------------------------

pub struct Designer {
    pub tpl: Template,
    saved: Template,
    /// QSO du carnet (sélection ou vue) ou d'un fichier ADIF
    pub qsos: Vec<Qso>,
    pub from_file: Option<String>,
    pub only_requested: bool,
    pub mark_sent: bool,
    card_idx: usize,
    sel: Option<usize>,
    renderer: Renderer,
    tex: Option<egui::TextureHandle>,
    tex_key: Option<(Template, usize, usize)>,
    boxes: Vec<Bx>,
    preview_w: u32,
    pub msg: String,
    /// nom du modèle chargé / à enregistrer
    model_name: String,
}

/// Ce que l'éditeur demande au reste de l'application
pub enum Action {
    None,
    /// recharger les QSO depuis la sélection / la vue du carnet
    UseLog,
    /// marquer ces QSO (uuid) « QSL papier envoyée »
    MarkSent(Vec<String>),
}

impl Designer {
    pub fn new(qsos: Vec<Qso>) -> Designer {
        let def = Template::default_name();
        let tpl = Template::default_template();
        Designer {
            model_name: def.unwrap_or_default(),
            saved: tpl.clone(),
            tpl,
            qsos,
            from_file: None,
            only_requested: false,
            mark_sent: true,
            card_idx: 0,
            sel: Some(0),
            renderer: Renderer::default(),
            tex: None,
            tex_key: None,
            boxes: vec![],
            preview_w: 760,
            msg: String::new(),
        }
    }

    fn source(&self) -> Vec<Qso> {
        self.qsos
            .iter()
            .filter(|q| !self.only_requested || matches!(ex(q, "QSL_SENT"), "R" | "Q"))
            .cloned()
            .collect()
    }

    fn load_adif(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter("ADIF", &["adi", "adif", "ADI"])
            .pick_file()
        else {
            return;
        };
        match std::fs::read(&path) {
            Ok(b) => {
                let text = String::from_utf8_lossy(&b);
                self.qsos = crate::adif::parse(&text)
                    .into_iter()
                    .filter_map(crate::adif::record_to_qso)
                    .collect();
                self.from_file = Some(
                    path.file_name()
                        .map(|s| s.to_string_lossy().to_string())
                        .unwrap_or_default(),
                );
                self.card_idx = 0;
                self.tex_key = None;
                self.msg = format!("{} QSO lus dans le fichier", self.qsos.len());
            }
            Err(e) => self.msg = format!("Lecture impossible : {e}"),
        }
    }

    pub fn show(&mut self, ctx: &egui::Context, prof: Option<&Profile>, open: &mut bool) -> Action {
        let mut action = Action::None;
        let src = self.source();
        let cards = cards(&src, self.tpl.qsos_per_card);
        if self.card_idx >= cards.len() {
            self.card_idx = cards.len().saturating_sub(1);
        }
        let demo = vec![demo_qso(prof)];
        let card: &[Qso] = cards
            .get(self.card_idx)
            .map(|c| c.as_slice())
            .unwrap_or(&demo);

        egui::Window::new(crate::i18n::tr("Cartes QSL")).open(open).default_size([1180.0, 700.0]).resizable(true).default_rect(crate::theme::full_rect()).show(ctx, |ui| {
            ui.set_min_height(crate::theme::full_rect().height() - 70.0);
            // --- Source
            ui.horizontal_wrapped(|ui| {
                theme::section(ui, "QSO");
                let label = match &self.from_file {
                    Some(f) => format!("Fichier {f} : {} QSO", self.qsos.len()),
                    None => format!("Carnet (sélection ou vue) : {} QSO", self.qsos.len()),
                };
                ui.label(RichText::new(crate::i18n::tr(label)).strong());
                if ui.button(crate::i18n::tr("Ouvrir un fichier ADIF…")).clicked() {
                    self.load_adif();
                }
                if self.from_file.is_some() && ui.button(crate::i18n::tr("Revenir au carnet")).clicked() {
                    self.from_file = None;
                    action = Action::UseLog;
                }
                ui.checkbox(&mut self.only_requested, crate::i18n::tr("Seulement les QSL papier à envoyer (demandées)"));
                ui.separator();
                ui.label(crate::i18n::tr("QSO par carte"));
                ui.add(egui::DragValue::new(&mut self.tpl.qsos_per_card).range(1..=6));
            });
            ui.separator();
            ui.horizontal_top(|ui| {
                // --- colonne de réglages
                ui.vertical(|ui| {
                    ui.set_width(360.0);
                    egui::ScrollArea::vertical().max_height(ui.available_height() - 4.0).show(ui, |ui| {
                        self.controls(ui);
                    });
                });
                ui.separator();
                // --- aperçu
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        if ui.add_enabled(self.card_idx > 0, egui::Button::new("◀")).clicked() {
                            self.card_idx -= 1;
                        }
                        ui.label(crate::i18n::tr(if cards.is_empty() {
                            "Aucun QSO : aperçu avec un QSO d'exemple".to_string()
                        } else {
                            format!("Carte {} / {}  —  {} ({} QSO)", self.card_idx + 1, cards.len(), card[0].call, card.len())
                        }));
                        if ui.add_enabled(self.card_idx + 1 < cards.len(), egui::Button::new("▶")).clicked() {
                            self.card_idx += 1;
                        }
                    });
                    let avail = ui.available_width().max(300.0);
                    let pw = avail.min(900.0);
                    self.preview_w = pw as u32;
                    let key = (self.tpl.clone(), self.card_idx, self.preview_w as usize);
                    if self.tex_key.as_ref() != Some(&key) || self.tex.is_none() {
                        let (img, boxes) = self.renderer.render(&self.tpl, card, prof, self.preview_w);
                        let ci = egui::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw());
                        match &mut self.tex {
                            Some(t) => t.set(ci, egui::TextureOptions::LINEAR),
                            None => self.tex = Some(ctx.load_texture("qsl", ci, egui::TextureOptions::LINEAR)),
                        }
                        self.boxes = boxes;
                        self.tex_key = Some(key);
                    }
                    if let Some(t) = &self.tex {
                        let size = t.size_vec2();
                        let r = ui.add(egui::Image::new(egui::load::SizedTexture::new(t.id(), size)).sense(egui::Sense::click_and_drag()));
                        let origin = r.rect.min;
                        if r.drag_started() || r.clicked() {
                            if let Some(p) = r.interact_pointer_pos() {
                                let (x, y) = (p.x - origin.x, p.y - origin.y);
                                // le dernier dessiné est au-dessus : on cherche à l'envers
                                self.sel = self.boxes.iter().enumerate().rev().find(|(_, b)| x >= b[0] && x <= b[2] && y >= b[1] && y <= b[3]).map(|(i, _)| i);
                            }
                        }
                        if r.dragged() {
                            let d = r.drag_delta();
                            let (dx, dy) = (d.x / size.x, d.y / size.y);
                            match self.sel {
                                Some(i) if i < self.tpl.items.len() => {
                                    self.tpl.items[i].x = (self.tpl.items[i].x + dx).clamp(-0.2, 1.2);
                                    self.tpl.items[i].y = (self.tpl.items[i].y + dy).clamp(-0.2, 1.2);
                                }
                                Some(_) => {
                                    self.tpl.table.x = (self.tpl.table.x + dx).clamp(-0.2, 1.0);
                                    self.tpl.table.y = (self.tpl.table.y + dy).clamp(-0.2, 1.0);
                                }
                                None => {}
                            }
                        }
                        if let Some(b) = self.sel.and_then(|i| self.boxes.get(i)) {
                            let rect = egui::Rect::from_min_max(origin + egui::vec2(b[0], b[1]), origin + egui::vec2(b[2], b[3])).expand(3.0);
                            ui.painter().rect_stroke(rect, 3.0, egui::Stroke::new(1.5_f32, theme::CYAN()), egui::StrokeKind::Outside);
                        }
                        r.on_hover_text(crate::i18n::tr("Cliquez sur un élément pour le choisir, faites-le glisser pour le déplacer."));
                    }
                    ui.label(RichText::new(crate::i18n::tr(format!(
                        "Carte {:.0} × {:.0} mm, exportée à 300 dpi ({} × {} px).",
                        self.tpl.width_mm, self.tpl.height_mm, self.tpl.px().0, self.tpl.px().1
                    ))).small().color(theme::MUTED()));
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        let n = cards.len();
                        let can = n > 0;
                        if ui.add_enabled(can, theme::primary(&format!("Exporter en PDF à imprimer ({n} carte{})…", if n > 1 { "s" } else { "" }))).clicked() {
                            if let Some(p) = rfd::FileDialog::new().set_file_name("cartes-qsl.pdf").add_filter("PDF", &["pdf"]).save_file() {
                                match export_pdf(&mut self.renderer, &self.tpl, &cards, prof, &p) {
                                    Ok(n) => {
                                        self.msg = format!("{n} cartes enregistrées dans {}", p.display());
                                        open_file(&p);
                                        if self.mark_sent && self.from_file.is_none() {
                                            action = Action::MarkSent(cards.iter().flatten().map(|q| q.uuid.clone()).collect());
                                        }
                                    }
                                    Err(e) => self.msg = format!("Erreur : {e}"),
                                }
                            }
                        }
                        if ui.add_enabled(can, egui::Button::new(crate::i18n::tr("Exporter en images PNG…"))).clicked() {
                            if let Some(d) = rfd::FileDialog::new().pick_folder() {
                                match export_png(&mut self.renderer, &self.tpl, &cards, prof, &d) {
                                    Ok(n) => {
                                        self.msg = format!("{n} images enregistrées dans {}", d.display());
                                        if self.mark_sent && self.from_file.is_none() {
                                            action = Action::MarkSent(cards.iter().flatten().map(|q| q.uuid.clone()).collect());
                                        }
                                    }
                                    Err(e) => self.msg = format!("Erreur : {e}"),
                                }
                            }
                        }
                        ui.add_enabled(self.from_file.is_none(), egui::Checkbox::new(&mut self.mark_sent, "Marquer « QSL papier envoyée » après l'export"));
                    });
                    if !self.msg.is_empty() {
                        ui.label(RichText::new(crate::i18n::tr(&self.msg)).color(theme::GREEN()));
                    }
                });
            });
        });
        if self.tpl != self.saved {
            let _ = self.tpl.save_to(&Template::path());
            self.saved = self.tpl.clone();
        }
        action
    }

    fn controls(&mut self, ui: &mut egui::Ui) {
        theme::section(ui, "Modèle");
        ui.horizontal(|ui| {
            if ui.button(crate::i18n::tr("Ouvrir…")).clicked() {
                if let Some(p) = rfd::FileDialog::new()
                    .add_filter("Modèle QSL", &["json"])
                    .pick_file()
                {
                    match std::fs::read_to_string(&p)
                        .ok()
                        .and_then(|s| serde_json::from_str(&s).ok())
                    {
                        Some(t) => {
                            self.tpl = t;
                            self.sel = None;
                        }
                        None => self.msg = "Modèle illisible".into(),
                    }
                }
            }
            if ui.button(crate::i18n::tr("Enregistrer sous…")).clicked() {
                if let Some(p) = rfd::FileDialog::new()
                    .set_file_name("modele-qsl.json")
                    .add_filter("Modèle QSL", &["json"])
                    .save_file()
                {
                    self.msg = match self.tpl.save_to(&p) {
                        Ok(_) => format!("Modèle enregistré : {}", p.display()),
                        Err(e) => format!("Erreur : {e}"),
                    };
                }
            }
            if ui.button(crate::i18n::tr("Modèle d'origine")).clicked() {
                self.tpl = Template::default();
                self.sel = Some(0);
            }
        });
        // mes modèles et la carte par défaut
        let models = Template::models();
        let def = Template::default_name().unwrap_or_default();
        ui.horizontal(|ui| {
            ui.label(crate::i18n::tr("Mes modèles"));
            egui::ComboBox::from_id_salt("qsl_models")
                .selected_text(crate::i18n::tr(if self.model_name.is_empty() { "—".to_string() } else { self.model_name.clone() }))
                .width(150.0)
                .show_ui(ui, |ui| {
                    for m in &models {
                        let label = if *m == def { format!("★ {m}") } else { m.clone() };
                        if ui.selectable_label(*m == self.model_name, crate::i18n::tr(label)).clicked() {
                            if let Some(t) = Template::load_model(m) {
                                self.tpl = t;
                                self.sel = None;
                                self.model_name = m.clone();
                            }
                        }
                    }
                });
            let name_ok = !self.model_name.trim().is_empty();
            let is_def = name_ok && self.model_name.trim() == def;
            if ui
                .add_enabled(name_ok && models.contains(&self.model_name) && !is_def, egui::Button::new(crate::i18n::tr("★ Par défaut")))
                .on_hover_text(crate::i18n::tr("Cette carte s'ouvre d'office et sert à QSL › Cartes QSL avec le modèle par défaut"))
                .clicked()
            {
                self.msg = match Template::set_default(self.model_name.trim()) {
                    Ok(_) => format!("« {} » est la carte QSL par défaut", self.model_name.trim()),
                    Err(e) => format!("Erreur : {e}"),
                };
            }
            if is_def {
                ui.label(RichText::new(crate::i18n::tr("★ carte par défaut")).small().color(theme::ORANGE()));
            }
        });
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut self.model_name).hint_text(crate::i18n::tr("nom du modèle, ex. QSL POTA")).desired_width(150.0));
            let name = self
                .model_name
                .trim()
                .chars()
                .filter(|c| !"/\\:*?\"<>|".contains(*c))
                .collect::<String>();
            if ui.add_enabled(!name.is_empty(), egui::Button::new(crate::i18n::tr("Enregistrer le modèle"))).clicked() {
                self.msg = match self.tpl.save_model(&name) {
                    Ok(_) => {
                        if def.is_empty() {
                            let _ = Template::set_default(&name);
                        }
                        self.model_name = name.clone();
                        format!("Modèle « {name} » enregistré")
                    }
                    Err(e) => format!("Erreur : {e}"),
                };
            }
            if ui.add_enabled(models.contains(&self.model_name), egui::Button::new(crate::i18n::tr("Supprimer"))).clicked() {
                let _ = std::fs::remove_file(Template::models_dir().join(format!("{}.json", self.model_name)));
                self.msg = format!("Modèle « {} » supprimé", self.model_name);
                self.model_name.clear();
            }
        });
        ui.horizontal(|ui| {
            ui.label(crate::i18n::tr("Format (mm)"));
            ui.add(egui::DragValue::new(&mut self.tpl.width_mm).range(80.0..=210.0));
            ui.label("×");
            ui.add(egui::DragValue::new(&mut self.tpl.height_mm).range(50.0..=150.0));
        });
        ui.add_space(4.0);
        theme::section(ui, "Fond");
        ui.horizontal(|ui| {
            ui.label(crate::i18n::tr("Dégradé"));
            ui.color_edit_button_srgb(&mut self.tpl.bg_top);
            ui.color_edit_button_srgb(&mut self.tpl.bg_bottom);
        });
        ui.horizontal(|ui| {
            if ui.button(crate::i18n::tr("Photo de fond…")).clicked() {
                if let Some(p) = pick_image() {
                    self.tpl.bg_image = p;
                }
            }
            if !self.tpl.bg_image.is_empty() {
                ui.label(RichText::new(crate::i18n::tr(short(&self.tpl.bg_image))).small());
                if ui
                    .small_button("✕")
                    .on_hover_text(crate::i18n::tr("Retirer la photo"))
                    .clicked()
                {
                    self.tpl.bg_image.clear();
                }
            }
        });
        if !self.tpl.bg_image.is_empty() {
            ui.horizontal(|ui| {
                ui.label(crate::i18n::tr("Voile sombre"));
                ui.add(egui::Slider::new(&mut self.tpl.bg_veil, 0..=200));
            });
        }
        ui.add_space(4.0);
        theme::section(ui, "Éléments");
        let n = self.tpl.items.len();
        for i in 0..=n {
            let label = if i < n {
                let it = &self.tpl.items[i];
                if it.kind == "image" {
                    format!("Image : {}", short(&it.image))
                } else {
                    format!("Texte : {}", it.text.lines().next().unwrap_or(""))
                }
            } else {
                "Tableau des QSO".to_string()
            };
            if ui.selectable_label(self.sel == Some(i), crate::i18n::tr(label)).clicked() {
                self.sel = Some(i);
            }
        }
        ui.horizontal(|ui| {
            if ui.button(crate::i18n::tr("+ Texte")).clicked() {
                self.tpl.items.push(Item::default());
                self.sel = Some(self.tpl.items.len() - 1);
            }
            if ui.button(crate::i18n::tr("+ Image / logo…")).clicked() {
                if let Some(p) = pick_image() {
                    self.tpl.items.push(Item {
                        kind: "image".into(),
                        image: p,
                        x: 0.75,
                        y: 0.3,
                        size: 0.2,
                        ..Default::default()
                    });
                    self.sel = Some(self.tpl.items.len() - 1);
                }
            }
        });
        ui.separator();
        match self.sel {
            Some(i) if i < self.tpl.items.len() => {
                let mut delete = false;
                let mut up = false;
                {
                    let it = &mut self.tpl.items[i];
                    if it.kind == "image" {
                        ui.horizontal(|ui| {
                            if ui.button(crate::i18n::tr("Changer l'image…")).clicked() {
                                if let Some(p) = pick_image() {
                                    it.image = p;
                                }
                            }
                        });
                        ui.horizontal(|ui| {
                            ui.label(crate::i18n::tr("Largeur"));
                            ui.add(egui::Slider::new(&mut it.size, 0.03..=1.0));
                        });
                    } else {
                        ui.label(crate::i18n::tr("Texte (les champs entre accolades sont remplacés) :"));
                        ui.add(
                            egui::TextEdit::multiline(&mut it.text)
                                .desired_rows(2)
                                .desired_width(f32::INFINITY),
                        );
                        ui.horizontal(|ui| {
                            ui.label(crate::i18n::tr("Taille"));
                            ui.add(egui::Slider::new(&mut it.size, 0.02..=0.4));
                        });
                        ui.horizontal(|ui| {
                            ui.color_edit_button_srgba_unmultiplied(&mut it.color);
                            ui.checkbox(&mut it.bold, crate::i18n::tr("Gras"));
                            ui.checkbox(&mut it.shadow, crate::i18n::tr("Ombre"));
                            ui.checkbox(&mut it.mono, crate::i18n::tr("Chasse fixe"));
                        });
                    }
                    ui.horizontal(|ui| {
                        ui.label(crate::i18n::tr("Alignement"));
                        ui.selectable_value(&mut it.align, 0, crate::i18n::tr("Gauche"));
                        ui.selectable_value(&mut it.align, 1, crate::i18n::tr("Centre"));
                        ui.selectable_value(&mut it.align, 2, crate::i18n::tr("Droite"));
                    });
                    ui.horizontal(|ui| {
                        ui.label("X");
                        ui.add(
                            egui::DragValue::new(&mut it.x)
                                .speed(0.002)
                                .range(-0.2..=1.2)
                                .fixed_decimals(3),
                        );
                        ui.label("Y");
                        ui.add(
                            egui::DragValue::new(&mut it.y)
                                .speed(0.002)
                                .range(-0.2..=1.2)
                                .fixed_decimals(3),
                        );
                        if ui.button(crate::i18n::tr("Au premier plan")).clicked() {
                            up = true;
                        }
                        if ui
                            .button(RichText::new(crate::i18n::tr("Supprimer")).color(theme::RED()))
                            .clicked()
                        {
                            delete = true;
                        }
                    });
                }
                if delete {
                    self.tpl.items.remove(i);
                    self.sel = None;
                } else if up {
                    let it = self.tpl.items.remove(i);
                    self.tpl.items.push(it);
                    self.sel = Some(self.tpl.items.len() - 1);
                }
                ui.add_space(4.0);
                ui.label(
                    RichText::new(crate::i18n::tr(PLACEHOLDERS))
                        .small()
                        .monospace()
                        .color(theme::MUTED()),
                );
            }
            Some(_) => {
                let t = &mut self.tpl.table;
                ui.checkbox(&mut t.visible, crate::i18n::tr("Afficher le tableau des QSO"));
                ui.horizontal(|ui| {
                    ui.label(crate::i18n::tr("Largeur"));
                    ui.add(egui::Slider::new(&mut t.w, 0.3..=1.0));
                });
                ui.horizontal(|ui| {
                    ui.label(crate::i18n::tr("Taille du texte"));
                    ui.add(egui::Slider::new(&mut t.size, 0.02..=0.08));
                });
                ui.horizontal(|ui| {
                    ui.label(crate::i18n::tr("Fond"));
                    ui.color_edit_button_srgba_unmultiplied(&mut t.fill);
                    ui.label(crate::i18n::tr("Filets / en-tête"));
                    ui.color_edit_button_srgba_unmultiplied(&mut t.line);
                });
                ui.horizontal(|ui| {
                    ui.label(crate::i18n::tr("Texte"));
                    ui.color_edit_button_srgba_unmultiplied(&mut t.text);
                    ui.label(crate::i18n::tr("Texte en-tête"));
                    ui.color_edit_button_srgba_unmultiplied(&mut t.header);
                });
            }
            None => {
                ui.label(
                    RichText::new(crate::i18n::tr("Choisissez un élément dans la liste ou sur l'aperçu."))
                        .color(theme::MUTED()),
                );
            }
        }
    }
}

fn short(p: &str) -> String {
    Path::new(p)
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| p.to_string())
}

fn pick_image() -> Option<String> {
    rfd::FileDialog::new()
        .add_filter("Images", &["png", "jpg", "jpeg", "PNG", "JPG", "JPEG"])
        .pick_file()
        .map(|p| p.to_string_lossy().to_string())
}

pub fn open_file(p: &Path) {
    let _ = if cfg!(windows) {
        std::process::Command::new("explorer").arg(p).spawn()
    } else {
        std::process::Command::new("xdg-open").arg(p).spawn()
    };
}

fn demo_qso(prof: Option<&Profile>) -> Qso {
    let mut q = Qso {
        call: "DL1ABC".into(),
        start: "2026-12-12 14:32:00".into(),
        freq: 14.074,
        band: "20m".into(),
        mode: "FT8".into(),
        rst_sent: "-08".into(),
        name: "Hans".into(),
        ..Default::default()
    };
    if let Some(p) = prof {
        p.apply(&mut q);
    }
    q
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn render_and_export() {
        let mut qs = vec![];
        for (i, c) in ["F5AAA", "F5AAA", "DL1ABC", "F5AAA", "F5AAA"]
            .iter()
            .enumerate()
        {
            qs.push(Qso {
                uuid: format!("u{i}"),
                call: c.to_string(),
                start: format!("2026-12-1{i} 10:0{i}:00"),
                freq: 7.074,
                band: "40m".into(),
                mode: "FT8".into(),
                rst_sent: "-10".into(),
                station_callsign: "F4JCF".into(),
                ..Default::default()
            });
        }
        let c = cards(&qs, 3);
        assert_eq!(c.len(), 3); // DL1ABC, F5AAA x3, F5AAA x1
        let t = Template::default();
        assert_eq!(
            fill("{MYCALL} → {CALL} {PSE_TNX}", &c[0], None),
            "F4JCF → DL1ABC PSE"
        );
        // indicatifs distincts : une carte chacun, et le profil d'un autre indicatif n'y met rien
        let calls = ["F4JCF", "F4JCF/P", "FR/F4JCF/P", "f4jcf/p "];
        let l: Vec<Qso> = calls.iter().map(|c| Qso { call: "F5AAA".into(), station_callsign: c.to_string(), ..Default::default() }).collect();
        let d = cards(&l, 6);
        assert_eq!(d.iter().map(|c| (c[0].station_callsign.as_str(), c.len())).collect::<Vec<_>>(), [("F4JCF", 1), ("F4JCF/P", 2), ("FR/F4JCF/P", 1)]);
        let home = Profile { station_callsign: "F4JCF".into(), my_city: "Paris".into(), ..Default::default() };
        assert_eq!(fill("{MYCALL} {MYCITY}", &d[0], Some(&home)), "F4JCF Paris");
        assert_eq!(fill("{MYCALL} {MYCITY}", &d[1], Some(&home)), "F4JCF/P ");
        assert_eq!(fill("{MYCALL} {MYCITY}", &d[2], Some(&home)), "FR/F4JCF/P ");
        let mut r = Renderer::default();
        let (img, boxes) = r.render(&t, &c[1], None, 700);
        assert_eq!(img.width(), 700);
        assert_eq!(boxes.len(), t.items.len() + 1);
        let dir = std::env::temp_dir().join("ondelog-qsl-test");
        let _ = std::fs::create_dir_all(&dir);
        assert_eq!(export_png(&mut r, &t, &c, None, &dir).unwrap(), 3);
        let pdf = dir.join("cartes.pdf");
        export_pdf(&mut r, &t, &c, None, &pdf).unwrap();
        let b = std::fs::read(&pdf).unwrap();
        assert!(b.starts_with(b"%PDF-1.4") && b.ends_with(b"%%EOF\n"));
    }
}

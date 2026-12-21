//! Bilan annuel : chiffres de l'année (QSO, pays, bandes, modes, activations, QSL, records), carte
//! des contacts, et un PDF A4 de deux pages à garder ou à montrer au club.
use crate::award;
use crate::carte_ui::qso_pos;
use crate::db::Qso;
use crate::qsl;
use crate::{carte, dxcc, refs, solar};
use eframe::egui::{self, RichText};
use image::RgbaImage;
use std::collections::{BTreeMap, HashMap, HashSet};

const MOIS: [&str; 12] = ["janv.", "févr.", "mars", "avril", "mai", "juin", "juil.", "août", "sept.", "oct.", "nov.", "déc."];

#[derive(Default, Clone)]
pub struct Stats {
    pub year: String,
    pub call: String,
    pub qsos: usize,
    pub calls: usize,
    pub dxcc: usize,
    pub new_dxcc: Vec<String>,
    /// le carnet a des QSO d'avant cette année (sinon « nouveaux pays » n'a pas de sens)
    pub has_before: bool,
    pub continents: BTreeMap<String, usize>,
    pub months: [usize; 12],
    pub bands: Vec<(String, usize)>,
    pub modes: Vec<(String, usize)>,
    pub qsl: (usize, usize, usize),
    /// (indicatif, km, bande, date)
    pub odx: Option<(String, f64, String, String)>,
    pub best_day: Option<(String, usize)>,
    /// (date, programme, référence, QSO)
    pub activations: Vec<(String, String, String, usize)>,
    pub act_refs: usize,
    pub chased_refs: usize,
    pub top_dxcc: Vec<(String, usize)>,
    pub top_calls: Vec<(String, usize)>,
    /// (lat, lon, bande)
    pub points: Vec<(f64, f64, String)>,
    pub home: Option<(f64, f64)>,
}

/// Années présentes dans le carnet, la plus récente d'abord
pub fn years(qsos: &[Qso]) -> Vec<String> {
    let mut y: Vec<String> = qsos
        .iter()
        .filter(|q| !q.deleted && q.start.len() >= 4)
        .filter_map(|q| q.start.get(..4).map(|y| y.to_string()))
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    y.sort_by(|a, b| b.cmp(a));
    y
}

/// Indicatifs de station utilisés dans le carnet
pub fn station_calls(qsos: &[Qso]) -> Vec<String> {
    let mut v: Vec<String> = qsos
        .iter()
        .filter(|q| !q.deleted && !q.station_callsign.trim().is_empty())
        .map(|q| q.station_callsign.trim().to_uppercase())
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    v.sort();
    v
}

fn top(m: HashMap<String, usize>, n: usize) -> Vec<(String, usize)> {
    let mut v: Vec<(String, usize)> = m.into_iter().collect();
    v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    v.truncate(n);
    v
}

pub fn compute(all: &[Qso], year: &str, call: &str, home: Option<(f64, f64)>) -> Stats {
    let mine = |q: &&Qso| !q.deleted && (call.is_empty() || q.station_callsign.trim().eq_ignore_ascii_case(call));
    let list: Vec<&Qso> = all.iter().filter(mine).filter(|q| q.start.starts_with(year)).collect();
    let before: HashSet<u32> = all
        .iter()
        .filter(mine)
        .filter(|q| q.start.as_str() < year)
        .filter_map(crate::awards::qso_dxcc)
        .collect();
    let mut s = Stats { year: year.into(), call: call.into(), qsos: list.len(), home, ..Default::default() };
    let mut calls = HashSet::new();
    let mut ents: HashMap<String, usize> = HashMap::new();
    let mut ent_set: HashSet<u32> = HashSet::new();
    let mut new_ents: BTreeMap<String, ()> = BTreeMap::new();
    let mut bands: HashMap<String, usize> = HashMap::new();
    let mut modes: HashMap<String, usize> = HashMap::new();
    let mut days: HashMap<String, usize> = HashMap::new();
    let mut tcalls: HashMap<String, usize> = HashMap::new();
    let mut acts: BTreeMap<(String, String, String), usize> = BTreeMap::new();
    let mut chased = HashSet::new();
    for q in &list {
        let c = q.call.trim().to_uppercase();
        calls.insert(c.clone());
        *tcalls.entry(c).or_default() += 1;
        if let Some(d) = crate::awards::qso_dxcc(q) {
            ent_set.insert(d);
            if let Some(e) = dxcc::by_number(d) {
                *ents.entry(e.name.clone()).or_default() += 1;
                *s.continents.entry(e.continent.clone()).or_default() += 1;
                if !before.contains(&d) {
                    new_ents.insert(e.name.clone(), ());
                }
            }
        }
        if let Some(Ok(m)) = q.start.get(5..7).map(|m| m.parse::<usize>()) {
            if (1..=12).contains(&m) {
                s.months[m - 1] += 1;
            }
        }
        *bands.entry(q.band.to_lowercase()).or_default() += 1;
        let m = match q.mode.to_uppercase().as_str() {
            "USB" | "LSB" => "SSB".to_string(),
            x => x.to_string(),
        };
        *modes.entry(m).or_default() += 1;
        *days.entry(q.start.get(..10).unwrap_or("").to_string()).or_default() += 1;
        let y = |k: &str| matches!(q.extra.get(k).map(|s| s.as_str()), Some("Y") | Some("V"));
        s.qsl.0 += y("QSL_RCVD") as usize;
        s.qsl.1 += y("LOTW_QSL_RCVD") as usize;
        s.qsl.2 += y("EQSL_QSL_RCVD") as usize;
        if let Some((p, r)) = refs::my_ref(&q.extra) {
            *acts.entry((q.start.get(..10).unwrap_or("").to_string(), p.to_uppercase(), r.to_uppercase())).or_default() += 1;
        }
        if let Some((p, r)) = refs::their_ref(&q.extra) {
            chased.insert(format!("{p} {r}").to_uppercase());
        }
        if let Some(p) = qso_pos(q) {
            s.points.push((p.0, p.1, q.band.to_lowercase()));
            let from = solar::grid_to_latlon(&q.my_gridsquare).or(home);
            if let Some(h) = from {
                let km = carte::distance_km(h, p);
                // ODX : seulement avec un locator précis (pas le centre du pays)
                if !q.gridsquare.trim().is_empty() && s.odx.as_ref().map(|o| km > o.1).unwrap_or(true) {
                    s.odx = Some((q.call.to_uppercase(), km, q.band.clone(), q.start.get(..10).unwrap_or("").to_string()));
                }
            }
        }
    }
    s.calls = calls.len();
    s.dxcc = ent_set.len();
    s.has_before = !before.is_empty();
    s.new_dxcc = if before.is_empty() { vec![] } else { new_ents.into_keys().collect() };
    let order = |b: &str| crate::bands::BANDS.iter().position(|x| x.0 == b).unwrap_or(99);
    let mut bv: Vec<(String, usize)> = bands.into_iter().filter(|b| !b.0.is_empty()).collect();
    bv.sort_by_key(|b| order(&b.0));
    s.bands = bv;
    s.modes = top(modes, 8);
    s.best_day = top(days, 1).into_iter().next();
    s.act_refs = acts.keys().map(|k| (k.1.clone(), k.2.clone())).collect::<HashSet<_>>().len();
    s.activations = acts.into_iter().map(|((d, p, r), n)| (d, p, r, n)).collect();
    s.chased_refs = chased.len();
    s.top_dxcc = top(ents, 10);
    s.top_calls = top(tcalls, 10);
    s
}

// ---------- rendu A4 (150 dpi) ----------

const W: u32 = 1240;
const H: u32 = 1754;
const M: f32 = 70.0;
const BLUE: [u8; 4] = [20, 70, 160, 255];
const BLACK: [u8; 4] = [0, 0, 0, 255];
const GREY: [u8; 4] = [100, 100, 100, 255];
const LIGHT: [u8; 4] = [228, 236, 248, 255];

fn date_fr(d: &str) -> String {
    if d.len() >= 10 && d.is_char_boundary(10) && d[..10].is_ascii() {
        format!("{}/{}/{}", &d[8..10], &d[5..7], &d[..4])
    } else {
        d.into()
    }
}

fn header(img: &mut RgbaImage, s: &Stats, page: u32) -> f32 {
    let f = qsl::font(false);
    award::rect(img, 0.0, 0.0, W as f32, 150.0, BLUE);
    let who = if s.call.is_empty() { String::new() } else { format!(" — {}", s.call) };
    qsl::draw_line(img, &f, 54.0, M, 32.0, &format!("Bilan {}{who}", s.year), [255, 255, 255, 255], true);
    let sub = if page == 1 { "Le trafic de l'année en chiffres" } else { "Carte, pays et activations" };
    qsl::draw_line(img, &f, 24.0, M, 100.0, sub, [210, 225, 250, 255], false);
    let p = format!("{page}/2");
    let w = qsl::text_width(&f, 22.0, &p);
    qsl::draw_line(img, &f, 22.0, W as f32 - M - w, 104.0, &p, [210, 225, 250, 255], false);
    185.0
}

fn footer(img: &mut RgbaImage) {
    let f = qsl::font(false);
    let t = format!("Bilan établi avec OndeLog le {}", chrono::Local::now().format("%d/%m/%Y"));
    qsl::draw_line(img, &f, 16.0, M, H as f32 - 50.0, &t, GREY, false);
}

fn section(img: &mut RgbaImage, y: &mut f32, t: &str) {
    let f = qsl::font(false);
    qsl::draw_line(img, &f, 28.0, M, *y, t, BLUE, true);
    *y += 40.0;
    award::rect(img, M, *y, W as f32 - M, *y + 3.0, BLUE);
    *y += 16.0;
}

/// Tuile chiffre : grand nombre et légende
fn tile(img: &mut RgbaImage, x: f32, y: f32, w: f32, n: &str, label: &str) {
    let f = qsl::font(false);
    award::rect(img, x, y, x + w, y + 120.0, LIGHT);
    let nw = qsl::text_width(&f, 50.0, n);
    qsl::draw_line(img, &f, 50.0, x + (w - nw) / 2.0, y + 12.0, n, BLUE, true);
    for (i, l) in award::wrap(label, 19.0, w - 16.0).iter().take(2).enumerate() {
        let lw = qsl::text_width(&f, 19.0, l);
        qsl::draw_line(img, &f, 19.0, x + (w - lw) / 2.0, y + 74.0 + i as f32 * 21.0, l, GREY, false);
    }
}

/// Barres horizontales : libellé, barre, valeur
fn hbars(img: &mut RgbaImage, x: f32, y: &mut f32, w: f32, rows: &[(String, usize)], color: impl Fn(&str) -> [u8; 4]) {
    let f = qsl::font(false);
    let max = rows.iter().map(|r| r.1).max().unwrap_or(1).max(1) as f32;
    for (l, n) in rows {
        qsl::draw_line(img, &f, 19.0, x, *y, l, BLACK, false);
        let bx = x + 95.0;
        let bw = (w - 95.0 - 70.0) * *n as f32 / max;
        award::rect(img, bx, *y + 4.0, bx + bw.max(2.0), *y + 22.0, color(l));
        qsl::draw_line(img, &f, 18.0, bx + bw + 8.0, *y + 1.0, &n.to_string(), GREY, false);
        *y += 28.0;
    }
}

fn band_color(b: &str) -> [u8; 4] {
    let [r, g, bl] = carte::band_rgb(b);
    [r, g, bl, 255]
}

pub fn render(s: &Stats) -> Vec<RgbaImage> {
    let f = qsl::font(false);
    // ---- page 1 : chiffres, mois, bandes, modes
    let mut p1 = RgbaImage::from_pixel(W, H, image::Rgba([255, 255, 255, 255]));
    let mut y = header(&mut p1, s, 1);
    let tw = (W as f32 - 2.0 * M - 3.0 * 20.0) / 4.0;
    let tiles = [
        (s.qsos.to_string(), "QSO".to_string()),
        (s.calls.to_string(), "indicatifs différents".to_string()),
        (s.dxcc.to_string(), "pays DXCC".to_string()),
        (s.continents.len().to_string(), "continents".to_string()),
        (if s.has_before { s.new_dxcc.len().to_string() } else { "—".into() }, "nouveaux pays cette année".to_string()),
        (s.activations.len().to_string(), format!("activations ({} références)", s.act_refs)),
        (s.chased_refs.to_string(), "références chassées".to_string()),
        ((s.qsl.0 + s.qsl.1 + s.qsl.2).to_string(), "QSL reçues".to_string()),
    ];
    for (i, (n, l)) in tiles.iter().enumerate() {
        let x = M + (i % 4) as f32 * (tw + 20.0);
        let ty = y + (i / 4) as f32 * 140.0;
        tile(&mut p1, x, ty, tw, n, l);
    }
    y += 300.0;
    section(&mut p1, &mut y, "QSO par mois");
    let ch = 240.0;
    let max = (*s.months.iter().max().unwrap_or(&1)).max(1) as f32;
    let bw = (W as f32 - 2.0 * M) / 12.0;
    for (i, n) in s.months.iter().enumerate() {
        let x = M + i as f32 * bw;
        let h = ch * *n as f32 / max;
        award::rect(&mut p1, x + 10.0, y + ch - h, x + bw - 10.0, y + ch, BLUE);
        if *n > 0 {
            let t = n.to_string();
            let w = qsl::text_width(&f, 18.0, &t);
            qsl::draw_line(&mut p1, &f, 18.0, x + (bw - w) / 2.0, y + ch - h - 24.0, &t, BLACK, false);
        }
        let w = qsl::text_width(&f, 17.0, MOIS[i]);
        qsl::draw_line(&mut p1, &f, 17.0, x + (bw - w) / 2.0, y + ch + 6.0, MOIS[i], GREY, false);
    }
    y += ch + 50.0;
    let col = (W as f32 - 2.0 * M - 40.0) / 2.0;
    let top = y;
    section(&mut p1, &mut y, "Bandes");
    let mut yb = y;
    hbars(&mut p1, M, &mut yb, col, &s.bands, band_color);
    let mut ym = y;
    qsl::draw_line(&mut p1, &f, 28.0, M + col + 40.0, top, "Modes", BLUE, true);
    hbars(&mut p1, M + col + 40.0, &mut ym, col, &s.modes, |_| [90, 130, 200, 255]);
    y = yb.max(ym) + 20.0;
    section(&mut p1, &mut y, "Records et QSL");
    let mut rec = vec![];
    if let Some((c, km, b, d)) = &s.odx {
        rec.push(format!("Contact le plus lointain : {c}, {:.0} km sur {b}, le {}", km, date_fr(d)));
    }
    if let Some((d, n)) = &s.best_day {
        rec.push(format!("Meilleure journée : {n} QSO le {}", date_fr(d)));
    }
    let conts: Vec<String> = s.continents.iter().map(|(c, n)| format!("{c} {n}")).collect();
    if !conts.is_empty() {
        rec.push(format!("Par continent : {}", conts.join(" · ")));
    }
    rec.push(format!("QSL reçues : papier {}, LoTW {}, eQSL {}", s.qsl.0, s.qsl.1, s.qsl.2));
    for r in rec {
        for l in award::wrap(&r, 21.0, W as f32 - 2.0 * M) {
            if y > H as f32 - 90.0 {
                break;
            }
            qsl::draw_line(&mut p1, &f, 21.0, M, y, &l, BLACK, false);
            y += 30.0;
        }
    }
    footer(&mut p1);

    // ---- page 2 : carte, pays, stations, activations
    let mut p2 = RgbaImage::from_pixel(W, H, image::Rgba([255, 255, 255, 255]));
    let mut y = header(&mut p2, s, 2);
    let mw = (W as f32 - 2.0 * M) as u32;
    let map = world(s, mw, mw / 2);
    image::imageops::overlay(&mut p2, &map, M as i64, y as i64);
    award::frame(&mut p2, M, y, M + mw as f32, y + (mw / 2) as f32, 2.0, GREY);
    y += (mw / 2) as f32 + 12.0;
    let mut x = M;
    for b in carte::LEGEND {
        if !s.bands.iter().any(|x| x.0 == *b) {
            continue;
        }
        award::disc(&mut p2, x + 7.0, y + 11.0, 7.0, 0.0, band_color(b));
        qsl::draw_line(&mut p2, &f, 17.0, x + 18.0, y, b, BLACK, false);
        x += 30.0 + qsl::text_width(&f, 17.0, b);
    }
    y += 40.0;
    let top = y;
    section(&mut p2, &mut y, "Pays les plus contactés");
    let mut yl = y;
    for (n, c) in &s.top_dxcc {
        qsl::draw_line(&mut p2, &f, 19.0, M, yl, n, BLACK, false);
        let t = c.to_string();
        qsl::draw_line(&mut p2, &f, 19.0, M + col - qsl::text_width(&f, 19.0, &t), yl, &t, GREY, false);
        yl += 27.0;
    }
    let mut yr = y;
    qsl::draw_line(&mut p2, &f, 28.0, M + col + 40.0, top, "Stations les plus contactées", BLUE, true);
    for (n, c) in &s.top_calls {
        qsl::draw_line(&mut p2, &f, 19.0, M + col + 40.0, yr, n, BLACK, false);
        let t = c.to_string();
        qsl::draw_line(&mut p2, &f, 19.0, W as f32 - M - qsl::text_width(&f, 19.0, &t), yr, &t, GREY, false);
        yr += 27.0;
    }
    y = yl.max(yr) + 16.0;
    if !s.new_dxcc.is_empty() {
        section(&mut p2, &mut y, &format!("Nouveaux pays en {} ({})", s.year, s.new_dxcc.len()));
        for l in award::wrap(&s.new_dxcc.join(", "), 19.0, W as f32 - 2.0 * M).iter().take(5) {
            qsl::draw_line(&mut p2, &f, 19.0, M, y, l, BLACK, false);
            y += 27.0;
        }
        y += 10.0;
    }
    if !s.activations.is_empty() {
        section(&mut p2, &mut y, &format!("Activations ({})", s.activations.len()));
        let room = ((H as f32 - 90.0 - y) / 26.0).max(0.0) as usize;
        let per_col = room.max(1);
        let cols = 2;
        let shown = s.activations.len().min(per_col * cols);
        for (i, (d, p, r, n)) in s.activations.iter().take(shown).enumerate() {
            let cx = M + (i / per_col) as f32 * (col + 40.0);
            let cy = y + (i % per_col) as f32 * 26.0;
            if i == shown - 1 && shown < s.activations.len() {
                qsl::draw_line(&mut p2, &f, 18.0, cx, cy, &format!("… et {} autres", s.activations.len() - shown + 1), GREY, false);
                break;
            }
            qsl::draw_line(&mut p2, &f, 18.0, cx, cy, &format!("{}  {p} {r}", date_fr(d)), BLACK, false);
            let t = format!("{n} QSO");
            qsl::draw_line(&mut p2, &f, 18.0, cx + col - qsl::text_width(&f, 18.0, &t), cy, &t, GREY, false);
        }
    }
    footer(&mut p2);
    vec![p1, p2]
}

/// Carte du monde de l'année : terres claires, un point par QSO coloré selon la bande
fn world(s: &Stats, w: u32, h: u32) -> RgbaImage {
    static MAP: &[u8] = include_bytes!("../assets/carte.png");
    let src = image::load_from_memory(MAP).map(|i| i.to_luma8()).unwrap_or_else(|_| image::GrayImage::new(4096, 2048));
    let small = image::imageops::resize(&src, w, h, image::imageops::FilterType::Triangle);
    let mut img = RgbaImage::new(w, h);
    for (x, y, p) in small.enumerate_pixels() {
        let v = p.0[0];
        let c = if v > 200 {
            [232, 228, 214, 255]
        } else if v > 64 {
            [170, 170, 170, 255]
        } else {
            [205, 225, 245, 255]
        };
        img.put_pixel(x, y, image::Rgba(c));
    }
    let to = |la: f64, lo: f64| (((lo + 180.0) / 360.0 * w as f64) as f32, ((90.0 - la) / 180.0 * h as f64) as f32);
    let mut seen = HashSet::new();
    for (la, lo, b) in &s.points {
        if !seen.insert(((la * 4.0) as i32, (lo * 4.0) as i32, b.clone())) {
            continue;
        }
        let (x, y) = to(*la, *lo);
        award::disc(&mut img, x, y, 5.5, 0.0, [40, 40, 40, 200]);
        award::disc(&mut img, x, y, 4.5, 0.0, band_color(b));
    }
    if let Some((la, lo)) = s.home {
        let (x, y) = to(la, lo);
        award::disc(&mut img, x, y, 9.0, 6.0, [200, 0, 0, 255]);
        award::disc(&mut img, x, y, 3.0, 0.0, [200, 0, 0, 255]);
    }
    img
}

// ---------- fenêtre ----------

#[derive(Default)]
pub struct BilanUi {
    pub open: bool,
    year: String,
    call: String,
    stats: Option<(String, Stats)>,
    preview: Option<(String, Vec<egui::TextureHandle>)>,
    msg: String,
}

impl super::App {
    pub(crate) fn bilan_window(&mut self, ctx: &egui::Context) {
        if !self.bilan.open {
            return;
        }
        let years = years(&self.qsos);
        let calls = station_calls(&self.qsos);
        let mut b = std::mem::take(&mut self.bilan);
        if b.year.is_empty() || !years.contains(&b.year) {
            // en janvier, le bilan de l'année qui vient de finir
            let now = chrono::Utc::now();
            let y = if now.format("%m").to_string() == "01" { (now.format("%Y").to_string().parse::<i32>().unwrap_or(2026) - 1).to_string() } else { now.format("%Y").to_string() };
            b.year = if years.contains(&y) { y } else { years.first().cloned().unwrap_or(y) };
        }
        let key = format!("{}|{}|{}|{}", b.year, b.call, self.qsos.len(), self.qsos.iter().map(|q| q.updated_at).max().unwrap_or(0));
        if b.stats.as_ref().map(|s| s.0 != key).unwrap_or(true) {
            let home = self.carte_home();
            b.stats = Some((key.clone(), compute(&self.qsos, &b.year, &b.call, home)));
        }
        let mut open = true;
        let mut save = false;
        let mut show = false;
        egui::Window::new(crate::i18n::tr("📊 Bilan annuel"))
            .open(&mut open)
            .default_size([760.0, 640.0])
            .resizable(true)
            .default_rect(crate::theme::full_rect()).show(ctx, |ui| {
            ui.set_min_height(crate::theme::full_rect().height() - 70.0);
                ui.horizontal(|ui| {
                    ui.label(crate::i18n::tr("Année"));
                    egui::ComboBox::from_id_salt("bilan_y").selected_text(&b.year).show_ui(ui, |ui| {
                        for y in &years {
                            ui.selectable_value(&mut b.year, y.clone(), y);
                        }
                    });
                    ui.label(crate::i18n::tr("Indicatif"));
                    egui::ComboBox::from_id_salt("bilan_c")
                        .selected_text(if b.call.is_empty() { crate::i18n::tr("tous") } else { b.call.clone() })
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut b.call, String::new(), crate::i18n::tr("tous"));
                            for c in &calls {
                                ui.selectable_value(&mut b.call, c.clone(), c);
                            }
                        });
                    if b.preview.as_ref().map(|p| p.0 == key).unwrap_or(false) {
                        if ui.button(crate::i18n::tr("Retour au résumé")).clicked() {
                            b.preview = None;
                        }
                    } else if ui.button(crate::i18n::tr("Aperçu du PDF")).clicked() {
                        show = true;
                    }
                    if ui.add(super::theme::primary("📄 Enregistrer le PDF…")).clicked() {
                        save = true;
                    }
                });
                if !b.msg.is_empty() {
                    ui.label(RichText::new(crate::i18n::tr(&b.msg)).small());
                }
                ui.separator();
                let s = &b.stats.as_ref().unwrap().1;
                egui::ScrollArea::vertical().show(ui, |ui| {
                    if let Some((_, tex)) = b.preview.as_ref().filter(|p| p.0 == key) {
                        for t in tex {
                            let w = ui.available_width().min(700.0);
                            ui.add(egui::Image::new(t).fit_to_exact_size(egui::vec2(w, w * H as f32 / W as f32)));
                            ui.add_space(8.0);
                        }
                        return;
                    }
                    let big = |ui: &mut egui::Ui, n: String, l: &str| {
                        ui.vertical(|ui| {
                            ui.label(RichText::new(n).size(26.0).strong().color(super::theme::ACCENT()));
                            ui.label(RichText::new(crate::i18n::tr(l)).color(super::theme::MUTED()));
                        });
                    };
                    ui.horizontal_wrapped(|ui| {
                        big(ui, s.qsos.to_string(), "QSO");
                        ui.add_space(18.0);
                        big(ui, s.calls.to_string(), "indicatifs");
                        ui.add_space(18.0);
                        big(ui, s.dxcc.to_string(), "pays DXCC");
                        ui.add_space(18.0);
                        big(ui, if s.has_before { s.new_dxcc.len().to_string() } else { "—".into() }, "nouveaux pays");
                        ui.add_space(18.0);
                        big(ui, s.activations.len().to_string(), "activations");
                        ui.add_space(18.0);
                        big(ui, s.chased_refs.to_string(), "références chassées");
                    });
                    ui.add_space(8.0);
                    if let Some((c, km, band, d)) = &s.odx {
                        ui.label(crate::i18n::tr(format!("Contact le plus lointain : {c}, {:.0} km sur {band}, le {}", km, date_fr(d))));
                    }
                    if let Some((d, n)) = &s.best_day {
                        ui.label(crate::i18n::tr(format!("Meilleure journée : {n} QSO le {}", date_fr(d))));
                    }
                    ui.label(crate::i18n::tr(format!("QSL reçues : papier {}, LoTW {}, eQSL {}", s.qsl.0, s.qsl.1, s.qsl.2)));
                    ui.add_space(6.0);
                    ui.label(RichText::new(crate::i18n::tr("Par mois")).strong());
                    ui.horizontal(|ui| {
                        for (i, n) in s.months.iter().enumerate() {
                            ui.label(crate::i18n::tr(format!("{} {n}", MOIS[i])));
                        }
                    });
                    ui.label(RichText::new(crate::i18n::tr("Par bande")).strong());
                    ui.label(s.bands.iter().map(|(b, n)| format!("{b} {n}")).collect::<Vec<_>>().join(" · "));
                    ui.label(RichText::new(crate::i18n::tr("Par mode")).strong());
                    ui.label(s.modes.iter().map(|(b, n)| format!("{b} {n}")).collect::<Vec<_>>().join(" · "));
                    if !s.new_dxcc.is_empty() {
                        ui.label(RichText::new(crate::i18n::tr(format!("Nouveaux pays en {}", s.year))).strong());
                        ui.label(s.new_dxcc.join(", "));
                    }
                });
            });
        if show || save {
            let s = b.stats.as_ref().unwrap().1.clone();
            let pages = render(&s);
            if show {
                let tex = pages
                    .iter()
                    .enumerate()
                    .map(|(i, p)| {
                        let small = image::imageops::resize(p, W / 2, H / 2, image::imageops::FilterType::Triangle);
                        let ci = egui::ColorImage::from_rgba_unmultiplied([small.width() as usize, small.height() as usize], small.as_raw());
                        ctx.load_texture(format!("bilan{i}"), ci, egui::TextureOptions::LINEAR)
                    })
                    .collect();
                b.preview = Some((key.clone(), tex));
            }
            if save {
                let name = format!("bilan_{}{}.pdf", s.year, if s.call.is_empty() { String::new() } else { format!("_{}", s.call.replace('/', "-")) });
                if let Some(p) = rfd::FileDialog::new().add_filter("PDF", &["pdf"]).set_file_name(name).save_file() {
                    b.msg = match award::pdf_sized(&pages, &p, 595.28, 841.89) {
                        Ok(_) => format!("Bilan enregistré : {}", p.display()),
                        Err(e) => format!("Erreur : {e}"),
                    };
                }
            }
        }
        b.open = open;
        self.bilan = b;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bilan() {
        let mut log = vec![];
        for (c, d, b, g, ex) in [
            ("F5ABC", "2025-06-01 10:00:00", "40m", "JN33", ""),
            ("JA1XYZ", "2026-03-02 08:00:00", "15m", "PM95", "Y"),
            ("JA1XYZ", "2026-03-02 09:00:00", "20m", "PM95", ""),
            ("F5ABC", "2026-07-14 12:00:00", "40m", "JN33", ""),
            ("VK2ABC", "2026-07-14 13:00:00", "20m", "QF56", ""),
        ] {
            let mut q = Qso { call: c.into(), start: d.into(), band: b.into(), mode: "SSB".into(), gridsquare: g.into(), station_callsign: "F4JCF".into(), ..Default::default() };
            if !ex.is_empty() {
                q.extra.insert("QSL_RCVD".into(), ex.into());
            }
            if c == "F5ABC" && d.starts_with("2026") {
                q.extra.insert("MY_POTA_REF".into(), "FR-2477".into());
            }
            log.push(q);
        }
        let s = compute(&log, "2026", "", Some((43.7, 7.25)));
        assert_eq!(s.qsos, 4);
        assert_eq!(s.calls, 3);
        assert_eq!(s.dxcc, 3);
        assert_eq!(s.new_dxcc, vec!["Australia".to_string(), "Japan".to_string()]);
        assert_eq!(s.months[2], 2);
        assert_eq!(s.best_day.as_ref().map(|d| d.1), Some(2));
        assert_eq!(s.activations.len(), 1);
        assert_eq!(s.qsl.0, 1);
        assert_eq!(s.odx.as_ref().map(|o| o.0.as_str()), Some("VK2ABC"));
        assert_eq!(years(&log), vec!["2026", "2025"]);
        let pages = render(&s);
        assert_eq!(pages.len(), 2);
        if let Ok(p) = std::env::var("ONDELOG_BILAN_PNG") {
            pages[0].save(format!("{p}1.png")).unwrap();
            pages[1].save(format!("{p}2.png")).unwrap();
        }
    }
}

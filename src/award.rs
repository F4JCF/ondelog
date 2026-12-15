//! Diplômes : modèle personnalisable, rendu en image (A4 paysage), export PNG et PDF.
use crate::qsl::{draw_line, font, text_width};
use image::{Rgba, RgbaImage};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Qui reçoit le diplôme : un chasseur qui m'a contacté en activation, ou un activateur que j'ai chassé
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum Kind {
    #[default]
    Chaser,
    Activator,
}

/// Les chiffres d'une station, issus du classement
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Recipient {
    pub kind: Kind,
    pub call: String,
    pub name: String,
    /// chasseur : activations différentes ; activateur : références chassées
    pub count: usize,
    pub qsos: usize,
    pub refs: Vec<String>,
    pub programs: Vec<String>,
    pub first: String,
    pub last: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Template {
    pub title: String,
    pub sub_chaser: String,
    pub body_chaser: String,
    pub sub_activator: String,
    pub body_activator: String,
    /// sous la signature
    pub signature: String,
    /// paliers : (seuil, nom), du plus petit au plus grand
    pub levels: Vec<(usize, String)>,
    pub bg_top: [u8; 3],
    pub bg_bottom: [u8; 3],
    pub frame: [u8; 3],
    pub accent: [u8; 3],
    pub text: [u8; 3],
    pub bg_image: String,
    /// voile clair sur la photo de fond (0 à 255)
    pub bg_veil: u8,
    pub logo: String,
    pub next_num: u32,
    /// indicatif qui signe (vide : celui du profil)
    pub mycall: String,
}

impl Default for Template {
    fn default() -> Self {
        Template {
            title: "DIPLÔME".into(),
            sub_chaser: "Chasseur fidèle · {LEVEL}".into(),
            body_chaser: "pour avoir contacté {MYCALL} lors de {COUNT} activations différentes ({QSO} QSO, {NREFS} références : {REFS}), du {FIRST} au {LAST}.".into(),
            sub_activator: "Activateur remarquable · {LEVEL}".into(),
            body_activator: "en remerciement des {QSO} QSO réalisés avec {MYCALL} depuis {COUNT} références différentes ({REFS}), du {FIRST} au {LAST}.".into(),
            signature: "{MYCALL}".into(),
            levels: vec![
                (1, "Mention".into()),
                (3, "Bronze".into()),
                (5, "Argent".into()),
                (10, "Or".into()),
                (25, "Platine".into()),
            ],
            bg_top: [253, 249, 236],
            bg_bottom: [238, 226, 196],
            frame: [19, 58, 110],
            accent: [176, 128, 16],
            text: [34, 34, 44],
            bg_image: String::new(),
            bg_veil: 170,
            logo: String::new(),
            next_num: 1,
            mycall: String::new(),
        }
    }
}

impl Template {
    pub fn path() -> PathBuf {
        crate::settings::data_dir().join("diplome.json")
    }
    pub fn load() -> Template {
        std::fs::read_to_string(Self::path())
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }
    pub fn save(&self) {
        let _ = std::fs::write(Self::path(), serde_json::to_string_pretty(self).unwrap_or_default());
    }
    /// Palier atteint (le plus haut seuil inférieur ou égal au compte)
    pub fn level(&self, count: usize) -> String {
        let mut l = self.levels.clone();
        l.sort_by_key(|x| x.0);
        l.iter().rev().find(|x| count >= x.0).map(|x| x.1.clone()).unwrap_or_default()
    }
}

/// Remplace les champs {…} du texte
pub fn fill(t: &str, r: &Recipient, tpl: &Template, mycall: &str, num: u32) -> String {
    let refs = if r.refs.len() > 12 {
        format!("{}…", r.refs[..12].join(", "))
    } else {
        r.refs.join(", ")
    };
    let d = |s: &str| crate::ops_ui::fr_date(s.get(..10).unwrap_or(s));
    t.replace("{CALL}", &r.call)
        .replace("{NAME}", &r.name)
        .replace("{COUNT}", &r.count.to_string())
        .replace("{QSO}", &r.qsos.to_string())
        .replace("{NREFS}", &r.refs.len().to_string())
        .replace("{REFS}", &refs)
        .replace("{PROGRAM}", &r.programs.join(", "))
        .replace("{FIRST}", &d(&r.first))
        .replace("{LAST}", &d(&r.last))
        .replace("{LEVEL}", &tpl.level(r.count))
        .replace("{MYCALL}", mycall)
        .replace("{DATE}", &chrono::Local::now().format("%d/%m/%Y").to_string())
        .replace("{NUM}", &format!("{num:04}"))
}

fn blend(img: &mut RgbaImage, x: i32, y: i32, c: [u8; 4], cov: f32) {
    if x < 0 || y < 0 || x >= img.width() as i32 || y >= img.height() as i32 {
        return;
    }
    let a = (c[3] as f32 / 255.0) * cov.clamp(0.0, 1.0);
    let p = img.get_pixel_mut(x as u32, y as u32);
    for i in 0..3 {
        p.0[i] = (p.0[i] as f32 * (1.0 - a) + c[i] as f32 * a) as u8;
    }
    p.0[3] = 255;
}

pub(crate) fn rect(img: &mut RgbaImage, x0: f32, y0: f32, x1: f32, y1: f32, c: [u8; 4]) {
    for y in y0.max(0.0) as i32..y1.min(img.height() as f32) as i32 {
        for x in x0.max(0.0) as i32..x1.min(img.width() as f32) as i32 {
            blend(img, x, y, c, 1.0);
        }
    }
}

/// Cadre (bord de largeur t)
pub(crate) fn frame(img: &mut RgbaImage, x0: f32, y0: f32, x1: f32, y1: f32, t: f32, c: [u8; 4]) {
    rect(img, x0, y0, x1, y0 + t, c);
    rect(img, x0, y1 - t, x1, y1, c);
    rect(img, x0, y0, x0 + t, y1, c);
    rect(img, x1 - t, y0, x1, y1, c);
}

/// Disque (anneau si inner > 0), bords lissés
pub(crate) fn disc(img: &mut RgbaImage, cx: f32, cy: f32, r: f32, inner: f32, c: [u8; 4]) {
    for y in (cy - r - 1.0) as i32..=(cy + r + 1.0) as i32 {
        for x in (cx - r - 1.0) as i32..=(cx + r + 1.0) as i32 {
            let d = ((x as f32 + 0.5 - cx).powi(2) + (y as f32 + 0.5 - cy).powi(2)).sqrt();
            let mut cov = (r - d + 0.5).clamp(0.0, 1.0);
            if inner > 0.0 {
                cov = cov.min((d - inner + 0.5).clamp(0.0, 1.0));
            }
            if cov > 0.0 {
                blend(img, x, y, c, cov);
            }
        }
    }
}

/// Losange plein (ornement des coins)
fn diamond(img: &mut RgbaImage, cx: f32, cy: f32, r: f32, c: [u8; 4]) {
    for y in (cy - r) as i32..=(cy + r) as i32 {
        for x in (cx - r) as i32..=(cx + r) as i32 {
            let d = (x as f32 + 0.5 - cx).abs() + (y as f32 + 0.5 - cy).abs();
            let cov = (r - d + 0.5).clamp(0.0, 1.0);
            if cov > 0.0 {
                blend(img, x, y, c, cov);
            }
        }
    }
}

/// Texte centré sur x ; renvoie la hauteur utilisée
fn centered(img: &mut RgbaImage, px: f32, cx: f32, top: f32, s: &str, c: [u8; 4], bold: bool) {
    let f = font(false);
    let w = text_width(&f, px, s);
    draw_line(img, &f, px, cx - w / 2.0, top, s, c, bold);
}

/// Coupe le texte en lignes de largeur max
pub(crate) fn wrap(s: &str, px: f32, max: f32) -> Vec<String> {
    let f = font(false);
    let mut lines = vec![];
    for para in s.split('\n') {
        let mut cur = String::new();
        for w in para.split(' ').filter(|w| !w.is_empty()) {
            let t = if cur.is_empty() { w.to_string() } else { format!("{cur} {w}") };
            if text_width(&f, px, &t) > max && !cur.is_empty() {
                lines.push(std::mem::take(&mut cur));
                cur = w.to_string();
            } else {
                cur = t;
            }
        }
        lines.push(cur);
    }
    lines
}

fn rgba(c: [u8; 3]) -> [u8; 4] {
    [c[0], c[1], c[2], 255]
}

#[derive(Default)]
pub struct Renderer {
    images: HashMap<String, Option<image::DynamicImage>>,
}

impl Renderer {
    fn image(&mut self, path: &str) -> Option<image::DynamicImage> {
        if path.is_empty() {
            return None;
        }
        self.images
            .entry(path.to_string())
            .or_insert_with(|| image::open(path).ok())
            .clone()
    }

    /// Diplôme A4 paysage, w pixels de large
    pub fn render(&mut self, t: &Template, r: &Recipient, mycall: &str, num: u32, w: u32) -> RgbaImage {
        let h = (w as f32 * 210.0 / 297.0).round() as u32;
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
        if let Some(bg) = self.image(&t.bg_image) {
            let bg = bg.resize_to_fill(w, h, image::imageops::FilterType::Triangle).to_rgba8();
            image::imageops::overlay(&mut img, &bg, 0, 0);
            let veil = [t.bg_top[0], t.bg_top[1], t.bg_top[2], t.bg_veil];
            rect(&mut img, 0.0, 0.0, wf, hf, veil);
        }
        let fr = rgba(t.frame);
        let ac = rgba(t.accent);
        let tx = rgba(t.text);
        // cadres
        let m = hf * 0.035;
        frame(&mut img, m, m, wf - m, hf - m, hf * 0.012, fr);
        let m2 = hf * 0.06;
        frame(&mut img, m2, m2, wf - m2, hf - m2, (hf * 0.003).max(1.0), ac);
        for (x, y) in [(m2, m2), (wf - m2, m2), (m2, hf - m2), (wf - m2, hf - m2)] {
            diamond(&mut img, x, y, hf * 0.018, ac);
        }
        let cx = wf / 2.0;
        let (sub, body) = match r.kind {
            Kind::Chaser => (&t.sub_chaser, &t.body_chaser),
            Kind::Activator => (&t.sub_activator, &t.body_activator),
        };
        let fl = |s: &str| fill(s, r, t, mycall, num);
        centered(&mut img, hf * 0.085, cx, hf * 0.10, &fl(&t.title), fr, true);
        centered(&mut img, hf * 0.042, cx, hf * 0.215, &fl(sub), ac, true);
        centered(&mut img, hf * 0.028, cx, hf * 0.30, "décerné à", tx, false);
        centered(&mut img, hf * 0.11, cx, hf * 0.34, &r.call, fr, true);
        if !r.name.trim().is_empty() {
            centered(&mut img, hf * 0.036, cx, hf * 0.475, r.name.trim(), tx, false);
        }
        let px = hf * 0.031;
        let mut y = hf * 0.55;
        for l in wrap(&fl(body), px, wf * 0.70) {
            centered(&mut img, px, cx, y, &l, tx, false);
            y += px * 1.45;
        }
        // sceau du palier
        let (sx, sy, sr) = (cx, hf * 0.80, hf * 0.085);
        disc(&mut img, sx, sy, sr, 0.0, ac);
        disc(&mut img, sx, sy, sr * 0.86, sr * 0.82, [255, 255, 255, 200]);
        let lvl = t.level(r.count);
        centered(&mut img, sr * 0.34, sx, sy - sr * 0.42, &lvl, [255, 255, 255, 255], true);
        centered(&mut img, sr * 0.42, sx, sy - sr * 0.02, &r.count.to_string(), [255, 255, 255, 255], true);
        // date, numéro, signature
        let f = font(false);
        let small = hf * 0.026;
        let lx = m2 + hf * 0.07;
        draw_line(&mut img, &f, small, lx, hf * 0.80, &format!("Le {}", fl("{DATE}")), tx, false);
        draw_line(&mut img, &f, small * 0.8, lx, hf * 0.85, &format!("Diplôme n° {}", fl("{NUM}")), tx, false);
        let sig = fl(&t.signature);
        let rx = wf - m2 - hf * 0.07;
        let sw = text_width(&f, small * 1.2, &sig).max(wf * 0.16);
        rect(&mut img, rx - sw, hf * 0.835, rx, hf * 0.835 + (hf * 0.002).max(1.0), tx);
        // logo en bas à droite, posé au-dessus du trait de signature
        if let Some(logo) = self.image(&t.logo) {
            let l = logo.resize((wf * 0.12) as u32, (hf * 0.15) as u32, image::imageops::FilterType::Triangle).to_rgba8();
            let x = rx - sw / 2.0 - l.width() as f32 / 2.0;
            let y = hf * 0.82 - l.height() as f32;
            image::imageops::overlay(&mut img, &l, x as i64, y as i64);
        }
        let w2 = text_width(&f, small * 1.2, &sig);
        draw_line(&mut img, &f, small * 1.2, rx - sw / 2.0 - w2 / 2.0, hf * 0.85, &sig, fr, true);
        img
    }
}

pub fn file_name(r: &Recipient) -> String {
    format!("Diplome_{}", r.call.replace(['/', '\\', ' '], "_"))
}

/// PDF A4 paysage, un diplôme par page (image JPEG pleine page)
pub fn pdf(pages: &[RgbaImage], path: &Path) -> Result<(), String> {
    pdf_sized(pages, path, 841.89, 595.28)
}

/// PDF d'images pleine page ; taille en points (A4 portrait : 595,28 × 841,89)
pub fn pdf_sized(pages: &[RgbaImage], path: &Path, pw: f32, ph: f32) -> Result<(), String> {
    let mut objs: Vec<Vec<u8>> = vec![b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(), vec![]];
    let mut kids = vec![];
    for img in pages {
        let rgb = image::DynamicImage::ImageRgba8(img.clone()).to_rgb8();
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
        let im = objs.len();
        let content = format!("q {pw} 0 0 {ph} 0 0 cm /Im{im} Do Q\n");
        let mut cs = format!("<< /Length {} >>\nstream\n", content.len()).into_bytes();
        cs.extend_from_slice(content.as_bytes());
        cs.extend_from_slice(b"endstream");
        objs.push(cs);
        let c = objs.len();
        objs.push(format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {pw} {ph}] /Resources << /XObject << /Im{im} {im} 0 R >> >> /Contents {c} 0 R >>").into_bytes());
        kids.push(objs.len());
    }
    objs[1] = format!(
        "<< /Type /Pages /Kids [{}] /Count {} >>",
        kids.iter().map(|i| format!("{i} 0 R")).collect::<Vec<_>>().join(" "),
        kids.len()
    )
    .into_bytes();
    let mut out = b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n".to_vec();
    let mut offs = vec![];
    for (i, o) in objs.iter().enumerate() {
        offs.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n", i + 1).as_bytes());
        out.extend_from_slice(o);
        out.extend_from_slice(b"\nendobj\n");
    }
    let xref = out.len();
    out.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", objs.len() + 1).as_bytes());
    for o in offs {
        out.extend_from_slice(format!("{o:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", objs.len() + 1).as_bytes());
    std::fs::write(path, out).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diplome() {
        let t = Template { logo: concat!(env!("CARGO_MANIFEST_DIR"), "/assets/icon.png").into(), ..Template::default() };
        assert_eq!(t.level(0), "");
        assert_eq!(t.level(4), "Bronze");
        assert_eq!(t.level(12), "Or");
        let r = Recipient {
            call: "DL1ABC".into(),
            name: "Hans".into(),
            count: 6,
            qsos: 9,
            refs: vec!["FR-2477".into(), "FR-7086".into()],
            first: "2026-01-02 10:00:00".into(),
            last: "2026-12-12 10:00:00".into(),
            ..Default::default()
        };
        let txt = fill(&t.body_chaser, &r, &t, "F4JCF", 7);
        assert!(txt.contains("F4JCF lors de 6 activations différentes (9 QSO, 2 références\u{a0}: FR-2477, FR-7086), du 02/01/2026 au 12/12/2026"), "{txt}");
        assert_eq!(fill("{NUM} {LEVEL}", &r, &t, "F4JCF", 7), "0007 Argent");
        let img = Renderer::default().render(&t, &r, "F4JCF", 7, 900);
        assert_eq!((img.width(), img.height()), (900, 636));
        let dir = std::env::temp_dir().join("ondelog-diplome");
        std::fs::create_dir_all(&dir).unwrap();
        img.save(dir.join("d.png")).unwrap();
        pdf(&[img.clone(), img], &dir.join("d.pdf")).unwrap();
        assert!(std::fs::read(dir.join("d.pdf")).unwrap().starts_with(b"%PDF-1.4"));
    }
}

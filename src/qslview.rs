//! QSL reçues d'un QSO, montrées dans « Modifier le QSO » : pastilles LoTW / eQSL / papier avec leur date,
//! image de la carte eQSL (téléchargée chez eQSL) et scan de la carte papier joint à la main.
//! Les images restent sur le PC (dossier qsl_recues du dossier des données), comme les enregistrements audio.
use crate::db::Qso;
use crate::settings::Settings;
use crate::theme;
use eframe::egui::{self, RichText};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

/// (nom, champ reçu, date de réception)
pub const KINDS: &[(&str, &str, &str)] = &[
    ("LoTW", "LOTW_QSL_RCVD", "LOTW_QSLRDATE"),
    ("eQSL", "EQSL_QSL_RCVD", "EQSL_QSLRDATE"),
    ("Papier", "QSL_RCVD", "QSLRDATE"),
];

fn ex<'a>(q: &'a Qso, k: &str) -> &'a str {
    q.extra.get(k).map(|s| s.as_str()).unwrap_or("")
}

/// QSL reçues : (nom, date AAAA-MM-JJ ou vide)
pub fn received(q: &Qso) -> Vec<(&'static str, String)> {
    KINDS
        .iter()
        .filter(|(_, f, _)| matches!(ex(q, f), "Y" | "V"))
        .map(|(n, _, d)| {
            let d = ex(q, d);
            let d = match (d.get(0..4), d.get(4..6), d.get(6..8)) {
                (Some(y), Some(m), Some(j)) if d.len() == 8 => format!("{y}-{m}-{j}"),
                _ => d.to_string(),
            };
            (*n, d)
        })
        .collect()
}

pub fn dir() -> PathBuf {
    crate::settings::data_dir().join("qsl_recues")
}

/// Identifiant du QSO utilisable dans un nom de fichier (il peut venir d'un fichier ADIF)
fn file_id(uuid: &str) -> String {
    uuid.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' }).collect()
}

/// Images déjà présentes pour ce QSO : (« eQSL » ou « Papier », chemin)
pub fn images(uuid: &str) -> Vec<(&'static str, PathBuf)> {
    let mut v = vec![];
    let uuid = file_id(uuid);
    for (kind, pre) in [("eQSL", "eqsl"), ("Papier", "papier")] {
        for ext in ["jpg", "png", "jpeg", "gif", "webp"] {
            let p = dir().join(format!("{pre}_{uuid}.{ext}"));
            if p.exists() {
                v.push((kind, p));
                break;
            }
        }
    }
    v
}

/// Pastilles des QSL reçues, au-dessus du volet QSL du formulaire
pub fn badges(ui: &mut egui::Ui, q: &Qso) {
    let r = received(q);
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(crate::i18n::tr("QSL reçues :")).strong());
        if r.is_empty() {
            ui.label(RichText::new(crate::i18n::tr("aucune pour l'instant")).color(theme::MUTED()));
        }
        for (n, d) in r {
            let t = if d.is_empty() { format!("✓ {n}") } else { format!("✓ {n} · {d}") };
            ui.add(egui::Label::new(RichText::new(crate::i18n::tr(t)).strong().color(theme::GREEN())).wrap_mode(egui::TextWrapMode::Extend));
        }
    });
}

/// Adresse de la page eQSL qui donne l'image de la carte reçue
fn eqsl_page(cfg: &Settings, q: &Qso) -> String {
    let base = std::env::var("ONDELOG_EQSL_URL").unwrap_or_else(|_| "https://www.eQSL.cc".into());
    let enc = |s: &str| s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-._~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect::<String>();
    let st = |a: usize, b: usize| q.start.get(a..b).unwrap_or("00").to_string();
    let mode = if q.mode.starts_with("VARA") { "DYNAMIC".to_string() } else { q.mode.clone() };
    format!(
        "{}/qslcard/GeteQSL.cfm?Username={}&Password={}&CallsignFrom={}&QSOBand={}&QSOMode={}&QSOYear={}&QSOMonth={}&QSODay={}&QSOHour={}&QSOMinute={}",
        base.trim_end_matches('/'),
        enc(cfg.eqsl_user.trim()),
        enc(&cfg.eqsl_password),
        enc(&q.call),
        enc(&q.band.to_uppercase()),
        enc(&mode),
        st(0, 4),
        st(5, 7),
        st(8, 10),
        st(11, 13),
        st(14, 16)
    )
}

/// Chemin de l'image dans la page rendue par GeteQSL.cfm
pub fn eqsl_img_src(html: &str) -> Result<String, String> {
    if html.contains("No such Username/Password") {
        return Err("identifiant ou mot de passe eQSL refusé".into());
    }
    let low = html.to_lowercase();
    if let Some(i) = low.find("<img src=\"") {
        let rest = html.get(i + 10..).unwrap_or("");
        if let Some(j) = rest.find('"') {
            return Ok(rest.get(..j).unwrap_or("").to_string());
        }
    }
    for tag in ["Error:", "Warning:"] {
        if let Some(i) = html.find(tag) {
            let rest = html.get(i + tag.len()..).unwrap_or("");
            let end = rest.find(['<', '\n']).unwrap_or(rest.len());
            return Err(format!("eQSL : {}", rest.get(..end).unwrap_or("").trim().trim_end_matches("--").trim()));
        }
    }
    Err("eQSL n'a pas rendu d'image pour ce QSO".into())
}

fn eqsl_fetch(cfg: &Settings, q: &Qso) -> Result<PathBuf, String> {
    let agent = ureq::AgentBuilder::new().timeout(std::time::Duration::from_secs(60)).user_agent(crate::lookup::AGENT).build();
    let html = agent.get(&eqsl_page(cfg, q)).call().map_err(|e| format!("eQSL injoignable : {}", crate::qslnet::net_err(e)))?.into_string().unwrap_or_default();
    let src = eqsl_img_src(&html)?;
    let base = std::env::var("ONDELOG_EQSL_URL").unwrap_or_else(|_| "https://www.eQSL.cc".into());
    let url = if src.starts_with("http") { src.clone() } else { format!("{}/{}", base.trim_end_matches('/'), src.trim_start_matches('/')) };
    let mut bytes = vec![];
    use std::io::Read;
    agent.get(&url).call().map_err(|e| format!("image eQSL : {}", crate::qslnet::net_err(e)))?.into_reader().take(20_000_000).read_to_end(&mut bytes).map_err(|e| e.to_string())?;
    let fmt = image::guess_format(&bytes).map_err(|_| "l'image eQSL est illisible".to_string())?;
    let ext = fmt.extensions_str().first().copied().unwrap_or("jpg");
    std::fs::create_dir_all(dir()).map_err(|e| e.to_string())?;
    let p = dir().join(format!("eqsl_{}.{ext}", file_id(&q.uuid)));
    std::fs::write(&p, &bytes).map_err(|e| e.to_string())?;
    Ok(p)
}

#[derive(Default)]
pub struct QslView {
    /// textures par chemin
    tex: HashMap<PathBuf, egui::TextureHandle>,
    /// état du téléchargement eQSL par QSO : None = en cours, Some(Err) = échec
    eqsl: Arc<Mutex<HashMap<String, Option<Result<(), String>>>>>,
    /// image montrée en grand
    big: Option<PathBuf>,
}

impl QslView {
    fn texture(&mut self, ctx: &egui::Context, p: &PathBuf) -> Option<egui::TextureHandle> {
        if let Some(t) = self.tex.get(p) {
            return Some(t.clone());
        }
        let img = image::open(p).ok()?.thumbnail(1600, 1200).to_rgba8();
        let ci = egui::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw());
        let t = ctx.load_texture(format!("qsl-{}", p.display()), ci, egui::TextureOptions::LINEAR);
        self.tex.insert(p.clone(), t.clone());
        Some(t)
    }
}

impl crate::App {
    /// Sous le formulaire « Modifier le QSO » : images des cartes reçues et boutons
    pub(crate) fn qsl_images(&mut self, ui: &mut egui::Ui) {
        let q = self.form.q.clone();
        if q.uuid.is_empty() {
            return;
        }
        // compte eQSL de l'indicatif utilisé pour ce QSO, jamais celui d'un autre indicatif
        let st = crate::qslnet::station(&q);
        let cfg = self.shared.settings();
        let cfg = if st.is_empty() { Some(cfg) } else { crate::qslnet::settings_for(&cfg, &st) }.unwrap_or_default();
        let eqsl_rcvd = matches!(ex(&q, "EQSL_QSL_RCVD"), "Y" | "V");
        let imgs = images(&q.uuid);
        let has_eqsl = imgs.iter().any(|(k, _)| *k == "eQSL");
        let has_paper = imgs.iter().any(|(k, _)| *k == "Papier");
        let eqsl_ok = !cfg.eqsl_user.trim().is_empty() && !cfg.eqsl_password.is_empty();
        // carte eQSL reçue : téléchargée une fois, toute seule, à l'ouverture du QSO
        let state = self.qslv.eqsl.lock().unwrap().get(&q.uuid).cloned();
        if eqsl_rcvd && eqsl_ok && !has_eqsl && state.is_none() {
            self.qslv.eqsl.lock().unwrap().insert(q.uuid.clone(), None);
            let (m, ctx, cfg2, q2) = (self.qslv.eqsl.clone(), ui.ctx().clone(), cfg.clone(), q.clone());
            std::thread::spawn(move || {
                let r = eqsl_fetch(&cfg2, &q2).map(|_| ());
                m.lock().unwrap().insert(q2.uuid.clone(), Some(r));
                ctx.request_repaint();
            });
        }
        let state = self.qslv.eqsl.lock().unwrap().get(&q.uuid).cloned();
        let ctx = ui.ctx().clone();
        let mut open: Option<PathBuf> = None;
        let mut remove: Option<PathBuf> = None;
        if !imgs.is_empty() {
            ui.horizontal_wrapped(|ui| {
                for (k, p) in &imgs {
                    if let Some(t) = self.qslv.texture(&ctx, p) {
                        let sz = t.size_vec2();
                        let h = 110.0_f32;
                        let w = (h * sz.x / sz.y.max(1.0)).min(ui.available_width().max(60.0));
                        ui.vertical(|ui| {
                            let r = ui.add(egui::Image::new((t.id(), egui::vec2(w, w * sz.y / sz.x.max(1.0)))).corner_radius(3.0).sense(egui::Sense::click()));
                            if r.on_hover_text(crate::i18n::tr("Cliquer pour voir la carte en grand")).clicked() {
                                open = Some(p.clone());
                            }
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(crate::i18n::tr(format!("Carte {k}"))).small().color(theme::MUTED()));
                                if ui.small_button("🗑").on_hover_text(crate::i18n::tr("Retirer cette image (le QSO reste marqué reçu)")).clicked() {
                                    remove = Some(p.clone());
                                }
                            });
                        });
                    }
                }
            });
        }
        ui.horizontal_wrapped(|ui| {
            match &state {
                Some(None) => {
                    ui.spinner();
                    ui.label(RichText::new(crate::i18n::tr("Téléchargement de la carte eQSL…")).small().color(theme::MUTED()));
                }
                Some(Some(Err(e))) if !has_eqsl => {
                    ui.label(RichText::new(crate::i18n::tr(format!("Carte eQSL : {e}"))).small().color(theme::ORANGE()));
                    if ui.small_button(crate::i18n::tr("Réessayer")).clicked() {
                        self.qslv.eqsl.lock().unwrap().remove(&q.uuid);
                    }
                }
                _ => {}
            }
            if eqsl_rcvd && !eqsl_ok && !has_eqsl {
                ui.label(RichText::new(crate::i18n::tr(format!("Carte eQSL : compte eQSL de {st} à renseigner (Paramètres › QSL en ligne)"))).small().color(theme::MUTED()));
            }
            let label = if has_paper { "Remplacer le scan de la carte papier…" } else { "📎 Joindre le scan de la carte papier…" };
            if ui.small_button(crate::i18n::tr(label)).on_hover_text(crate::i18n::tr("Image (JPEG, PNG) de la carte reçue : elle est copiée dans le dossier des données et le QSO est marqué QSL papier reçue")).clicked() {
                if let Some(src) = rfd::FileDialog::new().add_filter("Image", &["jpg", "jpeg", "png", "gif", "webp"]).pick_file() {
                    let ext = src.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_else(|| "jpg".into());
                    for (k, p) in &imgs {
                        if *k == "Papier" {
                            let _ = std::fs::remove_file(p);
                            self.qslv.tex.remove(p);
                        }
                    }
                    let dst = dir().join(format!("papier_{}.{ext}", file_id(&q.uuid)));
                    match std::fs::create_dir_all(dir()).and_then(|_| std::fs::copy(&src, &dst)) {
                        Ok(_) => {
                            self.qslv.tex.remove(&dst);
                            let f = &mut self.form.q;
                            if !matches!(ex(f, "QSL_RCVD"), "Y" | "V") {
                                f.extra.insert("QSL_RCVD".into(), "Y".into());
                                f.extra.insert("QSLRDATE".into(), chrono::Utc::now().format("%Y%m%d").to_string());
                                self.toast("Scan joint : QSL papier marquée reçue (Enregistrer les modifications pour le garder)");
                            }
                        }
                        Err(e) => self.toast(format!("Scan non copié : {e}")),
                    }
                }
            }
        });
        if let Some(p) = remove {
            let _ = std::fs::remove_file(&p);
            self.qslv.tex.remove(&p);
        }
        if open.is_some() {
            self.qslv.big = open;
        }
    }

    /// Carte reçue en grand
    pub(crate) fn qsl_big_window(&mut self, ctx: &egui::Context) {
        let Some(p) = self.qslv.big.clone() else { return };
        let Some(t) = self.qslv.texture(ctx, &p) else {
            self.qslv.big = None;
            return;
        };
        let mut open = true;
        egui::Window::new(crate::i18n::tr("Carte QSL reçue")).open(&mut open).default_width(820.0).show(ctx, |ui| {
            let sz = t.size_vec2();
            let w = ui.available_width().clamp(200.0, sz.x.max(200.0));
            ui.add(egui::Image::new((t.id(), egui::vec2(w, w * sz.y / sz.x.max(1.0)))).corner_radius(4.0));
            if ui.button(crate::i18n::tr("Ouvrir avec le visualiseur d'images")).clicked() {
                crate::qsl::open_file(&p);
            }
        });
        if !open {
            self.qslv.big = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identifiant_de_fichier() {
        assert_eq!(file_id("3f2a9c1e-5b7d"), "3f2a9c1e-5b7d");
        assert_eq!(file_id("../../a\\b"), "______a_b");
    }

    #[test]
    fn page_eqsl() {
        let html = r#"<html><body><CENTER><img src="/CFFileServlet/_cf_image/_cfimg123.PNG" alt="" /></CENTER></body></html>"#;
        assert_eq!(eqsl_img_src(html).unwrap(), "/CFFileServlet/_cf_image/_cfimg123.PNG");
        assert!(eqsl_img_src("Error: No match on eQSL_User/eQSL_Pswd").unwrap_err().contains("No match"));
        let mut q = Qso::default();
        q.extra.insert("LOTW_QSL_RCVD".into(), "Y".into());
        q.extra.insert("LOTW_QSLRDATE".into(), "20261002".into());
        q.extra.insert("QSL_RCVD".into(), "N".into());
        assert_eq!(received(&q), vec![("LoTW", "2026-10-02".to_string())]);
    }
}

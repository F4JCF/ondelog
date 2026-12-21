//! Sauvegarde automatique sur clé USB : après chaque QSO noté, modifié ou effacé, tout le carnet est copié sur la clé
//! (fichier ADIF lisible par tous les logiciels + copie de la base OndeLog), avec une copie datée par jour.
use crate::db::Qso;
use crate::theme;
use eframe::egui::{self, RichText};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const ADIF_NAME: &str = "ondelog-carnet.adi";
pub const DB_NAME: &str = "ondelog-base.sqlite";

#[derive(Default, Clone)]
pub struct Status {
    /// dernière sauvegarde réussie : (heure locale, nombre de QSO)
    pub last_ok: Option<(chrono::DateTime<chrono::Local>, usize)>,
    pub err: Option<String>,
    /// clé absente au dernier essai
    pub missing: bool,
    /// état du carnet sauvegardé avec succès (nombre, dernière modification)
    pub saved_key: Option<(usize, i64)>,
}

#[derive(Default)]
pub struct UsbBak {
    pub open: bool,
    pub st: Arc<Mutex<Status>>,
    busy: Arc<AtomicBool>,
    /// dernier état du carnet vu, et depuis quand (sauvegarde 3 s après le dernier changement)
    seen: Option<((usize, i64), Instant)>,
    last_try: Option<Instant>,
    force: bool,
}

/// Lecteurs amovibles probables : Linux /media/<user>/* et /run/media/<user>/*, Windows D: à Z:
pub fn candidates() -> Vec<PathBuf> {
    let mut v = vec![];
    if cfg!(windows) {
        for l in b'D'..=b'Z' {
            let p = PathBuf::from(format!("{}:\\", l as char));
            if p.exists() {
                v.push(p);
            }
        }
    } else {
        let user = std::env::var("USER").unwrap_or_default();
        for base in [format!("/media/{user}"), format!("/run/media/{user}"), "/media".into(), "/mnt".into()] {
            if let Ok(rd) = std::fs::read_dir(&base) {
                for e in rd.flatten() {
                    let p = e.path();
                    if p.is_dir() && !v.contains(&p) && p.file_name().map(|n| n != user.as_str()).unwrap_or(true) {
                        v.push(p);
                    }
                }
            }
        }
    }
    v
}

/// Le dossier de sauvegarde est utilisable si son lecteur est branché (le dossier lui-même est créé au besoin)
fn drive_present(dir: &Path) -> bool {
    dir.exists() || dir.parent().map(|p| p.exists()).unwrap_or(false)
}

/// Écrit un fichier sans jamais laisser une copie à moitié écrite : fichier provisoire puis renommage
fn write_atomic(path: &Path, data: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, data)?;
    // Windows : renommer sur un fichier existant échoue avec certaines clés FAT ; on retire l'ancien d'abord
    let _ = std::fs::remove_file(path);
    std::fs::rename(&tmp, path)
}

/// Sauvegarde complète ; renvoie le nombre de QSO copiés
pub fn backup(dir: &Path, qsos: &[Qso], keep_days: u32) -> Result<usize, String> {
    if !drive_present(dir) {
        return Err("clé absente".into());
    }
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let live: Vec<Qso> = qsos.iter().filter(|q| !q.deleted).cloned().collect();
    let adif = crate::adif::export(&live);
    write_atomic(&dir.join(ADIF_NAME), adif.as_bytes()).map_err(|e| format!("écriture impossible : {e}"))?;
    // copie cohérente de la base (même pendant la synchro) : VACUUM INTO
    let src = crate::settings::data_dir().join("log.sqlite");
    let dst = dir.join(DB_NAME);
    let tmp = dir.join("ondelog-base.tmp");
    let _ = std::fs::remove_file(&tmp);
    let r = rusqlite::Connection::open_with_flags(&src, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
        .and_then(|c| c.execute("VACUUM INTO ?1", [tmp.to_string_lossy().to_string()]).map(|_| ()));
    match r {
        Ok(()) => {
            let _ = std::fs::remove_file(&dst);
            std::fs::rename(&tmp, &dst).map_err(|e| e.to_string())?;
        }
        Err(e) => return Err(format!("copie de la base : {e}")),
    }
    // copie du jour (la plus récente de chaque jour), les plus anciennes effacées
    let day = chrono::Local::now().format("%Y-%m-%d").to_string();
    let dd = dir.join("par-jour");
    let _ = std::fs::create_dir_all(&dd);
    let _ = write_atomic(&dd.join(format!("ondelog-{day}.adi")), adif.as_bytes());
    if keep_days > 0 {
        let mut files: Vec<PathBuf> = std::fs::read_dir(&dd)
            .map(|rd| rd.flatten().map(|e| e.path()).filter(|p| p.file_name().and_then(|n| n.to_str()).map(|n| n.starts_with("ondelog-") && n.ends_with(".adi")).unwrap_or(false)).collect())
            .unwrap_or_default();
        files.sort();
        while files.len() > keep_days as usize {
            let _ = std::fs::remove_file(files.remove(0));
        }
    }
    Ok(live.len())
}

impl super::App {
    /// Appelé à chaque image : lance la sauvegarde quand le carnet a changé
    pub(crate) fn usb_tick(&mut self) {
        let s = self.shared.settings();
        if !s.usb_on || s.usb_dir.trim().is_empty() {
            return;
        }
        let key = (self.qsos.len(), self.qsos.iter().map(|q| q.updated_at).max().unwrap_or(0));
        let u = &mut self.usb;
        if u.seen.map(|x| x.0) != Some(key) {
            u.seen = Some((key, Instant::now()));
        }
        if u.busy.load(Ordering::SeqCst) {
            return;
        }
        let (saved, failed) = {
            let g = u.st.lock().unwrap();
            (g.saved_key, g.err.is_some())
        };
        let need = saved != Some(key);
        let settled = u.seen.map(|x| x.1.elapsed() > Duration::from_secs(3)).unwrap_or(true);
        // après un échec (clé absente…), nouvel essai toutes les 10 s
        let retry_ok = !failed || u.last_try.map(|t| t.elapsed() > Duration::from_secs(10)).unwrap_or(true);
        if !(u.force || (need && settled && retry_ok)) {
            if need {
                self.shared.ctx.request_repaint_after(Duration::from_secs(1));
            }
            return;
        }
        u.force = false;
        u.last_try = Some(Instant::now());
        u.busy.store(true, Ordering::SeqCst);
        let qsos = self.qsos.clone();
        let (dir, keep) = (PathBuf::from(s.usb_dir.trim()), s.usb_keep_days);
        let (st, busy, ctx) = (u.st.clone(), u.busy.clone(), self.shared.ctx.clone());
        std::thread::spawn(move || {
            let r = backup(&dir, &qsos, keep);
            let mut g = st.lock().unwrap();
            match r {
                Ok(n) => {
                    g.last_ok = Some((chrono::Local::now(), n));
                    g.err = None;
                    g.missing = false;
                    g.saved_key = Some(key);
                }
                Err(e) => {
                    g.missing = e == "clé absente";
                    g.err = Some(e);
                }
            }
            drop(g);
            busy.store(false, Ordering::SeqCst);
            ctx.request_repaint();
        });
    }

    /// Texte de la barre d'état : (texte, alerte)
    pub(crate) fn usb_status(&self) -> Option<(String, bool)> {
        let s = self.shared.settings();
        if !s.usb_on {
            return None;
        }
        let g = self.usb.st.lock().unwrap();
        Some(match (&g.err, &g.last_ok) {
            (Some(e), _) if g.missing => (format!("Clé USB absente : pas de sauvegarde ({e})").replace(" (clé absente)", ""), true),
            (Some(e), _) => (format!("Clé USB : {e}"), true),
            (None, Some((t, _))) => (format!("Clé USB ✓ {}", t.format("%H:%M")), false),
            (None, None) => ("Clé USB : en attente".into(), false),
        })
    }

    pub(crate) fn usb_window(&mut self, ctx: &egui::Context) {
        if !self.usb.open {
            return;
        }
        let mut open = true;
        let mut s = self.shared.settings();
        let before = s.clone();
        egui::Window::new(crate::i18n::tr("💾 Sauvegarde sur clé USB"))
            .id(egui::Id::new("usb_win"))
            .open(&mut open)
            .default_width(620.0)
            .default_rect(crate::theme::full_rect()).show(ctx, |ui| {
            ui.set_min_height(crate::theme::full_rect().height() - 70.0);
                ui.label(crate::i18n::tr("À chaque QSO noté, modifié ou effacé, tout le carnet est recopié sur la clé : si le PC tombe en panne sur le terrain, rien n'est perdu."));
                ui.add_space(6.0);
                ui.checkbox(&mut s.usb_on, RichText::new(crate::i18n::tr("Sauvegarder automatiquement sur la clé USB")).strong());
                ui.add_space(4.0);
                egui::Grid::new("usb_g").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
                    ui.label(crate::i18n::tr("Dossier sur la clé"));
                    ui.horizontal(|ui| {
                        ui.add(egui::TextEdit::singleline(&mut s.usb_dir).desired_width(300.0).hint_text(if cfg!(windows) { "E:\\OndeLog" } else { "/media/f4jcf/CLE/OndeLog" }));
                        if ui.button(crate::i18n::tr("Choisir…")).clicked() {
                            if let Some(p) = rfd::FileDialog::new().pick_folder() {
                                s.usb_dir = p.join("OndeLog").to_string_lossy().to_string();
                            }
                        }
                    });
                    ui.end_row();
                    ui.label(crate::i18n::tr("Lecteurs trouvés"));
                    ui.horizontal_wrapped(|ui| {
                        let c = candidates();
                        if c.is_empty() {
                            ui.label(RichText::new(crate::i18n::tr("aucun : branchez la clé")).color(theme::MUTED()));
                        }
                        for p in c {
                            let t = p.to_string_lossy().to_string();
                            if ui.button(&t).on_hover_text(crate::i18n::tr("Sauvegarder dans le dossier OndeLog de ce lecteur")).clicked() {
                                s.usb_dir = p.join("OndeLog").to_string_lossy().to_string();
                            }
                        }
                    });
                    ui.end_row();
                    ui.label(crate::i18n::tr("Copies par jour"));
                    ui.horizontal(|ui| {
                        ui.add(egui::DragValue::new(&mut s.usb_keep_days).range(0..=365));
                        ui.label(RichText::new(crate::i18n::tr("jours gardés dans le dossier « par-jour » (0 = tous)")).small().color(theme::MUTED()));
                    });
                    ui.end_row();
                });
                ui.add_space(6.0);
                let g = self.usb.st.lock().unwrap().clone();
                match (&g.err, &g.last_ok) {
                    (Some(e), _) => {
                        ui.colored_label(theme::ORANGE(), crate::i18n::tr(format!("Dernier essai : {e}")));
                    }
                    (None, Some((t, n))) => {
                        ui.colored_label(theme::GREEN(), crate::i18n::tr(format!("Dernière sauvegarde : {} · {n} QSO", t.format("%d/%m %H:%M:%S"))));
                    }
                    _ => {}
                }
                ui.horizontal(|ui| {
                    if ui.add_enabled(s.usb_on && !s.usb_dir.trim().is_empty() && !self.usb.busy.load(Ordering::SeqCst), theme::primary("Sauvegarder maintenant")).clicked() {
                        self.usb.force = true;
                    }
                    if self.usb.busy.load(Ordering::SeqCst) {
                        ui.spinner();
                    }
                });
                ui.add_space(6.0);
                ui.label(RichText::new(crate::i18n::tr(format!(
                    "Sur la clé : {ADIF_NAME} (tout le carnet, à rouvrir par Fichier › Importer un fichier ADIF, ou dans tout autre logiciel), {DB_NAME} (copie de la base OndeLog) et le dossier « par-jour »."
                )))
                .small()
                .color(theme::MUTED()));
                ui.label(RichText::new(crate::i18n::tr("Retirez la clé seulement quand la barre d'état affiche « Clé USB ✓ » avec l'heure de la dernière sauvegarde.")).small().color(theme::MUTED()));
            });
        if s != before {
            if s.usb_dir != before.usb_dir || s.usb_on != before.usb_on {
                self.usb.st.lock().unwrap().saved_key = None;
            }
            s.save();
            *self.shared.settings.write().unwrap() = s;
        }
        self.usb.open = open;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sauvegarde() {
        let base = std::env::temp_dir().join(format!("ondelog-usb-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        let dir = base.join("OndeLog");
        let q = Qso { call: "F4ABC".into(), start: "2026-12-20 10:00:00".into(), band: "20m".into(), mode: "SSB".into(), freq: 14.2, ..Default::default() };
        // la base n'existe pas forcément ici : l'ADIF est écrit avant la copie de la base
        let _ = backup(&dir, &[q], 2);
        let t = std::fs::read_to_string(dir.join(ADIF_NAME)).unwrap();
        assert!(t.contains("F4ABC"));
        // lecteur absent
        assert_eq!(backup(Path::new("/nexistepas/cle/OndeLog"), &[], 2).unwrap_err(), "clé absente");
        let _ = std::fs::remove_dir_all(&base);
    }
}

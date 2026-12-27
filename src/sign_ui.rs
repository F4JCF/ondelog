//! Fenêtre « Signer une version » : réservée à l'auteur d'OndeLog.
//!
//! La clé secrète reste sur ce PC (data_dir/signature.cle, chiffrée par un mot de passe). Pour chaque version, OndeLog
//! télécharge les exécutables publiés, calcule leur empreinte et écrit le fichier de signature à déposer sur GitHub.
use super::*;
use sha2::{Digest, Sha256};
use sign::{KeyFile, Manifest};
use std::path::PathBuf;

/// Exécutables remplacés par la mise à jour automatique
const FILES: [&str; 2] = ["OndeLog.exe", "ondelog-linux-x86_64"];

#[derive(Default)]
struct Work {
    busy: Option<String>,
    /// version trouvée sur GitHub : (numéro, date de publication, déjà signée)
    found: Option<(String, String, bool)>,
    /// signature écrite pour cette version
    done: Option<(String, PathBuf)>,
    error: Option<String>,
}

#[derive(Default)]
pub struct SignUi {
    pub open: bool,
    pass: String,
    pass2: String,
    key: Option<KeyFile>,
    loaded: bool,
    work: Arc<Mutex<Work>>,
}

fn key_path() -> PathBuf {
    settings::data_dir().join("signature.cle")
}

fn read_key(p: &std::path::Path) -> Option<KeyFile> {
    serde_json::from_str(&std::fs::read_to_string(p).ok()?).ok()
}

/// Lance un travail en arrière-plan ; l'erreur éventuelle s'affiche dans la fenêtre
fn run(ctx: &egui::Context, work: &Arc<Mutex<Work>>, label: &str, f: impl FnOnce(&Mutex<Work>) -> Result<(), String> + Send + 'static) {
    {
        let mut w = work.lock().unwrap();
        w.busy = Some(label.into());
        w.error = None;
    }
    let (ctx, work) = (ctx.clone(), work.clone());
    std::thread::spawn(move || {
        let r = f(&work);
        let mut w = work.lock().unwrap();
        w.busy = None;
        w.error = r.err();
        drop(w);
        ctx.request_repaint();
    });
}

/// Télécharge les exécutables de la version, compare à l'empreinte annoncée par GitHub, signe et écrit le fichier
fn sign_release(key: &KeyFile, pass: &str, version: &str) -> Result<PathBuf, String> {
    let seed = key.open(pass).ok_or("mot de passe de la clé incorrect")?;
    let j = updater::fetch_latest()?;
    if updater::parse_release(&j).version != version {
        return Err("une autre version vient d'être publiée : recommencez".into());
    }
    let mut files = std::collections::BTreeMap::new();
    for name in FILES {
        let r = updater::parse_asset(&j, name);
        if r.url.is_empty() {
            return Err(format!("fichier absent de la version : {name}"));
        }
        let mut h = Sha256::new();
        updater::read_all(&r.url, |b| h.update(b))?;
        let sha = hex::encode(h.finalize());
        if !r.sha256.is_empty() && sha != r.sha256.to_lowercase() {
            return Err("l'empreinte du fichier ne correspond pas : téléchargement corrompu".into());
        }
        files.insert(name.to_string(), sha);
    }
    let m: Manifest = sign::sign(&seed, version, files).ok_or("signature impossible")?;
    let text = serde_json::to_string_pretty(&m).map_err(|e| e.to_string())?;
    for name in FILES {
        sign::expected_sha(&key.public, &text, version, name)?;
    }
    let dir = settings::data_dir().join("signatures").join(version);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let p = dir.join(sign::FILE);
    std::fs::write(&p, text).map_err(|e| e.to_string())?;
    Ok(p)
}

impl App {
    pub(super) fn sign_window(&mut self, ctx: &egui::Context) {
        let u = &mut self.sign;
        if !u.open {
            u.loaded = false;
            u.pass.clear();
            u.pass2.clear();
            return;
        }
        if !u.loaded {
            u.loaded = true;
            u.key = read_key(&key_path());
        }
        let mut open = true;
        egui::Window::new(i18n::tr("Signer une version")).open(&mut open).collapsible(false).resizable(false).default_width(520.0).show(ctx, |ui| {
            ui.label(RichText::new(i18n::tr("Réservé à l'auteur d'OndeLog. La signature prouve aux autres PC qu'une version publiée vient bien de vous.")).small().color(theme::MUTED()));
            let busy = u.work.lock().unwrap().busy.clone();
            ui.add_enabled_ui(busy.is_none(), |ui| match u.key.take() {
                None => create(ui, u),
                Some(k) => {
                    signer(ui, u, &k);
                    u.key = Some(k);
                }
            });
            if let Some(b) = busy {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(i18n::tr(b));
                });
            }
            if let Some(e) = &u.work.lock().unwrap().error {
                ui.colored_label(theme::RED(), i18n::tr(e));
            }
        });
        u.open = open;
    }
}

fn password(ui: &mut egui::Ui, label: &str, s: &mut String) {
    ui.horizontal(|ui| {
        ui.label(i18n::tr(label));
        ui.add(egui::TextEdit::singleline(s).password(true).desired_width(240.0));
    });
}

fn create(ui: &mut egui::Ui, u: &mut SignUi) {
    theme::section(ui, "Créer la clé");
    if key_path().exists() {
        ui.colored_label(theme::RED(), i18n::tr("Le fichier signature.cle est illisible : remettez votre copie dans le dossier des données."));
        return;
    }
    ui.label(i18n::tr("Choisissez un mot de passe d'au moins 12 caractères. Il sera demandé à chaque signature et ne peut pas être retrouvé."));
    password(ui, "Mot de passe", &mut u.pass);
    password(ui, "Encore une fois", &mut u.pass2);
    let ok = u.pass.chars().count() >= sign::MIN_PASS && u.pass == u.pass2;
    ui.horizontal(|ui| {
        if ui.add_enabled(ok, theme::primary("Créer la clé")).clicked() {
            let r = KeyFile::create(&u.pass)
                .ok_or("création de la clé impossible".to_string())
                .and_then(|k| save_key(&key_path(), &k));
            match r {
                Ok(()) => u.key = read_key(&key_path()),
                Err(e) => u.work.lock().unwrap().error = Some(e),
            }
            u.pass.clear();
            u.pass2.clear();
        }
        if ui.button(i18n::tr("J'ai déjà une clé…")).clicked() {
            if let Some(p) = rfd::FileDialog::new().add_filter("signature.cle", &["cle"]).pick_file() {
                let r = read_key(&p).ok_or("ce fichier n'est pas une clé de signature".to_string()).and_then(|k| save_key(&key_path(), &k));
                u.work.lock().unwrap().error = r.err();
            }
        }
    });
    if u.key.is_none() && key_path().exists() {
        u.loaded = false;
    }
}

/// N'écrase jamais une clé existante
fn save_key(p: &std::path::Path, k: &KeyFile) -> Result<(), String> {
    if p.exists() {
        return Err("une clé existe déjà à cet endroit".into());
    }
    let t = serde_json::to_string_pretty(k).map_err(|e| e.to_string())?;
    settings::write_private(p, t.as_bytes()).map_err(|e| e.to_string())
}

fn signer(ui: &mut egui::Ui, u: &mut SignUi, k: &KeyFile) {
    theme::section(ui, "Votre clé");
    ui.horizontal(|ui| {
        ui.label(i18n::tr("Clé publique"));
        ui.label(RichText::new(format!("{}…", k.public.get(..16).unwrap_or(""))).monospace());
        if ui.button(i18n::tr("Copier")).on_hover_text(i18n::tr("La clé publique n'est pas secrète")).clicked() {
            ui.ctx().copy_text(k.public.clone());
        }
        if ui.button(i18n::tr("Copie de secours…")).clicked() {
            if let Some(p) = rfd::FileDialog::new().set_file_name("signature.cle").save_file() {
                u.work.lock().unwrap().error = std::fs::copy(key_path(), p).err().map(|e| e.to_string());
            }
        }
    });
    ui.label(RichText::new(i18n::tr("Gardez une copie de secours sur une clé USB rangée à part. Sans la clé ou son mot de passe, il faudra réinstaller OndeLog à la main sur chaque PC.")).small().color(theme::MUTED()));
    match sign::PUBLIC_KEY {
        None => ui.colored_label(theme::ORANGE(), i18n::tr("OndeLog n'exige pas encore la signature : envoyez la clé publique pour qu'elle soit inscrite dans la prochaine version.")),
        Some(p) if p != k.public => ui.colored_label(theme::RED(), i18n::tr("Cette clé n'est pas celle qu'OndeLog attend : les autres PC refuseront sa signature.")),
        _ => ui.colored_label(theme::GREEN(), i18n::tr("Cette clé est celle qu'OndeLog attend.")),
    };
    theme::section(ui, "Signer la dernière version");
    if ui.button(i18n::tr("Chercher la dernière version")).clicked() {
        run(ui.ctx(), &u.work, "Recherche sur GitHub…", |w| {
            let j = updater::fetch_latest()?;
            let date = j.get("published_at").and_then(|x| x.as_str()).unwrap_or("").replace('T', " ").replace('Z', " UTC");
            let signed = !updater::parse_asset(&j, sign::FILE).url.is_empty();
            let mut w = w.lock().unwrap();
            w.done = None;
            w.found = Some((updater::parse_release(&j).version, date, signed));
            Ok(())
        });
    }
    let (found, done) = {
        let w = u.work.lock().unwrap();
        (w.found.clone(), w.done.clone())
    };
    let Some((version, date, signed)) = found else { return };
    ui.label(RichText::new(i18n::tr(format!("Version {version}, publiée le {date}"))).strong().color(theme::AMBER()));
    if signed {
        ui.colored_label(theme::GREEN(), i18n::tr("Cette version a déjà un fichier de signature."));
    }
    ui.colored_label(theme::ORANGE(), i18n::tr("Ne signez que si vous venez vous-même de faire publier cette version."));
    password(ui, "Mot de passe de la clé", &mut u.pass);
    if ui.add_enabled(!u.pass.is_empty(), theme::primary("Signer cette version")).clicked() {
        let (pass, v) = (std::mem::take(&mut u.pass), version.clone());
        if let Some(k) = read_key(&key_path()) {
            run(ui.ctx(), &u.work, "Téléchargement et signature…", move |w| {
                let p = sign_release(&k, &pass, &v)?;
                w.lock().unwrap().done = Some((v, p));
                Ok(())
            });
        }
    }
    if let Some((v, p)) = done.filter(|d| d.0 == version) {
        ui.separator();
        ui.colored_label(theme::GREEN(), i18n::tr("Signature prête. Déposez ce fichier sur la page de la version, puis cliquez sur « Update release » :"));
        ui.label(RichText::new(p.display().to_string()).monospace().small());
        ui.horizontal(|ui| {
            if ui.button(i18n::tr("Ouvrir le dossier")).clicked() {
                if let Some(d) = p.parent() {
                    let _ = std::process::Command::new(if cfg!(windows) { "explorer" } else { "xdg-open" }).arg(d).spawn();
                }
            }
            ui.hyperlink_to(i18n::tr("Page de la version sur GitHub"), format!("https://github.com/F4JCF/ondelog/releases/edit/v{v}"));
        });
    }
}

//! Sauvegarde automatique sur Nextcloud (WebDAV) lorsque le PC est au domicile.
//!
//! Domicile détecté si : (aucun SSID configuré OU Wi-Fi actuel dans la liste OU connexion filaire)
//! ET le serveur Nextcloud répond avec les identifiants fournis.

use crate::db::Db;
use crate::settings::Settings;
use crate::shared::Shared;
use base64::Engine;
use std::process::Command;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

fn hidden(cmd: &mut Command) -> &mut Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    cmd
}

/// SSID Wi-Fi actuel ; None si pas de Wi-Fi (filaire) ou indéterminé
pub fn current_ssid() -> Option<String> {
    if cfg!(windows) {
        let out = hidden(Command::new("netsh").args(["wlan", "show", "interfaces"]))
            .output()
            .ok()?;
        let text = String::from_utf8_lossy(&out.stdout).to_string();
        for line in text.lines() {
            let l = line.trim();
            if l.starts_with("SSID") && !l.starts_with("BSSID") {
                if let Some((_, v)) = l.split_once(':') {
                    let v = v.trim();
                    if !v.is_empty() {
                        return Some(v.to_string());
                    }
                }
            }
        }
        None
    } else {
        // nmcli traduit « yes » (« oui » en français) : on le force en anglais
        if let Ok(out) = Command::new("nmcli")
            .env("LC_ALL", "C")
            .env("LANG", "C")
            .args(["-t", "-f", "active,ssid", "dev", "wifi"])
            .output()
        {
            for l in String::from_utf8_lossy(&out.stdout).lines() {
                if let Some(s) = l.strip_prefix("yes:").or_else(|| l.strip_prefix("oui:")) {
                    if !s.is_empty() {
                        return Some(s.replace("\\:", ":"));
                    }
                }
            }
        }
        let out = Command::new("iwgetid").arg("-r").output().ok()?;
        let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
        (!s.is_empty()).then_some(s)
    }
}

fn enc(s: &str) -> String {
    let mut o = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
            o.push(b as char);
        } else {
            o.push_str(&format!("%{b:02X}"));
        }
    }
    o
}

pub(crate) struct Dav {
    agent: ureq::Agent,
    auth: String,
    user_root: String,
    folder: String,
}

impl Dav {
    pub(crate) fn new(cfg: &Settings) -> Dav {
        Dav::with_sub(cfg, "")
    }
    /// Dossier distant de la sauvegarde, ou un de ses sous-dossiers (« synchro/appareil »)
    pub(crate) fn with_sub(cfg: &Settings, sub: &str) -> Dav {
        let base = cfg.nc_url.trim().trim_end_matches('/');
        let user_root = format!("{base}/remote.php/dav/files/{}/", enc(cfg.nc_user.trim()));
        let folder = format!("{}/{}", cfg.nc_folder.trim(), sub)
            .trim_matches('/')
            .split('/')
            .filter(|p| !p.is_empty())
            .map(enc)
            .collect::<Vec<_>>()
            .join("/");
        let auth = format!(
            "Basic {}",
            base64::engine::general_purpose::STANDARD.encode(format!(
                "{}:{}",
                cfg.nc_user.trim(),
                cfg.nc_password
            ))
        );
        let agent = ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(5))
            .timeout(Duration::from_secs(300))
            .build();
        Dav {
            agent,
            auth,
            user_root,
            folder,
        }
    }
    fn req(&self, method: &str, url: &str) -> ureq::Request {
        self.agent
            .request(method, url)
            .set("Authorization", &self.auth)
    }
    fn folder_url(&self) -> String {
        if self.folder.is_empty() {
            self.user_root.clone()
        } else {
            format!("{}{}/", self.user_root, self.folder)
        }
    }
    /// Teste que le serveur répond et que les identifiants sont bons
    pub(crate) fn check(&self) -> Result<(), String> {
        match self
            .req("PROPFIND", &self.user_root)
            .set("Depth", "0")
            .call()
        {
            Ok(_) => Ok(()),
            Err(ureq::Error::Status(401, _)) => Err("identifiants Nextcloud refusés".into()),
            Err(ureq::Error::Status(c, _)) => Err(format!("réponse HTTP {c}")),
            Err(e) => Err(format!("serveur injoignable ({})", e.kind())),
        }
    }
    pub(crate) fn ensure_folder(&self) -> Result<(), String> {
        let mut url = self.user_root.clone();
        for part in self.folder.split('/').filter(|p| !p.is_empty()) {
            url.push_str(part);
            url.push('/');
            match self.req("MKCOL", &url).call() {
                Ok(_) | Err(ureq::Error::Status(405, _)) => {}
                Err(e) => return Err(format!("création du dossier : {e}")),
            }
        }
        Ok(())
    }
    pub(crate) fn put(&self, name: &str, data: &[u8]) -> Result<(), String> {
        let url = format!("{}{}", self.folder_url(), enc(name));
        self.req("PUT", &url)
            .send_bytes(data)
            .map(|_| ())
            .map_err(|e| format!("envoi {name} : {e}"))
    }
    pub(crate) fn list(&self) -> Vec<String> {
        let Ok(r) = self
            .req("PROPFIND", &self.folder_url())
            .set("Depth", "1")
            .call()
        else {
            return vec![];
        };
        let body = r.into_string().unwrap_or_default();
        let mut names = vec![];
        for piece in body.split('<') {
            let Some((tag, content)) = piece.split_once('>') else {
                continue;
            };
            if tag.starts_with('/') || !(tag == "href" || tag.ends_with(":href")) {
                continue;
            }
            if let Some(n) = content.trim().trim_end_matches('/').rsplit('/').next() {
                names.push(n.to_string());
            }
        }
        names
    }
    /// Contenu d'un fichier du dossier
    pub(crate) fn get(&self, name: &str) -> Result<Vec<u8>, String> {
        let r = self
            .req("GET", &format!("{}{}", self.folder_url(), enc(name)))
            .call()
            .map_err(|e| format!("lecture {name} : {e}"))?;
        let mut v = vec![];
        std::io::Read::read_to_end(&mut std::io::Read::take(r.into_reader(), 256 * 1024 * 1024), &mut v)
            .map_err(|e| e.to_string())?;
        Ok(v)
    }
    pub(crate) fn delete(&self, name: &str) {
        let _ = self
            .req("DELETE", &format!("{}{}", self.folder_url(), name))
            .call();
    }
}

/// Adresse du serveur visiblement incomplète (ex. IP à 3 nombres) : message à afficher
pub fn url_problem(url: &str) -> Option<String> {
    let u = url.trim();
    if u.is_empty() {
        return None;
    }
    let rest = u.strip_prefix("https://").or_else(|| u.strip_prefix("http://"));
    let Some(rest) = rest else {
        return Some("L'adresse doit commencer par http:// ou https://".into());
    };
    let host = rest.split(['/', ':']).next().unwrap_or("");
    if !host.is_empty() && host.chars().all(|c| c.is_ascii_digit() || c == '.') {
        let parts: Vec<&str> = host.split('.').collect();
        if parts.len() != 4 || parts.iter().any(|p| p.is_empty() || p.parse::<u16>().map(|v| v > 255).unwrap_or(true)) {
            return Some(format!("Adresse IP incomplète : « {host} » doit avoir 4 nombres, par exemple 192.168.1.16"));
        }
    }
    None
}

/// Au domicile ? (oui/non, explication) ; Err si le serveur ne répond pas
pub fn at_home(cfg: &Settings) -> Result<(bool, String), String> {
    let ssids: Vec<String> = cfg
        .home_ssids
        .split(',')
        .map(|s| s.trim().to_lowercase())
        .filter(|s| !s.is_empty())
        .collect();
    if !ssids.is_empty() {
        if let Some(cur) = current_ssid() {
            if !ssids.iter().any(|s| *s == cur.trim().to_lowercase()) {
                return Ok((false, format!("Wi-Fi actuel « {cur} » absent de la liste du domicile ({})", cfg.home_ssids.trim())));
            }
        }
    }
    Dav::new(cfg).check().map(|_| (true, String::new()))
}

/// Copies faites sur le PC avant une synchro demandée : nombre gardé
const LOCAL_KEEP: usize = 10;

/// Copie du carnet sur ce PC (ADIF + base complète) dans `sauvegardes/avant-synchro` du dossier des données
pub fn local_copy(db_path: &std::path::Path) -> Result<std::path::PathBuf, String> {
    // deux PC peuvent demander une copie au même moment
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let dir = db_path.parent().ok_or("dossier des données inconnu")?.join("sauvegardes").join("avant-synchro");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let db = Db::open(db_path).map_err(|e| e.to_string())?;
    let base = format!("ondelog-{}", chrono::Local::now().format("%Y%m%d-%H%M%S"));
    // écriture sous un nom provisoire puis renommage : jamais de copie à moitié écrite
    let tmp = dir.join("en-cours.tmp");
    let dest = dir.join(format!("{base}.sqlite"));
    db.snapshot_to(&tmp).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &dest).map_err(|e| e.to_string())?;
    std::fs::write(&tmp, crate::adif::export(&db.all_active())).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, dir.join(format!("{base}.adi"))).map_err(|e| e.to_string())?;
    for ext in [".sqlite", ".adi"] {
        let mut old: Vec<String> = std::fs::read_dir(&dir)
            .map(|rd| rd.flatten().filter_map(|e| e.file_name().into_string().ok()).collect())
            .unwrap_or_default();
        old.retain(|n| n.starts_with("ondelog-") && n.ends_with(ext));
        old.sort();
        for n in old.iter().rev().skip(LOCAL_KEEP) {
            let _ = std::fs::remove_file(dir.join(n));
        }
    }
    Ok(dest)
}

/// Après une synchro demandée : échange et sauvegarde Nextcloud, si configurés et s'il y a du nouveau
pub fn after_sync(sh: &Shared, cfg: &Settings, db: &Db) {
    if cfg.nc_sync {
        sh.cloud_now.store(true, Ordering::SeqCst);
    }
    let saved = db.meta_get("nc_last_seq").and_then(|s| s.parse::<i64>().ok());
    if cfg.nc_enabled && saved != Some(db.max_seq()) {
        sh.backup_now.store(true, Ordering::SeqCst);
    }
}

pub fn do_backup(sh: &Shared, cfg: &Settings) -> Result<String, String> {
    let dav = Dav::new(cfg);
    dav.check()?;
    dav.ensure_folder()?;
    let db = Db::open(&sh.db_path).map_err(|e| e.to_string())?;
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S").to_string();
    let dev: String = cfg
        .device_name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let prefix = format!("ondelog-{dev}-");
    // 1) Export ADIF lisible par tous les logiciels
    let adif = crate::adif::export(&db.all_active());
    dav.put(&format!("{prefix}{stamp}.adi"), adif.as_bytes())?;
    // 2) Copie complète de la base (profils, QSL, historique)
    let tmp = std::env::temp_dir().join(format!("ondelog-snap-{}.sqlite", std::process::id()));
    db.snapshot_to(&tmp)
        .map_err(|e| format!("copie de la base : {e}"))?;
    let bytes = std::fs::read(&tmp).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(&tmp);
    dav.put(&format!("{prefix}{stamp}.sqlite"), &bytes)?;
    db.meta_set("nc_last_seq", &db.max_seq().to_string());
    db.meta_set(
        "nc_last_time",
        &chrono::Local::now().format("%d/%m/%Y %H:%M").to_string(),
    );
    // 3) Rotation : on garde les N dernières sauvegardes de ce PC
    let mut mine: Vec<String> = dav
        .list()
        .into_iter()
        .filter(|n| n.starts_with(&prefix))
        .collect();
    mine.sort();
    mine.dedup();
    let keep = cfg.nc_keep.max(1) * 2;
    if mine.len() > keep {
        for n in &mine[..mine.len() - keep] {
            dav.delete(n);
        }
    }
    Ok(format!("{stamp}"))
}

pub fn start(sh: Arc<Shared>) {
    std::thread::spawn(move || {
        let mut was_home = false;
        let mut last_check = Instant::now() - Duration::from_secs(3600);
        let mut last_backup: Option<Instant> = None;
        loop {
            std::thread::sleep(Duration::from_secs(1));
            let cfg = sh.settings();
            let forced = sh.backup_now.swap(false, Ordering::SeqCst);
            if !cfg.nc_enabled || cfg.nc_url.trim().is_empty() {
                if forced {
                    sh.status(|st| st.backup_msg = "Nextcloud non configuré (Paramètres)".into());
                }
                continue;
            }
            if !forced && last_check.elapsed() < Duration::from_secs(120) {
                continue;
            }
            last_check = Instant::now();
            let home = match at_home(&cfg) {
                Ok((h, why)) => {
                    if !h {
                        sh.status(|st| st.backup_msg = why);
                    }
                    h
                }
                Err(e) => {
                    sh.status(|st| {
                        st.at_home = Some(false);
                        st.backup_msg = format!("Nextcloud : {e}");
                    });
                    was_home = false;
                    continue;
                }
            };
            sh.status(|st| st.at_home = Some(home));
            if !home && !forced {
                was_home = false;
                continue;
            }
            let arrived = !was_home;
            was_home = home;
            let changed = Db::open(&sh.db_path)
                .map(|db| {
                    db.meta_get("nc_last_seq")
                        .and_then(|s| s.parse::<i64>().ok())
                        != Some(db.max_seq())
                })
                .unwrap_or(true);
            let interval_ok = last_backup.map_or(true, |t| {
                t.elapsed() > Duration::from_secs(cfg.nc_interval_min.max(1) * 60)
            });
            if forced || (changed && (arrived || interval_ok)) {
                sh.status(|st| st.backup_msg = "Sauvegarde Nextcloud en cours…".into());
                let r = do_backup(&sh, &cfg);
                last_backup = Some(Instant::now());
                let now = chrono::Local::now().format("%d/%m %H:%M");
                sh.status(|st| {
                    st.backup_msg = match r {
                        Ok(_) => format!("Sauvegardé sur Nextcloud le {now}"),
                        Err(e) => format!("Échec sauvegarde Nextcloud : {e}"),
                    }
                });
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn webdav_backup() {
        let Ok(url) = std::env::var("ONDELOG_TEST_DAV") else {
            return;
        };
        let dir = std::env::temp_dir().join(format!("ondelog-bk-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut cfg = Settings::default();
        cfg.nc_url = url;
        cfg.nc_user = "jm".into();
        cfg.nc_password = "app-pass".into();
        cfg.nc_folder = "Radio/OndeLog".into();
        cfg.nc_keep = 2;
        cfg.device_name = "PC test".into();
        let sh = Shared {
            settings: std::sync::RwLock::new(cfg.clone()),
            status: Default::default(),
            data_version: Default::default(),
            local_change: Default::default(),
            sync_now: Default::default(),
            cloud_now: Default::default(),
            backup_now: Default::default(),
            cat_pause: Default::default(),
            rig_cmds: Default::default(),
            cat_port: Default::default(),
            ctx: Default::default(),
            db_path: dir.join("log.sqlite"),
        };
        let db = Db::open(&sh.db_path).unwrap();
        let mut q = crate::db::Qso {
            call: "F5XYZ".into(),
            start: "2026-12-12 20:00:00".into(),
            ..Default::default()
        };
        db.save_local(&mut q, "x").unwrap();
        assert!(at_home(&cfg).unwrap().0);
        assert!(url_problem("http://192.168.16:8080").is_some());
        assert!(url_problem("http://192.168.1.16:8080/").is_none());
        assert!(url_problem("https://cloud.exemple.fr").is_none());
        assert!(url_problem("cloud.exemple.fr").is_some());
        for _ in 0..4 {
            do_backup(&sh, &cfg).unwrap();
            std::thread::sleep(Duration::from_millis(1100));
        }
        let names = Dav::new(&cfg).list();
        let mine: Vec<_> = names
            .iter()
            .filter(|n| n.starts_with("ondelog-PC_test-"))
            .collect();
        assert_eq!(mine.len(), 4, "{names:?}");
        let mut bad = cfg.clone();
        bad.nc_password = "faux".into();
        assert!(at_home(&bad).is_err());
    }
}

//! Mises à jour depuis les « Releases » GitHub (publiées automatiquement par l'action GitHub).
//!
//! Le logiciel compare sa version à la dernière publication, télécharge le nouvel exécutable,
//! vérifie son empreinte SHA-256, remplace le fichier en place puis se relance.
use crate::shared::Shared;
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const PAGE: &str = "https://github.com/F4JCF/ondelog/releases/latest";
const API: &str = "https://api.github.com/repos/F4JCF/ondelog/releases/latest";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
#[cfg(windows)]
pub const ASSET: &str = "OndeLog.exe";
#[cfg(not(windows))]
pub const ASSET: &str = "ondelog-linux-x86_64";

#[derive(Clone, Debug, Default)]
pub struct Release {
    pub version: String,
    pub notes: String,
    pub page: String,
    pub url: String,
    pub size: u64,
    pub sha256: String,
}

#[derive(Default)]
pub struct UpdState {
    pub latest: Option<Release>,
    pub error: Option<String>,
    pub checking: bool,
    pub manual: bool,
    /// (octets reçus, total)
    pub progress: Option<(u64, u64)>,
    pub downloaded: Option<PathBuf>,
    pub last_check: Option<Instant>,
}

impl UpdState {
    pub fn available(&self) -> bool {
        self.latest
            .as_ref()
            .map(|r| is_newer(&r.version, VERSION))
            .unwrap_or(false)
    }
}

pub fn parse_version(v: &str) -> Vec<u64> {
    v.split(|c: char| !c.is_ascii_digit())
        .filter(|s| !s.is_empty())
        .take(3)
        .filter_map(|s| s.parse().ok())
        .collect()
}

pub fn is_newer(remote: &str, local: &str) -> bool {
    parse_version(remote) > parse_version(local)
}

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(10))
        .timeout_read(Duration::from_secs(60))
        .user_agent(&format!("OndeLog/{VERSION}"))
        .build()
}

pub fn parse_release(j: &serde_json::Value) -> Release {
    let s = |v: &serde_json::Value, k: &str| {
        v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string()
    };
    let asset = j
        .get("assets")
        .and_then(|a| a.as_array())
        .and_then(|a| a.iter().find(|x| s(x, "name") == ASSET).cloned());
    Release {
        version: s(j, "tag_name").trim_start_matches('v').to_string(),
        notes: s(j, "body"),
        page: {
            let p = s(j, "html_url");
            if p.is_empty() {
                PAGE.into()
            } else {
                p
            }
        },
        url: asset
            .as_ref()
            .map(|a| s(a, "browser_download_url"))
            .unwrap_or_default(),
        size: asset
            .as_ref()
            .and_then(|a| a.get("size"))
            .and_then(|x| x.as_u64())
            .unwrap_or(0),
        sha256: asset
            .as_ref()
            .map(|a| s(a, "digest").trim_start_matches("sha256:").to_string())
            .unwrap_or_default(),
    }
}

pub fn check(sh: Arc<Shared>, st: Arc<Mutex<UpdState>>, manual: bool) {
    {
        let mut s = st.lock().unwrap();
        if s.checking {
            return;
        }
        s.checking = true;
        s.manual = manual;
        s.error = None;
    }
    std::thread::spawn(move || {
        let api = std::env::var("ONDELOG_UPDATE_API").unwrap_or_else(|_| API.to_string());
        let r = agent()
            .get(&api)
            .set("Accept", "application/vnd.github+json")
            .call();
        let mut s = st.lock().unwrap();
        s.checking = false;
        s.last_check = Some(Instant::now());
        match r {
            Ok(resp) => match resp.into_string().map_err(|e| e.to_string()).and_then(|t| {
                serde_json::from_str::<serde_json::Value>(&t).map_err(|e| e.to_string())
            }) {
                Ok(j) => s.latest = Some(parse_release(&j)),
                Err(e) => s.error = Some(e.to_string()),
            },
            Err(ureq::Error::Status(404, _)) => {
                s.error = Some("aucune version publiée pour l'instant".into())
            }
            Err(ureq::Error::Status(c, _)) => s.error = Some(format!("erreur HTTP {c}")),
            Err(e) => s.error = Some(format!("pas de connexion à GitHub ({})", e.kind())),
        }
        drop(s);
        sh.ctx.request_repaint();
    });
}

/// Vérification discrète au démarrage puis toutes les 6 heures
pub fn start_background(sh: Arc<Shared>, st: Arc<Mutex<UpdState>>) {
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(8));
        loop {
            check(sh.clone(), st.clone(), false);
            std::thread::sleep(Duration::from_secs(6 * 3600));
        }
    });
}

fn current_exe() -> Result<PathBuf, String> {
    std::env::current_exe()
        .and_then(|p| p.canonicalize())
        .map_err(|e| e.to_string())
}

pub fn download(sh: Arc<Shared>, st: Arc<Mutex<UpdState>>) {
    let rel = match st.lock().unwrap().latest.clone() {
        Some(r) if !r.url.is_empty() => r,
        _ => return,
    };
    std::thread::spawn(move || {
        let res = (|| -> Result<PathBuf, String> {
            let exe = current_exe()?;
            let dir = exe.parent().ok_or("dossier introuvable")?.to_path_buf();
            let dest = dir.join(format!(".ondelog-{}.part", rel.version));
            let resp = agent().get(&rel.url).call().map_err(|e| e.to_string())?;
            let total = resp
                .header("Content-Length")
                .and_then(|v| v.parse().ok())
                .unwrap_or(rel.size);
            let mut reader = resp.into_reader();
            let mut f = std::fs::File::create(&dest)
                .map_err(|e| format!("écriture impossible dans {} : {e}", dir.display()))?;
            let mut h = Sha256::new();
            let mut done = 0u64;
            let mut buf = vec![0u8; 256 * 1024];
            loop {
                let n = reader.read(&mut buf).map_err(|e| e.to_string())?;
                if n == 0 {
                    break;
                }
                std::io::Write::write_all(&mut f, &buf[..n]).map_err(|e| e.to_string())?;
                h.update(&buf[..n]);
                done += n as u64;
                st.lock().unwrap().progress = Some((done, total));
                sh.ctx.request_repaint();
            }
            drop(f);
            if total > 0 && done != total {
                let _ = std::fs::remove_file(&dest);
                return Err("fichier incomplet".into());
            }
            if !rel.sha256.is_empty() && hex::encode(h.finalize()) != rel.sha256.to_lowercase() {
                let _ = std::fs::remove_file(&dest);
                return Err(
                    "l'empreinte du fichier ne correspond pas : téléchargement corrompu".into(),
                );
            }
            Ok(dest)
        })();
        let mut s = st.lock().unwrap();
        s.progress = None;
        match res {
            Ok(p) => s.downloaded = Some(p),
            Err(e) => s.error = Some(format!("Téléchargement : {e}")),
        }
        drop(s);
        sh.ctx.request_repaint();
    });
}

/// Remplace l'exécutable par la nouvelle version et relance le logiciel.
/// Windows autorise à renommer un exécutable en cours d'utilisation : l'ancien devient OndeLog.old.exe.
pub fn install_and_restart(new_file: &PathBuf, relight: bool) -> Result<(), String> {
    let exe = current_exe()?;
    #[cfg(windows)]
    {
        let old = exe.with_extension("old.exe");
        let _ = std::fs::remove_file(&old);
        std::fs::rename(&exe, &old).map_err(|e| e.to_string())?;
        if let Err(e) = std::fs::rename(new_file, &exe) {
            let _ = std::fs::rename(&old, &exe);
            return Err(e.to_string());
        }
    }
    #[cfg(not(windows))]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(new_file, std::fs::Permissions::from_mode(0o755))
            .map_err(|e| e.to_string())?;
        std::fs::rename(new_file, &exe).map_err(|e| e.to_string())?;
    }
    let mut cmd = std::process::Command::new(&exe);
    if relight {
        cmd.env(crate::cat::RELIGHT_ENV, "1");
    }
    cmd.spawn()
        .map_err(|e| e.to_string())?;
    std::process::exit(0);
}

/// Au démarrage : supprime l'ancien exécutable laissé par une mise à jour
pub fn cleanup() {
    if let Ok(exe) = current_exe() {
        let _ = std::fs::remove_file(exe.with_extension("old.exe"));
        if let Some(dir) = exe.parent() {
            if let Ok(rd) = std::fs::read_dir(dir) {
                for e in rd.flatten() {
                    let n = e.file_name().to_string_lossy().to_string();
                    if n.starts_with(".ondelog-") && n.ends_with(".part") {
                        let _ = std::fs::remove_file(e.path());
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn versions_and_release() {
        assert!(is_newer("0.3.0", "0.2.9"));
        assert!(is_newer("v1.0.0", "0.9.12"));
        assert!(!is_newer("0.2.0", "0.2.0"));
        let j: serde_json::Value = serde_json::from_str(&format!(
            r#"{{"tag_name":"v0.3.1","body":"notes","html_url":"https://x","assets":[{{"name":"{ASSET}","browser_download_url":"https://dl","size":42,"digest":"sha256:abcd"}}]}}"#
        ))
        .unwrap();
        let r = parse_release(&j);
        assert_eq!(
            (
                r.version.as_str(),
                r.url.as_str(),
                r.size,
                r.sha256.as_str()
            ),
            ("0.3.1", "https://dl", 42, "abcd")
        );
    }
}

//! État de la connexion à Internet : un fil essaie toutes les 20 s (10 s hors ligne) d'ouvrir une connexion vers
//! quelques serveurs publics. Hors ligne, les envois automatiques (QSL en ligne, spots) attendent dans la file
//! d'envoi et repartent seuls au retour du réseau.
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use crate::shared::Shared;

static ONLINE: AtomicBool = AtomicBool::new(true);
/// moment (ms Unix) du dernier changement d'état
static SINCE: AtomicI64 = AtomicI64::new(0);
/// nombre de passages hors ligne -> en ligne (pour relancer les envois)
static BACK: AtomicI64 = AtomicI64::new(0);

pub fn online() -> bool {
    ONLINE.load(Ordering::Relaxed)
}

pub fn since_ms() -> i64 {
    SINCE.load(Ordering::Relaxed)
}

pub fn reconnections() -> i64 {
    BACK.load(Ordering::Relaxed)
}

/// Serveurs essayés (adresse:port) ; ONDELOG_NET_PROBE les remplace pour les essais
fn probes() -> Vec<String> {
    match std::env::var("ONDELOG_NET_PROBE") {
        Ok(v) if !v.trim().is_empty() => v.split(',').map(|s| s.trim().to_string()).collect(),
        _ => vec!["1.1.1.1:443".into(), "8.8.8.8:443".into(), "9.9.9.9:443".into(), "api.pota.app:443".into()],
    }
}

/// Essai immédiat de la connexion
pub fn check() -> bool {
    probe(&probes())
}

/// Vrai si l'un des serveurs répond
pub fn probe(list: &[String]) -> bool {
    list.iter().any(|p| {
        p.to_socket_addrs()
            .ok()
            .and_then(|mut a| a.next())
            .map(|a| TcpStream::connect_timeout(&a, Duration::from_secs(3)).is_ok())
            .unwrap_or(false)
    })
}

pub fn set(on: bool) {
    let was = ONLINE.swap(on, Ordering::Relaxed);
    if was != on || SINCE.load(Ordering::Relaxed) == 0 {
        SINCE.store(chrono::Utc::now().timestamp_millis(), Ordering::Relaxed);
        if on && !was {
            BACK.fetch_add(1, Ordering::Relaxed);
        }
    }
}

pub fn start(sh: Arc<Shared>) {
    std::thread::spawn(move || loop {
        let cfg = sh.settings();
        let on = !cfg.net_check || probe(&probes());
        let changed = on != online();
        set(on);
        if changed {
            sh.ctx.request_repaint();
        }
        std::thread::sleep(Duration::from_secs(if on { 20 } else { 10 }));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sonde() {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        assert!(probe(&[format!("127.0.0.1:{port}")]));
        drop(l);
        assert!(!probe(&[format!("127.0.0.1:{port}")]));
        assert!(!probe(&["nexistepas.invalid:443".to_string()]));
    }
}

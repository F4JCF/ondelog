use crate::settings::Settings;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, RwLock};
use std::time::Instant;

pub struct PeerInfo {
    pub name: String,
    pub addr: std::net::SocketAddr,
    pub last_seen: Instant,
    pub last_sync: Option<Instant>,
    pub last_result: String,
}

#[derive(Default)]
pub struct Status {
    pub peers: HashMap<String, PeerInfo>,
    pub sync_msg: String,
    pub backup_msg: String,
    /// résultat de la dernière synchro par Nextcloud
    pub cloud_msg: String,
    /// bilan de la synchro demandée par l'utilisateur, à afficher une fois
    pub sync_report: Option<String>,
    pub at_home: Option<bool>,
    pub rig: Option<crate::cat::RigState>,
    pub rig_msg: String,
    /// coupures de la liaison CAT : (heure locale, en émission)
    pub cat_drops: Vec<(chrono::DateTime<chrono::Local>, bool)>,
    /// dernière émission vue par le CAT
    pub last_tx: Option<std::time::Instant>,
    pub solar: Option<crate::solar::Solar>,
    pub solar_msg: String,
    /// mémoires du poste : avancement, canaux lus, résultat d'écriture
    pub mem_msg: String,
    /// réglages d'émission lus sur le poste (absents : non pris en charge) et message de lecture
    pub tx_audio: Option<std::collections::BTreeMap<crate::cat::TxParam, i32>>,
    pub tx_msg: String,
    /// tension d'alimentation du poste (V) ; rig_volts_na : le poste ne la donne pas par le CAT
    pub rig_volts: Option<f32>,
    pub rig_volts_na: bool,
    /// position GPS (None : pas de GPS ou pas de position) et message d'état
    pub gps: Option<crate::gps::Fix>,
    pub gps_msg: String,
    pub mem_read: Option<Vec<crate::mem::Mem>>,
    /// commandes de façade lues sur le poste et message
    pub ctl_vals: Option<std::collections::BTreeMap<crate::rigctl::Ctl, i32>>,
    pub ctl_msg: String,
    /// menus EX : avancement de la lecture, valeurs lues, résultats d'écriture (numéro, demandé, relu)
    pub menu_msg: String,
    pub menu_read: Option<Vec<(u16, String)>>,
    pub menu_set: Vec<(u16, String, Result<String, String>)>,
    pub mem_written: Option<Vec<(u32, bool)>>,
}

pub struct Shared {
    pub settings: RwLock<Settings>,
    pub status: Mutex<Status>,
    /// Incrémenté quand des QSO arrivent d'un autre PC : l'interface recharge la liste
    pub data_version: AtomicU64,
    /// Positionné par l'interface après une saisie : déclenche une synchro immédiate
    pub local_change: AtomicBool,
    /// Synchro demandée par l'utilisateur : sauvegarde du carnet puis tous les PC en même temps
    pub sync_now: AtomicBool,
    /// Échange par Nextcloud à faire tout de suite
    pub cloud_now: AtomicBool,
    pub backup_now: AtomicBool,
    /// Libère le port série du poste (pendant la détection automatique)
    pub cat_pause: AtomicBool,
    /// Ordres envoyés au poste par l'interface (changement de fréquence, de mode)
    pub rig_cmds: Mutex<Vec<crate::cat::RigCmd>>,
    /// Copie du port série du CAT ouvert : sert à manipuler en CW par DTR/RTS sur le même port
    pub cat_port: Mutex<Option<Box<dyn serialport::SerialPort>>>,
    pub ctx: eframe::egui::Context,
    pub db_path: std::path::PathBuf,
}

impl Shared {
    pub fn settings(&self) -> Settings {
        self.settings.read().unwrap().clone()
    }
    pub fn notify_data(&self) {
        self.data_version.fetch_add(1, Ordering::SeqCst);
        self.ctx.request_repaint();
    }
    /// Demande un changement de fréquence (MHz) ou de mode au poste ; l'affichage suit tout de suite
    pub fn rig_cmd(&self, c: crate::cat::RigCmd) {
        {
            let mut st = self.status.lock().unwrap();
            if let (Some(r), crate::cat::RigCmd::Freq(f)) = (st.rig.as_mut(), &c) {
                r.freq = *f;
            }
        }
        let mut q = self.rig_cmds.lock().unwrap();
        // une seule fréquence en attente : la dernière demandée
        if matches!(c, crate::cat::RigCmd::Freq(_)) {
            q.retain(|x| !matches!(x, crate::cat::RigCmd::Freq(_)));
        }
        if matches!(c, crate::cat::RigCmd::TxFreq(_)) {
            q.retain(|x| !matches!(x, crate::cat::RigCmd::TxFreq(_)));
        }
        q.push(c);
        self.ctx.request_repaint();
    }
    pub fn status<R>(&self, f: impl FnOnce(&mut Status) -> R) -> R {
        let r = f(&mut self.status.lock().unwrap());
        self.ctx.request_repaint();
        r
    }
}

/// État partagé minimal pour les tests
#[cfg(test)]
pub fn for_test(s: Settings) -> std::sync::Arc<Shared> {
    std::sync::Arc::new(Shared {
        settings: std::sync::RwLock::new(s),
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
        db_path: std::env::temp_dir().join("ondelog-test-partage.sqlite"),
    })
}

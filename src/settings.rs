use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Settings {
    /// Identifiant unique de cette installation (généré au premier lancement)
    pub device_id: String,
    pub device_name: String,
    /// Profil de station actif sur ce PC (fixe, portable, étranger...)
    pub active_profile: String,

    // Synchronisation réseau local
    pub sync_enabled: bool,
    /// Clé partagée : doit être identique sur tous les PC à synchroniser
    pub sync_key: String,
    pub sync_port: u16,
    pub sync_interval_s: u64,

    // Sauvegarde Nextcloud
    pub nc_enabled: bool,
    /// ex : https://cloud.example.fr  (ou http://192.168.1.10/nextcloud)
    pub nc_url: String,
    pub nc_user: String,
    /// Mot de passe d'application Nextcloud (Paramètres > Sécurité > Appareils)
    pub nc_password: String,
    pub nc_folder: String,
    /// SSID Wi-Fi du domicile, séparés par des virgules (vide = serveur joignable suffit)
    pub home_ssids: String,
    pub nc_interval_min: u64,
    pub nc_keep: usize,
    /// Synchro des QSO par Nextcloud (téléphone Android, appareils hors du réseau local)
    pub nc_sync: bool,
    /// Intervalle de la synchro Nextcloud (min)
    pub nc_sync_min: u64,

    // Contrôle du poste : "none", "cat" (port série natif) ou "rigctld" (Hamlib)
    pub rig_enabled: bool,
    pub rig_backend: String,
    pub cat_model: String,
    pub cat_port: String,
    pub cat_baud: u32,
    pub cat_civ: u8,
    /// RTS/DTR réglés automatiquement selon le poste
    pub cat_lines_auto: bool,
    pub cat_dtr: bool,
    /// Allumer le poste au lancement / l'éteindre à la fermeture
    pub cat_power_on: bool,
    pub cat_power_off: bool,
    /// mise à jour du logiciel : éteindre le poste puis le rallumer à la relance
    pub cat_power_cycle_update: bool,
    pub cat_rts: bool,

    /// Opération (activation) en cours sur ce PC (uuid), vide : trafic courant
    pub active_op: String,
    /// liste latérale des opérations (masquée par défaut, les opérations se choisissent dans le menu Opération)
    pub show_ops_list: bool,
    /// mode nuit (palette rouge), mode compact (fréquence + saisie), alertes de propagation
    pub night: bool,
    /// aspect : façade graphite (true, par défaut) ou bleu nuit des premières versions
    pub graphite: bool,
    pub compact: bool,
    /// mode terrain (portable : épuré, noir sur blanc, gros boutons, clavier seul)
    pub terrain: bool,
    /// seuils d'alerte batterie : PC en %, poste en volts (0 : pas d'alerte)
    pub bat_pc_low: u8,
    pub bat_rig_low: f32,
    /// batterie extérieure du poste : autonomie estimée (tension CAT au repos, capacité, consommation)
    pub ext_bat_on: bool,
    /// lifepo4 ou plomb
    pub ext_bat_chem: String,
    pub ext_bat_ah: f32,
    /// consommation en réception et en émission (A) ; en émission, l'intensité lue par le CAT l'emporte
    pub ext_bat_rx_a: f32,
    pub ext_bat_tx_a: f32,
    /// GPS : none, nmea (port série) ou gpsd ; locator mis à jour automatiquement
    pub gps_source: String,
    pub gps_port: String,
    pub gps_baud: u32,
    pub gps_host: String,
    pub gps_auto_grid: bool,
    /// auto-spot POTA/SOTA/WWFF pendant une activation, commentaire, compte SOTA
    pub autospot_on: bool,
    pub autospot_comment: String,
    pub sota_user: String,
    pub sota_pass: String,
    /// alertes DX : entité manquante, nouvelle bande, à confirmer, île IOTA ; bandes surveillées (vide = toutes)
    pub dx_alert_on: bool,
    pub dx_alert_new: bool,
    pub dx_alert_band: bool,
    pub dx_alert_unconf: bool,
    pub dx_alert_iota: bool,
    pub dx_alert_bands: Vec<String>,
    pub dx_alert_eqsl: bool,
    /// connexion au DX cluster au démarrage
    pub dx_cluster_auto: bool,
    pub prop_alerts: bool,
    /// langue de l'interface : fr ou en
    pub lang: String,
    /// Clé API personnelle PARC (parc-community.com)
    pub parc_key: String,
    /// DX cluster (hôte:port)
    pub dx_cluster: String,
    /// CW au clavier : "cat" (keyer du poste), "dtr" ou "rts" (ligne d'un port série)
    pub cw_method: String,
    pub cw_port: String,
    pub cw_wpm: u32,
    pub cw_macros: Vec<String>,
    pub cw_cq_macro: usize,
    pub cw_cq_listen: u32,
    pub cw_cq_max: u32,
    /// Modes numériques : FT4 plutôt que FT8, périphérique de sortie audio, niveau, fréquence audio d'émission
    pub dig_ft4: bool,
    pub dig_out: String,
    pub dig_level: f32,
    pub dig_tx_hz: f32,
    /// FT8 : recaler l'horloge sur le DT des stations reçues
    pub dig_clock_sync: bool,
    /// RTTY / PSK31 : mode ("psk31" ou "rtty"), fréquence audio, macros (nom, texte)
    pub kbd_mode: String,
    pub kbd_freq: f32,
    pub kbd_macros: Vec<(String, String)>,
    /// VARA : adresse et port de commande du programme VARA, variante, bande passante HF, PTT par le CAT, QSO notés seuls
    pub vara_host: String,
    pub vara_port: u16,
    pub vara_variant: String,
    pub vara_bw: u32,
    pub vara_ptt_cat: bool,
    pub vara_autolog: bool,
    /// SSTV : mode d'émission et texte incrusté
    pub sstv_mode: String,
    pub sstv_text: String,
    /// QSO affichés sur la carte : vue, jour, 30j, tout, aucun
    pub carte_filtre: String,
    pub carte_trajets: bool,
    /// carte grand écran : QSO du jour / de l'activation / 30 jours, spots, indicatifs
    pub bigmap_filtre: String,
    pub bigmap_spots: bool,
    pub bigmap_labels: bool,
    /// lien UDP avec WSJT-X
    pub wsjtx_on: bool,
    pub wsjtx_addr: String,
    pub wsjtx_port: u16,
    /// Réception des QSO d'autres logiciels (VarAC…) : activée, port UDP+TCP, depuis le réseau local
    pub logrx_on: bool,
    pub logrx_port: u16,
    pub logrx_lan: bool,
    /// messages vocaux : noms des 6 cases, micro du PC, niveau d'émission, appel auto
    pub voice_names: Vec<String>,
    pub voice_mic: String,
    pub voice_level: f32,
    pub voice_cq_wait: u32,
    pub voice_cq_max: u32,
    /// indicatif exact au nom duquel sont les comptes QSL ci-dessous (F4XXX) ; les QSO faits sous un autre indicatif
    /// (F4XXX/P, FR/F4XXX/P…) ne partent que par un compte de `qsl_accounts`
    pub qsl_call: String,
    /// comptes QSL des autres indicatifs ; écrits en un seul texte, chiffré en entier par vault.rs
    #[serde(with = "crate::qslnet::accounts_text")]
    pub qsl_accounts: Vec<crate::qslnet::Account>,
    /// QSL en ligne : comptes eQSL, LoTW (TQSL), Club Log ; date du dernier téléchargement (AAAA-MM-JJ)
    pub eqsl_user: String,
    pub eqsl_password: String,
    pub eqsl_nick: String,
    pub eqsl_since: String,
    pub lotw_user: String,
    pub lotw_password: String,
    pub lotw_since: String,
    pub tqsl_path: String,
    pub tqsl_location: String,
    pub clublog_email: String,
    pub clublog_password: String,
    pub clublog_call: String,
    pub clublog_api: String,
    /// jeton de la nouvelle API Club Log (cl_…)
    pub clublog_token: String,
    /// concours : opérateur au micro sur ce PC et numéro d'émetteur (multi-opérateur)
    pub contest_op: String,
    pub contest_tx: String,
    /// rotor : none, gs232, dcu1, rotctld ; port série et vitesse, ou hôte et port de rotctld
    pub rot_backend: String,
    pub rot_port: String,
    pub rot_baud: u32,
    pub rot_host: String,
    pub rot_tcp: u16,
    /// accès à distance, côté station : serveur actif, port, mot de passe, audio du poste envoyé, sortie audio vers le poste
    pub remote_srv_on: bool,
    pub remote_srv_port: u16,
    pub remote_srv_pass: String,
    pub remote_rx_audio: bool,
    pub remote_rout: String,
    /// accès à distance, côté opérateur : adresse de la station, mot de passe, micro et haut-parleurs de ce PC
    pub remote_host: String,
    pub remote_pass: String,
    pub remote_mic: String,
    pub remote_spk: String,
    pub remote_mic_off: bool,
    pub remote_spk_off: bool,
    /// le rotor gère aussi l'élévation (GS-232 « W », rotctld)
    pub rot_elev: bool,
    /// satellites : dernier satellite (NORAD), élévation mini des passages, pilotage du rotor
    pub sat_last: u64,
    pub sat_min_el: u32,
    pub sat_rotor: bool,
    /// QO-100 : décalage du transverter, ajouté à la fréquence du poste (MHz) ; 0 = aucun
    pub qo100_lo: f64,
    /// Dernière fréquence (MHz) et dernier mode utilisés sur chaque bande, pour y revenir
    pub band_mem: std::collections::BTreeMap<String, (f64, String)>,

    // Recherche d'indicatifs
    pub lookup_enabled: bool,
    /// afficher la photo de la station (QRZ.com, HamQTH) sous la saisie
    pub lookup_photo: bool,
    /// Ordre d'interrogation, ex. ["qrz", "hamqth", "qrzcq"]
    pub lookup_order: Vec<String>,
    pub qrz_user: String,
    pub qrz_password: String,
    pub hamqth_user: String,
    pub hamqth_password: String,
    pub qrzcq_user: String,
    pub qrzcq_password: String,

    // Waterfall (entrée audio)
    pub wf_enabled: bool,
    pub wf_device: String,
    pub wf_max_hz: f32,
    pub show_station_panel: bool,
    /// panneau station : vignette « Réglages audio » à la place du waterfall
    pub station_audio: bool,
    /// QRZ Logbook : clé API du carnet (Logbook › Settings › API key)
    pub qrz_logbook_key: String,
    /// envoi automatique des QSO notés, par service, et date de mise en route (« YYYY-MM-DD HH:MM:SS » UTC)
    pub auto_qrz: bool,
    /// HRDLog.net : indicatif du carnet et code d'envoi (Upload code), envoi auto, statut « On Air »
    pub hrdlog_call: String,
    pub hrdlog_code: String,
    pub auto_hrdlog: bool,
    pub hrdlog_onair: bool,
    pub auto_lotw: bool,
    pub auto_eqsl: bool,
    pub auto_clublog: bool,
    /// HamQTH : même compte que la recherche ; QRZCQ : clé API du carnet
    pub auto_hamqth: bool,
    pub auto_qrzcq: bool,
    pub qrzcq_key: String,
    pub auto_since: std::collections::BTreeMap<String, String>,
    /// matériel en service sur ce PC (carnet du matériel)
    pub gear: crate::gear::InUse,
    /// enregistrement audio de chaque QSO : marche, secondes gardées avant l'indicatif, QSO numériques, durée
    /// gardée pour eux, effacement après N jours (0 = jamais)
    pub rec_on: bool,
    pub rec_preroll: u32,
    pub rec_digital: bool,
    pub rec_digital_secs: u32,
    pub rec_keep_days: u32,
    /// balise WSPR : bande, puissance annoncée (dBm), fréquence audio (Hz), part des créneaux en émission (%)
    pub wspr_band: String,
    pub wspr_dbm: i32,
    pub wspr_offset: u32,
    pub wspr_pct: u32,
    /// envoyer les stations WSPR décodées à WSPRnet
    pub wspr_upload: bool,
    /// sauvegarde automatique sur clé USB : marche, dossier, copies par jour gardées
    pub usb_on: bool,
    pub usb_dir: String,
    pub usb_keep_days: u32,
    /// surveille la connexion à Internet (hors ligne : envois automatiques mis en attente)
    pub net_check: bool,
    /// APRS : SSID (0 = aucun), symbole (table + code), commentaire, position fixe (sinon GPS ou locator)
    pub aprs_ssid: u8,
    pub aprs_symbol: String,
    pub aprs_comment: String,
    pub aprs_pos: Option<(f64, f64)>,
    /// APRS-IS : connexion, serveur, rayon du filtre (km)
    pub aprs_is_on: bool,
    pub aprs_is_server: String,
    pub aprs_radius: u32,
    /// APRS radio : écoute et émission AFSK 1200, fréquence (MHz), réglage du poste, chemin, délai d'émission (ms)
    pub aprs_rf_on: bool,
    pub aprs_freq: f64,
    pub aprs_tune: bool,
    pub aprs_path: String,
    pub aprs_txdelay: u32,
    /// balise de position automatique (minutes)
    pub aprs_beacon: bool,
    pub aprs_beacon_min: u32,
    pub rig_host: String,
    pub rig_port: u16,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            device_id: uuid::Uuid::new_v4().to_string(),
            device_name: hostname(),
            active_profile: String::new(),
            sync_enabled: true,
            sync_key: String::new(),
            sync_port: 47821,
            sync_interval_s: 60,
            nc_enabled: false,
            nc_url: String::new(),
            nc_user: String::new(),
            nc_password: String::new(),
            nc_folder: "OndeLog".into(),
            home_ssids: String::new(),
            nc_interval_min: 30,
            nc_keep: 30,
            nc_sync: false,
            nc_sync_min: 5,
            rig_enabled: false,
            rig_backend: "none".into(),
            cat_model: "ic7300".into(),
            cat_port: if cfg!(windows) {
                "COM3".into()
            } else {
                "/dev/ttyUSB0".into()
            },
            cat_baud: 19200,
            cat_civ: 0x94,
            cat_lines_auto: true,
            cat_dtr: false,
            cat_power_on: false,
            cat_power_off: false,
            cat_power_cycle_update: true,
            cat_rts: false,
            active_op: String::new(),
            show_ops_list: false,
            night: false,
            graphite: true,
            compact: false,
            terrain: false,
            bat_pc_low: 20,
            bat_rig_low: 11.8,
            ext_bat_on: true,
            ext_bat_chem: "lifepo4".into(),
            ext_bat_ah: 20.0,
            ext_bat_rx_a: 1.5,
            ext_bat_tx_a: 12.0,
            gps_source: "none".into(),
            gps_port: String::new(),
            gps_baud: 9600,
            gps_host: String::new(),
            gps_auto_grid: false,
            autospot_on: false,
            autospot_comment: String::new(),
            sota_user: String::new(),
            sota_pass: String::new(),
            dx_alert_on: true,
            dx_alert_new: true,
            dx_alert_band: true,
            dx_alert_unconf: false,
            dx_alert_iota: true,
            dx_alert_bands: vec![],
            dx_alert_eqsl: false,
            dx_cluster_auto: false,
            prop_alerts: true,
            lang: "fr".into(),
            parc_key: String::new(),
            dx_cluster: "dxc.ve7cc.net:23".into(),
            cw_method: "cat".into(),
            cw_port: String::new(),
            cw_wpm: 22,
            cw_macros: crate::cw::DEFAULT_MACROS
                .iter()
                .map(|s| s.to_string())
                .collect(),
            cw_cq_macro: 0,
            cw_cq_listen: 8,
            cw_cq_max: 20,
            dig_ft4: false,
            dig_out: String::new(),
            dig_level: 0.3,
            dig_tx_hz: 1500.0,
            dig_clock_sync: true,
            kbd_mode: "psk31".into(),
            kbd_freq: 1000.0,
            kbd_macros: Vec::new(),
            vara_host: "127.0.0.1".into(),
            vara_port: 8300,
            vara_variant: "hf".into(),
            vara_bw: 2300,
            vara_ptt_cat: true,
            vara_autolog: true,
            sstv_mode: "Robot 36".into(),
            sstv_text: "{CALL} DE {MYCALL}".into(),
            carte_filtre: "vue".into(),
            carte_trajets: false,
            bigmap_filtre: "jour".into(),
            bigmap_spots: true,
            bigmap_labels: true,
            wsjtx_on: false,
            wsjtx_addr: "127.0.0.1".into(),
            wsjtx_port: 2237,
            logrx_on: true,
            logrx_port: 2333,
            logrx_lan: false,
            voice_names: vec![],
            voice_mic: String::new(),
            voice_level: 0.5,
            voice_cq_wait: 6,
            voice_cq_max: 10,
            qsl_call: String::new(),
            qsl_accounts: vec![],
            eqsl_user: String::new(),
            eqsl_password: String::new(),
            eqsl_nick: String::new(),
            eqsl_since: String::new(),
            lotw_user: String::new(),
            lotw_password: String::new(),
            lotw_since: String::new(),
            tqsl_path: String::new(),
            tqsl_location: String::new(),
            clublog_email: String::new(),
            clublog_password: String::new(),
            clublog_call: String::new(),
            clublog_api: String::new(),
            clublog_token: String::new(),
            contest_op: String::new(),
            contest_tx: "0".into(),
            rot_backend: "none".into(),
            rot_port: String::new(),
            rot_baud: 9600,
            rot_host: "127.0.0.1".into(),
            rot_tcp: 4533,
            rot_elev: false,
            remote_srv_on: false,
            remote_srv_port: crate::remote::PORT,
            remote_srv_pass: String::new(),
            remote_rx_audio: true,
            remote_rout: String::new(),
            remote_host: String::new(),
            remote_pass: String::new(),
            remote_mic: String::new(),
            remote_spk: String::new(),
            remote_mic_off: false,
            remote_spk_off: false,
            sat_last: 0,
            sat_min_el: 10,
            sat_rotor: true,
            qo100_lo: 0.0,
            band_mem: Default::default(),
            lookup_enabled: true,
            lookup_photo: true,
            lookup_order: vec!["qrz".into(), "hamqth".into(), "qrzcq".into()],
            qrz_user: String::new(),
            qrz_password: String::new(),
            hamqth_user: String::new(),
            hamqth_password: String::new(),
            qrzcq_user: String::new(),
            qrzcq_password: String::new(),
            wf_enabled: false,
            wf_device: String::new(),
            wf_max_hz: 3000.0,
            show_station_panel: true,
            station_audio: false,
            qrz_logbook_key: String::new(),
            auto_qrz: false,
            hrdlog_call: String::new(),
            hrdlog_code: String::new(),
            auto_hrdlog: false,
            hrdlog_onair: false,
            auto_lotw: false,
            auto_eqsl: false,
            auto_clublog: false,
            auto_hamqth: false,
            auto_qrzcq: false,
            qrzcq_key: String::new(),
            auto_since: Default::default(),
            gear: Default::default(),
            rec_on: false,
            rec_preroll: 20,
            rec_digital: false,
            rec_digital_secs: 60,
            rec_keep_days: 0,
            wspr_band: "20m".into(),
            wspr_dbm: 37,
            wspr_offset: 1500,
            wspr_pct: 20,
            wspr_upload: false,
            usb_on: false,
            usb_dir: String::new(),
            usb_keep_days: 30,
            net_check: true,
            aprs_ssid: 0,
            aprs_symbol: "/-".into(),
            aprs_comment: "OndeLog".into(),
            aprs_pos: None,
            aprs_is_on: false,
            aprs_is_server: "rotate.aprs2.net:14580".into(),
            aprs_radius: 100,
            aprs_rf_on: false,
            aprs_freq: 144.800,
            aprs_tune: true,
            aprs_path: "WIDE1-1,WIDE2-1".into(),
            aprs_txdelay: 300,
            aprs_beacon: false,
            aprs_beacon_min: 30,
            rig_host: "127.0.0.1".into(),
            rig_port: 4532,
        }
    }
}

pub fn hostname() -> String {
    std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .ok()
        .or_else(|| {
            std::fs::read_to_string("/etc/hostname")
                .ok()
                .map(|s| s.trim().to_string())
        })
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "PC".into())
}

pub fn data_dir() -> PathBuf {
    // Mode portable : un dossier "data" à côté de l'exécutable est prioritaire
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let p = dir.join("data");
            if p.is_dir() {
                return p;
            }
        }
    }
    let dir = directories::ProjectDirs::from("fr", "OndeLog", "OndeLog")
        .map(|d| d.data_dir().to_path_buf())
        .unwrap_or_else(|| PathBuf::from("ondelog-data"));
    let _ = std::fs::create_dir_all(&dir);
    dir
}

impl Settings {
    fn path() -> PathBuf {
        data_dir().join("settings.json")
    }
    pub fn load() -> Settings {
        let mut v: serde_json::Map<String, serde_json::Value> = std::fs::read_to_string(Self::path())
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
        crate::vault::load(&mut v);
        let mut s: Settings = serde_json::from_value(v.into()).unwrap_or_default();
        if s.rig_enabled && s.rig_backend == "none" {
            s.rig_backend = "rigctld".into(); // reprise des réglages de la version 0.1
            s.rig_enabled = false;
        }
        s.save();
        s
    }
    /// Écrit settings.json ; les mots de passe y sont chiffrés (vault.rs)
    pub fn save(&self) {
        // une écriture à la fois : plusieurs fils enregistrent les réglages dans le même fichier provisoire
        static WRITE: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _g = WRITE.lock().unwrap();
        let Ok(serde_json::Value::Object(mut v)) = serde_json::to_value(self) else { return };
        crate::vault::save(&mut v);
        if let Ok(t) = serde_json::to_string_pretty(&v) {
            let tmp = Self::path().with_extension("tmp");
            if write_private(&tmp, t.as_bytes()).is_ok() {
                let _ = std::fs::rename(tmp, Self::path());
            }
        }
    }
}

/// Fichier lisible par l'utilisateur seul (sous Windows, le dossier des données l'est déjà)
pub fn write_private(p: &std::path::Path, data: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let _ = std::fs::remove_file(p);
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    let mut f = o.open(p)?;
    f.write_all(data)
}

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod about_ui;
mod adif;
mod audio;
mod backup;
mod cloudsync;
mod bandplan;
mod award;
mod awards;
mod awards_ui;
mod dxalert;
mod dxalert_ui;
mod bigmap_ui;
mod bilan;
mod bands;
mod carte;
mod carte_ui;
mod cat;
mod contest;
mod cw;
mod cw_ui;
mod db;
mod dxcc;
mod dig;
mod dig_ui;
mod ft8;
mod logrx;
mod lookup;
mod mem;
mod mem_ui;
mod kbd_ui;
mod modem;
mod sstv_ui;
mod txaudio;
mod ops_ui;
mod qsl;
mod qslnet;
mod propag;
mod gear;
mod gear_ui;
mod qsorec;
mod wspr;
mod wspr_ui;
mod aprs;
mod aprs_ui;
mod osm;
mod usbbak;
mod facade;
mod netstate;
mod outbox_ui;
mod qslview;
mod progexport;
mod qsorec_ui;
mod propag_ui;
mod refs;
mod rotor;
mod i18n;
mod sat;
mod sat_ui;
mod remote;
mod remote_ui;
mod txaudio_ui;
mod rotor_ui;
mod batch_ui;
mod import_ui;
mod rigctl;
mod rig_ui;
mod settings;
mod sign;
mod sign_ui;
mod shared;
mod solar;
mod spots;
mod spots_ui;
mod stats_ui;
mod sync;
mod autospot;
mod prep;
mod battery;
mod gps;
mod gps_ui;
mod terrain_ui;
mod theme;
mod updater;
mod vault;
mod vara;
mod vara_ui;
mod view_ui;
mod qo100;
mod quick;
/// Aide de la saisie rapide sur une ligne (bulle de la case Indicatif)
const QUICK_HELP: &str = "Saisie rapide : tout le QSO sur une ligne, puis Entrée. Exemple : F4ABC 57 55 #012 Jean. Reconnus dans n'importe quel ordre : reports (envoyé puis reçu), #numéro reçu en concours, locator, fréquence (14.074 ou 7074k), bande (40m), mode (CW, SSB, FT8…), QO-100, puissance (5w), heure UTC (1432z), référence POTA, WWFF, SOTA ou IOTA. Le premier mot restant est le prénom, la suite va dans le commentaire.";
mod voice_ui;
mod wsjtx;

use db::{Db, Profile, Qso};
use eframe::egui;
use egui::{Align, Color32, Key, Layout, RichText};
use egui_extras::{Column, TableBuilder};
use settings::Settings;
use shared::Shared;
use std::collections::BTreeSet;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, RwLock};
use std::time::Instant;

// ---------------------------------------------------------------------------------------------
// QSL : champs ADIF standard stockés dans les champs "extra" du QSO
// ---------------------------------------------------------------------------------------------

const SENT_VALUES: &[(&str, &str)] = &[
    ("", "—"),
    ("Y", "Oui"),
    ("N", "Non"),
    ("R", "Demandée"),
    ("Q", "En file"),
    ("I", "Ignorer"),
];
const RCVD_VALUES: &[(&str, &str)] = &[
    ("", "—"),
    ("Y", "Oui"),
    ("N", "Non"),
    ("R", "Demandée"),
    ("I", "Ignorer"),
    ("V", "Vérifiée"),
];
const VIA_VALUES: &[(&str, &str)] = &[
    ("", "—"),
    ("B", "Bureau"),
    ("D", "Direct"),
    ("E", "Électronique"),
];

/// (libellé, champ statut envoyé, date envoi, champ statut reçu, date réception)
const QSL_KINDS: &[(&str, &str, &str, &str, &str)] = &[
    ("Papier", "QSL_SENT", "QSLSDATE", "QSL_RCVD", "QSLRDATE"),
    (
        "LoTW",
        "LOTW_QSL_SENT",
        "LOTW_QSLSDATE",
        "LOTW_QSL_RCVD",
        "LOTW_QSLRDATE",
    ),
    (
        "eQSL",
        "EQSL_QSL_SENT",
        "EQSL_QSLSDATE",
        "EQSL_QSL_RCVD",
        "EQSL_QSLRDATE",
    ),
];

fn ex<'a>(q: &'a Qso, k: &str) -> &'a str {
    q.extra.get(k).map(|s| s.as_str()).unwrap_or("")
}
const ICON_PNG: &[u8] = include_bytes!("../assets/icon.png");

fn set_ex(q: &mut Qso, k: &str, v: &str) {
    if v.is_empty() {
        q.extra.remove(k);
    } else {
        q.extra.insert(k.to_string(), v.to_string());
    }
}
/// Date et heure sans les secondes (« AAAA-MM-JJ HH:MM »), sans jamais couper au milieu d'un caractère
pub(crate) fn st16(s: &str) -> &str {
    s.get(..16).unwrap_or(s)
}

fn today() -> String {
    chrono::Utc::now().format("%Y%m%d").to_string()
}

fn qsl_summary(q: &Qso, sent: bool) -> String {
    let mut s = String::new();
    for (label, sf, _, rf, _) in QSL_KINDS {
        let v = ex(q, if sent { sf } else { rf });
        if v == "Y" || v == "V" {
            s.push(label.chars().next().unwrap());
        }
    }
    if q.extra
        .get("CLUBLOG_QSO_UPLOAD_STATUS")
        .map(|s| s == "Y")
        .unwrap_or(false)
        && sent
    {
        s.push('C');
    }
    s
}

#[derive(Clone, Copy, PartialEq)]
enum ViewFilter {
    All,
    ActiveProfile,
    ActiveOperation,
    MyActivations,
    Chases,
    PaperToSend,
    PaperNotReceived,
    LotwNotSent,
    EqslNotSent,
    ClublogNotSent,
}

impl ViewFilter {
    const ALL: [ViewFilter; 10] = [
        ViewFilter::All,
        ViewFilter::ActiveProfile,
        ViewFilter::ActiveOperation,
        ViewFilter::MyActivations,
        ViewFilter::Chases,
        ViewFilter::PaperToSend,
        ViewFilter::PaperNotReceived,
        ViewFilter::LotwNotSent,
        ViewFilter::EqslNotSent,
        ViewFilter::ClublogNotSent,
    ];
    fn label(self) -> &'static str {
        match self {
            ViewFilter::All => "Tous les QSO",
            ViewFilter::ActiveProfile => "Profil actif uniquement",
            ViewFilter::ActiveOperation => "Opération en cours",
            ViewFilter::MyActivations => "Mes activations (référence chez moi)",
            ViewFilter::Chases => "Chasses (référence du correspondant)",
            ViewFilter::PaperToSend => "QSL papier à envoyer (demandée / en file)",
            ViewFilter::PaperNotReceived => "QSL papier envoyée, non reçue",
            ViewFilter::LotwNotSent => "LoTW non envoyés",
            ViewFilter::EqslNotSent => "eQSL non envoyés",
            ViewFilter::ClublogNotSent => "Club Log non envoyés",
        }
    }
    fn keep(self, q: &Qso, profile: &str, op: &str) -> bool {
        match self {
            ViewFilter::All => true,
            ViewFilter::ActiveProfile => ex(q, "APP_ONDELOG_PROFILE") == profile,
            ViewFilter::ActiveOperation => !op.is_empty() && ex(q, "APP_ONDELOG_OP") == op,
            ViewFilter::MyActivations => refs::my_ref(&q.extra).is_some(),
            ViewFilter::Chases => refs::their_ref(&q.extra).is_some(),
            ViewFilter::PaperToSend => matches!(ex(q, "QSL_SENT"), "R" | "Q"),
            ViewFilter::PaperNotReceived => {
                ex(q, "QSL_SENT") == "Y" && !matches!(ex(q, "QSL_RCVD"), "Y" | "V")
            }
            ViewFilter::LotwNotSent => !matches!(ex(q, "LOTW_QSL_SENT"), "Y" | "I"),
            ViewFilter::EqslNotSent => !matches!(ex(q, "EQSL_QSL_SENT"), "Y" | "I"),
            ViewFilter::ClublogNotSent => ex(q, "CLUBLOG_QSO_UPLOAD_STATUS") != "Y",
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Formulaire de saisie
// ---------------------------------------------------------------------------------------------

struct Form {
    q: Qso,
    freq: String,
    date: String,
    time: String,
    auto_time: bool,
    editing: bool,
    focus_call: bool,
    /// référence de la station contactée (point à point)
    p2p_prog: String,
    p2p_ref: String,
    /// concours : échange envoyé (rempli tout seul tant que stx_auto) et reçu
    stx: String,
    srx: String,
    stx_auto: bool,
}

impl Form {
    fn new() -> Form {
        Form {
            q: Qso {
                mode: "SSB".into(),
                rst_sent: "59".into(),
                rst_rcvd: "59".into(),
                ..Default::default()
            },
            freq: String::new(),
            date: String::new(),
            time: String::new(),
            auto_time: true,
            editing: false,
            focus_call: true,
            p2p_prog: String::new(),
            p2p_ref: String::new(),
            stx: String::new(),
            srx: String::new(),
            stx_auto: true,
        }
    }
    /// Prépare le QSO suivant en gardant fréquence, bande, mode et puissance
    fn next(&mut self) {
        let keep = Qso {
            freq: self.q.freq,
            band: self.q.band.clone(),
            mode: self.q.mode.clone(),
            rst_sent: bands::default_rst(&self.q.mode).into(),
            rst_rcvd: bands::default_rst(&self.q.mode).into(),
            tx_pwr: if self.editing {
                String::new()
            } else {
                self.q.tx_pwr.clone()
            },
            ..Default::default()
        };
        self.q = keep;
        self.p2p_ref.clear();
        self.srx.clear();
        self.stx_auto = true;
        self.auto_time = true;
        self.editing = false;
        self.focus_call = true;
    }
    fn load(&mut self, q: &Qso) {
        self.q = q.clone();
        self.freq = if q.freq > 0.0 {
            format!("{:.4}", q.freq)
        } else {
            String::new()
        };
        let (d, t) = q.start.split_once(' ').unwrap_or((&q.start, ""));
        self.date = d.to_string();
        self.time = t.to_string();
        self.auto_time = false;
        self.editing = true;
        self.stx = contest::exchange(q, true);
        self.srx = contest::exchange(q, false);
        self.stx_auto = false;
        let (p, r) = refs::their_ref(&q.extra).unwrap_or_default();
        self.p2p_prog = p;
        self.p2p_ref = r;
    }
}

// ---------------------------------------------------------------------------------------------
// Application
// ---------------------------------------------------------------------------------------------

struct App {
    shared: Arc<Shared>,
    db: Db,
    qsos: Vec<Qso>,
    import_plan: Option<import_ui::ImportPlan>,
    batch: batch_ui::BatchUi,
    seen_version: u64,
    view: Vec<usize>,
    view_key: Option<(String, u8, String, usize)>,
    profiles: Vec<Profile>,
    form: Form,
    search: String,
    filter: ViewFilter,
    selected: BTreeSet<String>,
    last_clicked: Option<usize>,
    toast: Option<(String, Instant)>,
    last_rig: Option<(f64, String)>,
    /// la saisie modifiait un QSO à l'image précédente : en sortant de la modification, elle reprend le poste
    was_editing: bool,
    lookup: lookup::Lookup,
    flags: egui::TextureHandle,
    wf: Arc<Mutex<audio::Waterfall>>,
    wf_tex: Option<egui::TextureHandle>,
    wf_gen: u64,
    call_changed_at: Instant,
    last_call: String,
    lookup_applied: String,
    /// valeurs (nom, QTH, locator) écrites par la dernière recherche : remplaçables tant que l'opérateur n'y a pas touché
    auto_fill: [String; 3],
    /// STATE et IOTA remplis par la recherche
    auto_extra: [String; 2],
    ports_cache: Vec<(String, String)>,
    probe: Arc<Mutex<(bool, Option<Result<(String, u32, f64), String>>)>>,
    settings_tab: u8,
    upd: Arc<Mutex<updater::UpdState>>,
    upd_win: bool,
    upd_notified: bool,
    about_win: bool,
    sign: sign_ui::SignUi,
    about: about_ui::AboutUi,
    logo: egui::TextureHandle,
    qsl_win: Option<qsl::Designer>,
    ops: Vec<db::Operation>,
    refdb: Option<refs::RefDb>,
    refs_job: Arc<Mutex<refs::Job>>,
    offline_win: bool,
    op_win: Option<db::Operation>,
    confirm_delete_op: Option<String>,
    freq_edit: Option<String>,
    spots: spots::Spots,
    spots_win: bool,
    spots_tab: usize,
    spots_band_only: bool,
    spots_mode: String,
    spots_cmd: String,
    cw_win: bool,
    keyer: cw::Keyer,
    cw_text: String,
    cw_rx: Option<cw_ui::CwRx>,
    cw_cq: Option<cw_ui::CwCq>,
    cw_ports: Vec<String>,
    mem: mem_ui::MemUi,
    dig: dig_ui::DigUi,
    dig_engine: Option<dig::Engine>,
    dig_outs: Vec<String>,
    kbd: kbd_ui::KbdUi,
    vara: vara_ui::VaraUi,
    sstv: sstv_ui::SstvUi,
    carte: carte_ui::Carte,
    wsjtx: Arc<Mutex<wsjtx::State>>,
    logrx: Arc<Mutex<logrx::State>>,
    voice: voice_ui::VoiceUi,
    rotor: rotor::RotorLink,
    rotor_ui: rotor_ui::RotorUi,
    sat_ui: sat_ui::SatUi,
    remote_srv: remote::Server,
    remote_ui: remote_ui::RemoteUi,
    txa: txaudio_ui::TxAudioUi,
    rig: rig_ui::RigUi,
    /// spot à envoyer au cluster : (indicatif, commentaire)
    spot_send: (String, String),
    /// choix de région proposé pour le profil actif (None = pas de question en cours)
    region_ask: Option<(String, u8)>,
    region_dismissed: bool,
    lookup_requested: std::collections::HashSet<String>,
    audio_cache: Vec<String>,
    // fenêtres
    settings_win: Option<Settings>,
    profiles_win: Option<(Option<usize>, Profile)>,
    stats_win: bool,
    stats: stats_ui::StatsUi,
    awards: awards_ui::AwardsUi,
    dxal: dxalert::DxAlerts,
    bigmap: bigmap_ui::BigMap,
    bilan: bilan::BilanUi,
    qslnet: qslnet::Job,
    qauto: qslnet::Auto,
    propag: propag_ui::PropagUi,
    gear_list: Vec<gear::Gear>,
    gear_ui: gear_ui::GearUi,
    qrec: qsorec::QsoRec,
    qrec_win: bool,
    wspr_ui: wspr_ui::WsprUi,
    aprs_ui: aprs_ui::AprsUi,
    usb: usbbak::UsbBak,
    outbox: outbox_ui::Outbox,
    qslv: qslview::QslView,
    /// images vues depuis le démarrage, pour caler la fenêtre sur l'écran du PC
    fit_frames: u32,
    cat_drop_told: bool,
    fill: lookup::Batch,
    vstate: view_ui::ViewState,
    bat: battery::BatState,
    gps_ui: gps_ui::GpsUi,
    autospot: autospot::AutoSpot,
    prep: prep::PrepUi,
    confirm_delete: bool,
    dupe_cache: (String, Vec<usize>),
    /// cause du plantage précédent, montrée au démarrage
    crash: Option<String>,
    /// photo de la station (indicatif, image)
    photo_tex: Option<(String, egui::TextureHandle)>,
    /// référence d'activation remplie d'après les spots : (indicatif, programme, référence, heure du spot)
    p2p_auto: (String, String, String, String),
    spot_req: Option<Instant>,
    /// trafic en cours par le satellite QO-100
    qo100: bool,
}

impl App {
    fn new(cc: &eframe::CreationContext, settings: Settings) -> App {
        let ctx = cc.egui_ctx.clone();
        theme::set_night(settings.night);
        theme::set_sun(settings.terrain);
        theme::set_graphite(settings.graphite);
        i18n::set_lang(&settings.lang);
        theme::apply(&ctx);
        let flags = {
            let img = image::load_from_memory(dxcc::FLAGS_PNG)
                .expect("drapeaux")
                .to_rgba8();
            let size = [img.width() as usize, img.height() as usize];
            ctx.load_texture(
                "flags",
                egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw()),
                egui::TextureOptions::LINEAR,
            )
        };
        let logo = {
            let img = image::load_from_memory(ICON_PNG).expect("icône").to_rgba8();
            let size = [img.width() as usize, img.height() as usize];
            ctx.load_texture(
                "logo",
                egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw()),
                egui::TextureOptions::LINEAR,
            )
        };
        let shared = Arc::new(Shared {
            settings: RwLock::new(settings),
            status: Mutex::new(Default::default()),
            data_version: Default::default(),
            local_change: Default::default(),
            sync_now: Default::default(),
            cloud_now: Default::default(),
            backup_now: Default::default(),
            cat_pause: Default::default(),
            rig_cmds: Default::default(),
            cat_port: Default::default(),
            ctx,
            db_path: db::db_path(),
        });
        let db = Db::open(&shared.db_path).expect("impossible d'ouvrir la base de données");
        sync::start(shared.clone());
        backup::start(shared.clone());
        cloudsync::start(shared.clone());
        cat::start(shared.clone());
        gps::start(shared.clone());
        solar::start(shared.clone());
        netstate::start(shared.clone());
        let wf: Arc<Mutex<audio::Waterfall>> = Default::default();
        audio::start(shared.clone(), wf.clone());
        let lookup = lookup::Lookup::start(shared.clone());
        let spots = spots::Spots::start(shared.clone());
        let wsjtx = wsjtx::start(shared.clone());
        let logrx = logrx::start(shared.clone());
        let rotor = rotor::start(shared.clone());
        let remote_srv = remote::start(shared.clone());
        let mut app = App {
            shared,
            db,
            qsos: vec![],
            import_plan: None,
            batch: Default::default(),
            seen_version: u64::MAX,
            view: vec![],
            view_key: None,
            profiles: vec![],
            form: Form::new(),
            search: String::new(),
            filter: ViewFilter::All,
            selected: BTreeSet::new(),
            last_clicked: None,
            toast: None,
            last_rig: None,
            was_editing: false,
            lookup,
            flags,
            wf,
            wf_tex: None,
            wf_gen: 0,
            call_changed_at: Instant::now(),
            last_call: String::new(),
            lookup_applied: String::new(),
            auto_fill: Default::default(),
            auto_extra: Default::default(),
            ports_cache: vec![],
            probe: Default::default(),
            settings_tab: 0,
            upd: Default::default(),
            upd_win: false,
            upd_notified: false,
            about_win: false,
            sign: Default::default(),
            about: Default::default(),
            logo,
            qsl_win: None,
            ops: vec![],
            refdb: refs::RefDb::open().ok(),
            refs_job: Default::default(),
            offline_win: false,
            op_win: None,
            confirm_delete_op: None,
            freq_edit: None,
            spots,
            spots_win: false,
            spots_tab: 0,
            spots_band_only: false,
            spots_mode: "Tous".into(),
            spots_cmd: String::new(),
            cw_win: false,
            keyer: Default::default(),
            cw_text: String::new(),
            cw_rx: None,
            cw_cq: None,
            cw_ports: Vec::new(),
            mem: Default::default(),
            dig: Default::default(),
            dig_engine: None,
            dig_outs: Vec::new(),
            kbd: Default::default(),
            vara: Default::default(),
            sstv: Default::default(),
            carte: Default::default(),
            wsjtx,
            logrx,
            voice: Default::default(),
            rotor,
            rotor_ui: Default::default(),
            sat_ui: Default::default(),
            remote_srv,
            remote_ui: Default::default(),
            txa: Default::default(),
            rig: Default::default(),
            spot_send: Default::default(),
            region_ask: None,
            region_dismissed: false,
            lookup_requested: Default::default(),
            audio_cache: vec![],
            settings_win: None,
            profiles_win: None,
            stats_win: false,
            stats: Default::default(),
            awards: Default::default(),
            dxal: Default::default(),
            bigmap: Default::default(),
            bilan: Default::default(),
            qslnet: Default::default(),
            qauto: Default::default(),
            propag: Default::default(),
            gear_list: vec![],
            gear_ui: Default::default(),
            qrec: Default::default(),
            qrec_win: false,
            wspr_ui: Default::default(),
            aprs_ui: Default::default(),
            usb: Default::default(),
            outbox: Default::default(),
            qslv: Default::default(),
            fit_frames: 0,
            cat_drop_told: false,
            fill: Default::default(),
            vstate: Default::default(),
            bat: Default::default(),
            gps_ui: Default::default(),
            autospot: Default::default(),
            prep: Default::default(),
            confirm_delete: false,
            dupe_cache: (String::from("\u{0}"), vec![]),
            crash: std::fs::read_to_string(crash_file()).ok().map(|t| {
                let _ = std::fs::rename(crash_file(), settings::data_dir().join("plantage-precedent.txt"));
                t
            }),
            photo_tex: None,
            p2p_auto: Default::default(),
            spot_req: None,
            qo100: false,
        };
        updater::cleanup();
        updater::start_background(app.shared.clone(), app.upd.clone());
        app.reload();
        if app.profiles.is_empty() {
            let mut p = Profile {
                name: "Station fixe".into(),
                tx_pwr: "100".into(),
                ..Default::default()
            };
            app.db.save_profile(&mut p);
            app.reload();
            app.profiles_win = Some((Some(0), app.profiles[0].clone()));
        }
        let active = app.shared.settings().active_profile;
        if !app.profiles.iter().any(|p| p.name == active) {
            let name = app.profiles[0].name.clone();
            app.set_active_profile(&name);
        }
        app.qslnet_init();
        app.form.q.tx_pwr = app
            .active_profile()
            .map(|p| p.tx_pwr.clone())
            .unwrap_or_default();
        if let Some(o) = app.active_op() {
            if !o.tx_pwr.is_empty() {
                app.form.q.tx_pwr = o.tx_pwr.clone();
            }
            app.filter = ViewFilter::ActiveOperation;
        } else if !app.shared.settings().active_op.is_empty() {
            app.set_active_op("");
        }
        app
    }

    fn reload(&mut self) {
        self.qsos = self.db.all_active();
        self.profiles = self.db.profiles(false);
        self.ops = self.db.operations(false);
        self.gear_list = self.db.gear(false);
        self.view_key = None;
        self.dupe_cache.0 = "\u{0}".into();
        self.seen_version = self.shared.data_version.load(Ordering::SeqCst);
    }

    fn toast(&mut self, s: impl Into<String>) {
        self.toast = Some((crate::i18n::tr(s.into()), Instant::now()));
    }

    fn device_id(&self) -> String {
        self.shared.settings().device_id
    }

    /// Applique la région IARU du profil actif et la demande si elle n'a jamais été choisie
    fn region_check(&mut self, ctx: &egui::Context) {
        let Some(p) = self.active_profile().cloned() else {
            return;
        };
        bandplan::set_region(p.iaru_region());
        if p.region == 0 && !p.station_callsign.trim().is_empty() && !self.region_dismissed {
            if self
                .region_ask
                .as_ref()
                .map(|a| a.0 != p.name)
                .unwrap_or(true)
            {
                self.region_ask = Some((p.name.clone(), p.iaru_region()));
            }
        }
        let Some((name, mut r)) = self.region_ask.take() else {
            return;
        };
        let mut done = false;
        let mut later = false;
        egui::Window::new(crate::i18n::tr("Région IARU de la station"))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.label(crate::i18n::tr(format!("Dans quelle région IARU se trouve la station du profil « {name} » ({}) ?", p.station_callsign)));
                ui.label(RichText::new(crate::i18n::tr("Elle détermine les bandes, leurs limites, le plan de bandes affiché et les avertissements hors bande.")).small().color(theme::MUTED()));
                ui.add_space(6.0);
                for (k, n) in bandplan::REGION_NAMES {
                    ui.radio_value(&mut r, k, crate::i18n::tr(n));
                }
                ui.label(RichText::new(crate::i18n::tr(format!("Proposée d'après l'indicatif et le locator : Région {}", bandplan::guess_region(&p.station_callsign, &p.my_gridsquare)))).small().color(theme::MUTED()));
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui.add(theme::primary("Valider")).clicked() {
                        done = true;
                    }
                    if ui.button(crate::i18n::tr("Plus tard")).clicked() {
                        later = true;
                    }
                });
            });
        if done {
            if let Some(mut pr) = self.profiles.iter().find(|x| x.name == name).cloned() {
                pr.region = r;
                self.db.save_profile(&mut pr);
                self.local_changed();
                bandplan::set_region(r);
                self.toast(format!("Région {r} enregistrée pour « {name} »"));
            }
        } else if later {
            self.region_dismissed = true;
        } else {
            self.region_ask = Some((name, r));
        }
    }

    fn active_profile(&self) -> Option<&Profile> {
        let name = self.shared.settings().active_profile;
        self.profiles.iter().find(|p| p.name == name)
    }

    fn active_op(&self) -> Option<&db::Operation> {
        let id = self.shared.settings().active_op;
        if id.is_empty() {
            return None;
        }
        self.ops.iter().find(|o| o.uuid == id)
    }

    /// Concours en cours pour le formulaire : l'opération du QSO modifié, sinon l'opération active
    fn form_contest(&self) -> Option<&db::Operation> {
        let o = if self.form.editing {
            let id = ex(&self.form.q, "APP_ONDELOG_OP");
            self.ops.iter().find(|o| o.uuid == id)
        } else {
            self.active_op()
        };
        o.filter(|o| contest::is_contest(o))
    }

    /// Échange envoyé automatique : numéro de série suivant et/ou partie fixe
    fn auto_stx(&self, o: &db::Operation) -> String {
        let mut v = vec![];
        if o.contest.serial {
            v.push(format!("{:03}", contest::next_serial(&self.qsos, &o.uuid)));
        }
        if !o.contest.exch.trim().is_empty() {
            v.push(o.contest.exch.trim().to_uppercase());
        }
        v.join(" ")
    }

    fn set_active_op(&mut self, id: &str) {
        let mut s = self.shared.settings.write().unwrap();
        s.active_op = id.to_string();
        s.save();
        drop(s);
        if let Some(o) = self.ops.iter().find(|o| o.uuid == id) {
            if !o.tx_pwr.is_empty() {
                self.form.q.tx_pwr = o.tx_pwr.clone();
            }
        }
        self.filter = if id.is_empty() {
            ViewFilter::All
        } else {
            ViewFilter::ActiveOperation
        };
        self.view_key = None;
    }

    fn op_count(&self, id: &str) -> usize {
        self.qsos
            .iter()
            .filter(|q| ex(q, "APP_ONDELOG_OP") == id)
            .count()
    }

    fn set_active_profile(&mut self, name: &str) {
        let mut s = self.shared.settings.write().unwrap();
        s.active_profile = name.to_string();
        s.save();
        drop(s);
        self.view_key = None;
    }

    fn local_changed(&mut self) {
        self.shared.local_change.store(true, Ordering::SeqCst);
        self.reload();
    }

    fn refresh_view(&mut self) {
        let cfg = self.shared.settings();
        let (profile, op) = (cfg.active_profile, cfg.active_op);
        let key = (
            self.search.to_uppercase(),
            self.filter as u8,
            format!("{profile}|{op}"),
            self.qsos.len(),
        );
        if self.view_key.as_ref() == Some(&key) {
            return;
        }
        let needle = key.0.trim().to_string();
        self.view = self
            .qsos
            .iter()
            .enumerate()
            .filter(|(_, q)| self.filter.keep(q, &profile, &op))
            .filter(|(_, q)| {
                needle.is_empty()
                    || q.call.contains(&needle)
                    || q.gridsquare.contains(&needle)
                    || q.name.to_uppercase().contains(&needle)
                    || q.qth.to_uppercase().contains(&needle)
                    || q.start.starts_with(&needle)
                    || q.band.to_uppercase() == needle
                    || q.mode == needle
                    || refs::ref_label(refs::my_ref(&q.extra)).contains(&needle)
                    || refs::ref_label(refs::their_ref(&q.extra)).contains(&needle)
            })
            .map(|(i, _)| i)
            .collect();
        self.view_key = Some(key);
    }

    /// QSO concernés par une action groupée : la sélection, sinon la vue filtrée
    /// Cartes QSL de la sélection (ou de la vue) avec la carte par défaut, en PDF
    fn quick_qsl(&mut self) {
        let tpl = qsl::Template::default_template();
        let list = self.targets();
        let cards = qsl::cards(&list, tpl.qsos_per_card.max(1));
        if cards.is_empty() {
            return self.toast("Aucun QSO");
        }
        let Some(p) = rfd::FileDialog::new().set_file_name("cartes-qsl.pdf").add_filter("PDF", &["pdf"]).save_file() else {
            return;
        };
        let prof = self.active_profile().cloned();
        let mut r = qsl::Renderer::default();
        match qsl::export_pdf(&mut r, &tpl, &cards, prof.as_ref(), &p) {
            Ok(n) => {
                self.toast(format!("{n} cartes QSL enregistrées dans {}", p.display()));
                qsl::open_file(&p);
            }
            Err(e) => self.toast(format!("Erreur : {e}")),
        }
    }

    fn targets(&self) -> Vec<Qso> {
        if self.selected.is_empty() {
            self.view.iter().map(|&i| self.qsos[i].clone()).collect()
        } else {
            self.qsos
                .iter()
                .filter(|q| self.selected.contains(&q.uuid))
                .cloned()
                .collect()
        }
    }

    fn save_form(&mut self) {
        if quick::is_line(&self.form.q.call) {
            self.quick_apply();
        }
        let f = &mut self.form;
        let call = f.q.call.trim().to_uppercase();
        if call.is_empty() {
            self.toast("Indicatif vide");
            return;
        }
        f.q.call = call;
        f.q.freq = f.freq.trim().replace(',', ".").parse().unwrap_or(0.0);
        if f.q.band.is_empty() {
            f.q.band = bands::band_for(f.q.freq).unwrap_or("").to_string();
        }
        if f.auto_time && !f.editing {
            f.q.start = chrono::Utc::now().format("%Y-%m-%d %H:%M:%S").to_string();
        } else {
            let mut t = f.time.trim().replace(':', "");
            while t.len() < 6 {
                t.push('0');
            }
            let d = f.date.trim().replace('-', "");
            if d.len() != 8
                || !d.chars().all(|c| c.is_ascii_digit())
                || !t.chars().all(|c| c.is_ascii_digit())
            {
                self.toast("Date (AAAA-MM-JJ) ou heure (HH:MM) invalide");
                return;
            }
            f.q.start = format!(
                "{}-{}-{} {}:{}:{}",
                &d[0..4],
                &d[4..6],
                &d[6..8],
                &t[0..2],
                &t[2..4],
                &t[4..6]
            );
        }
        f.q.gridsquare = f.q.gridsquare.trim().to_uppercase();
        let mut q = f.q.clone();
        if let Some(i) = awards::norm_iota(ex(&q, "IOTA")) {
            q.extra.insert("IOTA".into(), i);
        }
        if awards::qso_dxcc(&q).map(awards::is_fr).unwrap_or(false) {
            if let Some(d) = awards::norm_dep(ex(&q, "STATE")) {
                q.extra.insert("STATE".into(), d);
            }
        }
        if !f.editing {
            if let Some(p) = self.active_profile() {
                p.apply(&mut q);
            }
            if let Some(o) = self.active_op() {
                o.apply(&mut q);
                if !o.tx_pwr.is_empty() && q.tx_pwr.is_empty() {
                    q.tx_pwr = o.tx_pwr.clone();
                }
            }
            gear::apply(&self.shared.settings().gear, &self.gear_list, &mut q);
            self.qrec_attach(&mut q, false);
        }
        // référence point à point
        for k in refs::THEIR_KEYS {
            q.extra.remove(*k);
        }
        let p2p_prog = self.form.p2p_prog.clone();
        if !p2p_prog.is_empty() && !self.form.p2p_ref.trim().is_empty() {
            let full = match &self.refdb {
                Some(db) => db.expand(&p2p_prog, &self.form.p2p_ref, ""),
                None => (self.form.p2p_ref.trim().to_uppercase(), None),
            };
            for (k, v) in refs::their_fields(&p2p_prog, &full.0) {
                q.extra.insert(k.to_string(), v);
            }
            if q.gridsquare.is_empty() {
                if let Some(info) = full.1 {
                    q.gridsquare = info.grid.to_uppercase();
                }
            }
        }
        let by_qo100 = if self.form.editing { qo100::is(&q) } else { self.qo100 };
        if by_qo100 {
            q.freq = parse_freq_input(&self.form.freq).unwrap_or(0.0);
            qo100::fill(&mut q, self.shared.settings().qo100_lo);
        } else if !self.form.editing {
            self.sat_fill(&mut q);
        }
        if let Some(e) = dxcc::lookup(&q.call) {
            q.extra
                .entry("DXCC".into())
                .or_insert_with(|| e.dxcc.to_string());
            q.extra
                .entry("COUNTRY".into())
                .or_insert_with(|| e.name.clone());
            q.extra
                .entry("CONT".into())
                .or_insert_with(|| e.continent.clone());
            if !e.cq.is_empty() {
                q.extra.entry("CQZ".into()).or_insert_with(|| e.cq.clone());
            }
        }
        // concours : échange et opérateur au micro
        if let Some(o) = self.form_contest().cloned() {
            if !self.form.editing && self.form.stx_auto {
                self.form.stx = self.auto_stx(&o);
            }
            contest::put_exchange(&mut q, &self.form.stx, &self.form.srx);
            if !self.form.editing {
                let st = self.shared.settings();
                let who = st.contest_op.trim().to_uppercase();
                if !who.is_empty() {
                    q.extra.insert("OPERATOR".into(), who);
                }
                if o.contest.cat_transmitter == "TWO" || !st.contest_tx.trim().is_empty() {
                    q.extra.insert("APP_ONDELOG_TX".into(), st.contest_tx.trim().to_string());
                }
            }
        }
        let dev = self.device_id();
        let editing = self.form.editing;
        match self.db.save_local(&mut q, &dev) {
            Ok(_) => {
                self.toast(format!(
                    "{} {} : {}",
                    if editing { "Modifié" } else { "Enregistré" },
                    q.call,
                    st16(&q.start)
                ));
                self.form.next();
                if !editing {
                    self.form.q.tx_pwr = q.tx_pwr.clone();
                }
                self.local_changed();
                if !editing {
                    self.autospot_qso(&q);
                }
            }
            Err(e) => self.toast(format!("Erreur : {e}")),
        }
    }

    /// QSO venu d'un autre programme (WSJT-X…) : complété par le profil, l'opération et le pays, sauf doublon
    fn log_external(&mut self, mut q: Qso, source: &str) {
        if self.qo100 {
            qo100::fill(&mut q, self.shared.settings().qo100_lo);
        }
        let minute = |s: &str| s.get(..16).unwrap_or(s).to_string();
        let dup = self.qsos.iter().any(|x| {
            !x.deleted && x.call == q.call && x.band.eq_ignore_ascii_case(&q.band) && x.mode == q.mode && minute(&x.start) == minute(&q.start)
        });
        if dup {
            return;
        }
        let (call, grid) = (q.station_callsign.clone(), q.my_gridsquare.clone());
        if let Some(p) = self.active_profile() {
            p.apply(&mut q);
        }
        if let Some(o) = self.active_op() {
            o.apply(&mut q);
        }
        gear::apply(&self.shared.settings().gear, &self.gear_list, &mut q);
        self.qrec_attach(&mut q, true);
        if q.station_callsign.is_empty() {
            q.station_callsign = call;
        }
        if q.my_gridsquare.is_empty() {
            q.my_gridsquare = grid;
        }
        if let Some(e) = dxcc::lookup(&q.call) {
            q.extra.entry("DXCC".into()).or_insert_with(|| e.dxcc.to_string());
            q.extra.entry("COUNTRY".into()).or_insert_with(|| e.name.clone());
            q.extra.entry("CONT".into()).or_insert_with(|| e.continent.clone());
            if !e.cq.is_empty() {
                q.extra.entry("CQZ".into()).or_insert_with(|| e.cq.clone());
            }
        }
        q.uuid.clear();
        let dev = self.device_id();
        match self.db.save_local(&mut q, &dev) {
            Ok(_) => {
                self.toast(format!("{source} : QSO avec {} noté ({} {})", q.call, q.band, q.mode));
                self.local_changed();
                self.autospot_qso(&q);
            }
            Err(e) => self.toast(format!("{source} : erreur {e}")),
        }
    }

    fn wsjtx_poll(&mut self) {
        let (list, prog) = {
            let mut g = self.wsjtx.lock().unwrap();
            let prog = g.status.as_ref().map(|s| s.0.program.clone()).unwrap_or_else(|| "WSJT-X".into());
            (std::mem::take(&mut g.logged), prog)
        };
        for q in list {
            self.log_external(q, &prog);
        }
        let list = std::mem::take(&mut self.logrx.lock().unwrap().logged);
        for (mut q, src) in list {
            // logiciel sans commande du poste (VarAC sans CAT) : fréquence lue par OndeLog
            if q.freq <= 0.0 {
                if let Some(f) = self.shared.status.lock().unwrap().rig.as_ref().map(|r| r.freq) {
                    q.freq = f;
                    q.band = bands::band_for(f).unwrap_or("").to_string();
                }
            }
            self.log_external(q, &src);
        }
    }

    fn update_many(&mut self, f: impl Fn(&mut Qso)) -> usize {
        let dev = self.device_id();
        let mut list = self.targets();
        let n = list.len();
        let _ = self.db.conn.execute_batch("BEGIN");
        for q in list.iter_mut() {
            f(q);
            let _ = self.db.save_local(q, &dev);
        }
        let _ = self.db.conn.execute_batch("COMMIT");
        self.local_changed();
        n
    }

    fn import_adif(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter("ADIF", &["adi", "adif", "ADI"])
            .pick_file()
        else {
            return;
        };
        let text = match std::fs::read(&path) {
            Ok(b) => String::from_utf8_lossy(&b).to_string(),
            Err(e) => return self.toast(format!("Lecture impossible : {e}")),
        };
        let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        self.import_start(&text, &name);
    }

    /// Analyse un fichier ADIF : import direct s'il n'y a aucun doublon possible, sinon fenêtre de confirmation
    fn import_start(&mut self, text: &str, name: &str) {
        let dev = self.device_id();
        let plan = import_ui::analyse(&self.qsos, &dev, text, name);
        if plan.fresh.is_empty() && plan.dups.is_empty() {
            return self.toast(format!("{name} : aucun QSO lisible"));
        }
        if plan.dups.is_empty() {
            self.import_apply(&plan);
        } else {
            self.import_plan = Some(plan);
        }
    }

    fn export_adif(&mut self, list: Vec<Qso>, default_name: &str) {
        if list.is_empty() {
            return self.toast("Aucun QSO à exporter");
        }
        let Some(path) = rfd::FileDialog::new()
            .add_filter("ADIF", &["adi"])
            .set_file_name(default_name)
            .save_file()
        else {
            return;
        };
        match std::fs::write(&path, adif::export(&list)) {
            Ok(_) => self.toast(format!(
                "{} QSO exportés vers {}",
                list.len(),
                path.display()
            )),
            Err(e) => self.toast(format!("Erreur d'export : {e}")),
        }
    }

    /// Export pour les services de QSL : un fichier par indicatif utilisé, car chacun va dans un compte différent
    fn export_adif_by_call(&mut self, list: Vec<Qso>, default_name: &str) {
        let groups = qslnet::by_station(&list);
        if groups.len() < 2 {
            return self.export_adif(list, default_name);
        }
        let Some(path) = rfd::FileDialog::new().add_filter("ADIF", &["adi"]).set_file_name(default_name).save_file() else {
            return;
        };
        let mut names = vec![];
        for (call, l) in &groups {
            let p = qslnet::file_for_call(&path, call);
            if let Err(e) = std::fs::write(&p, adif::export(l)) {
                return self.toast(format!("Erreur d'export : {e}"));
            }
            names.push(p.file_name().unwrap_or_default().to_string_lossy().to_string());
        }
        self.toast(format!("Un fichier par indicatif : {}", names.join(", ")));
    }

    // ----------------------------------------------------------------------------- panneaux

    fn menu(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("menu").show(ctx, |ui| {
            egui::menu::bar(ui, |ui| {
                ui.label(RichText::new(crate::i18n::tr("OndeLog")).strong().color(theme::CYAN()));
                ui.add_space(6.0);
                ui.menu_button(crate::i18n::tr("Fichier"), |ui| {
                    if ui.button(crate::i18n::tr("Exporter la sélection / la vue (ADIF)…")).clicked() {
                        ui.close_menu();
                        let t = self.targets();
                        self.export_adif(t, "ondelog-selection.adi");
                    }
                    if ui.button(crate::i18n::tr("Exporter tout le carnet (ADIF)…")).clicked() {
                        ui.close_menu();
                        self.export_adif(self.qsos.clone(), "ondelog.adi");
                    }
                    if ui.button(crate::i18n::tr("Importer un fichier ADIF…")).clicked() {
                        ui.close_menu();
                        self.import_adif();
                    }
                    if ui.button(crate::i18n::tr("Ouvrir le dossier des données")).clicked() {
                        ui.close_menu();
                        let dir = settings::data_dir();
                        let _ = if cfg!(windows) {
                            std::process::Command::new("explorer").arg(dir).spawn()
                        } else {
                            std::process::Command::new("xdg-open").arg(dir).spawn()
                        };
                    }
                    if ui.button(crate::i18n::tr("🔎 Rechercher et corriger en lot…")).clicked() {
                        ui.close_menu();
                        self.batch.open = true;
                        self.batch.use_view = false;
                        self.batch.use_sel = !self.selected.is_empty();
                    }
                    if ui.button(crate::i18n::tr("💾 Sauvegarde sur clé USB…")).clicked() {
                        ui.close_menu();
                        self.usb.open = true;
                    }
                    ui.separator();
                    if ui.button(crate::i18n::tr("Quitter")).clicked() {
                        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                });
                ui.menu_button(crate::i18n::tr("Station"), |ui| {
                    if ui.button(crate::i18n::tr("📊 Bilan annuel (PDF)…")).clicked() {
                        ui.close_menu();
                        self.bilan.open = true;
                    }
                    if ui.button(crate::i18n::tr("🔧 Carnet du matériel (postes, antennes)…")).clicked() {
                        ui.close_menu();
                        self.gear_ui.open = true;
                    }
                    if ui.button(crate::i18n::tr("📍 GPS et références proches…")).clicked() {
                        ui.close_menu();
                        self.gps_open();
                    }
                    if ui.button(crate::i18n::tr("Profils de station…")).clicked() {
                        ui.close_menu();
                        let idx = self.profiles.iter().position(|p| Some(p) == self.active_profile());
                        let p = idx.map(|i| self.profiles[i].clone()).unwrap_or_default();
                        self.profiles_win = Some((idx, p));
                    }
                    if ui.button(crate::i18n::tr("Statistiques…")).clicked() {
                        ui.close_menu();
                        self.stats_win = true;
                    }
                    if ui.button(crate::i18n::tr("🏆 Suivi des diplômes (DXCC, WAS, IOTA, DDFM)…")).clicked() {
                        ui.close_menu();
                        self.awards.open = true;
                    }
                });
                self.op_menu(ui);
                ui.menu_button(crate::i18n::tr("QSL"), |ui| {
                    let n = if self.selected.is_empty() { self.view.len() } else { self.selected.len() };
                    ui.label(RichText::new(crate::i18n::tr(format!(
                        "S'applique à : {} ({n} QSO)",
                        if self.selected.is_empty() { "la vue filtrée" } else { "la sélection" }
                    ))).weak());
                    ui.separator();
                    let def = qsl::Template::default_name();
                    if ui
                        .add_enabled(n > 0, egui::Button::new(crate::i18n::tr(match &def {
                            Some(d) => format!("Cartes QSL avec le modèle par défaut « {d} » (PDF)…"),
                            None => "Cartes QSL avec le modèle par défaut (PDF)…".to_string(),
                        })))
                        .on_hover_text(crate::i18n::tr("PDF à imprimer tout de suite, sans ouvrir l'éditeur. La carte par défaut se choisit dans l'éditeur (★ Par défaut)."))
                        .clicked()
                    {
                        ui.close_menu();
                        self.quick_qsl();
                    }
                    if ui.button(RichText::new(crate::i18n::tr("Créer des cartes QSL personnalisées…")).strong()).clicked() {
                        ui.close_menu();
                        self.qsl_win = Some(qsl::Designer::new(self.targets()));
                    }
                    self.qslnet_menu(ui);
                    if ui.button(crate::i18n::tr("Exporter pour LoTW / eQSL / Club Log (ADIF)…")).on_hover_text(
                        crate::i18n::tr("Exporte la sélection ou la vue. Signez ensuite le fichier avec TQSL pour LoTW, ou téléversez-le sur eQSL / Club Log, puis marquez les QSO comme envoyés.")
                    ).clicked() {
                        ui.close_menu();
                        let t = self.targets();
                        self.export_adif_by_call(t, "ondelog-qsl.adi");
                    }
                    if ui.button(crate::i18n::tr("Marquer Club Log : envoyé aujourd'hui")).clicked() {
                        ui.close_menu();
                        let n = self.update_many(|q| {
                            set_ex(q, "CLUBLOG_QSO_UPLOAD_STATUS", "Y");
                            set_ex(q, "CLUBLOG_QSO_UPLOAD_DATE", &today());
                        });
                        self.toast(format!("{n} QSO marqués envoyés à Club Log"));
                    }
                    for (label, sf, sd, rf, rd) in QSL_KINDS {
                        if ui.button(crate::i18n::tr(format!("Marquer {label} : envoyée aujourd'hui"))).clicked() {
                            ui.close_menu();
                            let n = self.update_many(|q| {
                                set_ex(q, sf, "Y");
                                set_ex(q, sd, &today());
                            });
                            self.toast(format!("{n} QSO marqués {label} envoyée"));
                        }
                        if ui.button(crate::i18n::tr(format!("Marquer {label} : reçue aujourd'hui"))).clicked() {
                            ui.close_menu();
                            let n = self.update_many(|q| {
                                set_ex(q, rf, "Y");
                                set_ex(q, rd, &today());
                            });
                            self.toast(format!("{n} QSO marqués {label} reçue"));
                        }
                    }
                    if ui.button(crate::i18n::tr("Marquer QSL papier : demandée (à envoyer)")).clicked() {
                        ui.close_menu();
                        let n = self.update_many(|q| set_ex(q, "QSL_SENT", "R"));
                        self.toast(format!("{n} QSO à envoyer en QSL papier"));
                    }
                });
                ui.menu_button(crate::i18n::tr("Réseau"), |ui| {
                    if ui.button(crate::i18n::tr("🌐 Accès à distance…")).clicked() {
                        ui.close_menu();
                        self.remote_ui.open = true;
                    }
                    if ui.button(crate::i18n::tr("📤 File d'envoi (hors ligne)…")).clicked() {
                        ui.close_menu();
                        self.outbox.open = true;
                    }
                    if ui.button(crate::i18n::tr("Sauvegarder sur Nextcloud maintenant")).clicked() {
                        ui.close_menu();
                        self.shared.backup_now.store(true, Ordering::SeqCst);
                        self.toast("Sauvegarde Nextcloud demandée");
                    }
                    if ui.button(crate::i18n::tr("Synchroniser maintenant")).on_hover_text(crate::i18n::tr("Sauvegarde le carnet, puis met à jour tous les PC allumés en même temps")).clicked() {
                        ui.close_menu();
                        self.shared.sync_now.store(true, Ordering::SeqCst);
                        self.toast("Sauvegarde du carnet et synchronisation de tous les PC…");
                    }
                });
                ui.menu_button(crate::i18n::tr("Trafic"), |ui| {
                    if ui.button(crate::i18n::tr("📢 Alertes DX (entité ou île qui manque)…")).clicked() {
                        ui.close_menu();
                        self.dxal.win = true;
                    }
                    if ui.button(crate::i18n::tr("📡 APRS (position et messages)…")).clicked() {
                        ui.close_menu();
                        self.aprs_ui.open = true;
                    }
                    if ui.button(crate::i18n::tr("🎤 Audio d'émission (micro, processeur, VOX)…")).clicked() {
                        ui.close_menu();
                        self.txa.open = true;
                    }
                    if ui.button(crate::i18n::tr("📻 CW au clavier et décodeur…")).clicked() {
                        ui.close_menu();
                        self.cw_win = true;
                        self.cw_ports = serialport::available_ports().map(|v| v.into_iter().map(|p| p.port_name).collect()).unwrap_or_default();
                    }
                    if ui.button(crate::i18n::tr("🔴 Enregistrement audio des QSO…")).clicked() {
                        ui.close_menu();
                        self.qrec_win = true;
                    }
                    if ui.button(crate::i18n::tr("🔊 Messages vocaux…")).clicked() {
                        ui.close_menu();
                        self.voice.open = true;
                        self.voice.outs = txaudio::output_devices();
                        self.voice.ins = audio::input_devices();
                    }
                    if ui.button(crate::i18n::tr("📶 Modes numériques (FT8, FT4)…")).clicked() {
                        ui.close_menu();
                        self.digi_open(dig_ui::DigTab::Ft8);
                    }
                    if ui.button(crate::i18n::tr("↻ Rotor d'antenne…")).clicked() {
                        ui.close_menu();
                        self.rotor_ui.open = true;
                    }
                    if ui.button(crate::i18n::tr("⌨ RTTY et PSK31…")).clicked() {
                        ui.close_menu();
                        self.digi_open(dig_ui::DigTab::Kbd);
                    }
                    if ui.button(crate::i18n::tr("🚀 Satellites (passages, Doppler)…")).clicked() {
                        ui.close_menu();
                        self.sat_ui.open = true;
                    }
                    if ui.button(crate::i18n::tr("📡 Spots POTA, WWFF, SOTA, WWBOTA et DX cluster…")).clicked() {
                        ui.close_menu();
                        self.spots_win = true;
                    }
                    if ui.button(crate::i18n::tr("🖼 SSTV (images)…")).clicked() {
                        ui.close_menu();
                        self.digi_open(dig_ui::DigTab::Sstv);
                    }
                    if ui.button(crate::i18n::tr("📡 VARA (liaison clavier)…")).clicked() {
                        ui.close_menu();
                        self.vara.open = true;
                    }
                    if ui.button(crate::i18n::tr("📶 WSPR (balise et carte des reports)…")).clicked() {
                        ui.close_menu();
                        self.wspr_ui.open = true;
                    }
                });
                ui.menu_button(crate::i18n::tr("Affichage"), |ui| {
                    if ui.button(crate::i18n::tr("🗺 Carte des QSO et ligne grise…")).clicked() {
                        ui.close_menu();
                        self.carte.open = true;
                    }
                    if ui.button(crate::i18n::tr("🖥 Carte grand écran (QSO et spots en direct)…")).clicked() {
                        ui.close_menu();
                        self.bigmap.open = true;
                    }
                    if ui.button(crate::i18n::tr("📡 Prévision de propagation vers un pays…")).clicked() {
                        ui.close_menu();
                        self.propag_open();
                    }
                    ui.separator();
                    self.view_menu(ui);
                    ui.separator();
                    let mut s = self.shared.settings();
                    let mut changed = ui.checkbox(&mut s.show_station_panel, crate::i18n::tr("Panneau station (fréquence, vu-mètres, waterfall)")).changed();
                    changed |= ui.add_enabled(s.show_station_panel, egui::Checkbox::new(&mut s.station_audio, crate::i18n::tr("Réglages audio du poste à la place du waterfall"))).changed();
                    if changed {
                        s.save();
                        *self.shared.settings.write().unwrap() = s;
                    }
                    ui.label(RichText::new(crate::i18n::tr("Zoom : Ctrl + / Ctrl − / Ctrl 0")).small().color(theme::MUTED()));
                });
                ui.menu_button(crate::i18n::tr("Paramètres"), |ui| {
                    if ui.button(crate::i18n::tr("💾 Mémoires du poste et scan…")).clicked() {
                        ui.close_menu();
                        self.mem.open = true;
                    }
                    if ui.button(crate::i18n::tr("⚙ Paramètres du logiciel…")).clicked() {
                        ui.close_menu();
                        self.settings_win = Some(self.shared.settings());
                    }
                    if ui.button(crate::i18n::tr("🔧 Réglages du poste (façade, menus, mémoires)…")).clicked() {
                        ui.close_menu();
                        self.rig.open = true;
                    }
                });
                let avail = self.upd.lock().unwrap().available();
                let title = if avail { RichText::new(crate::i18n::tr("Mise à jour ●")).strong().color(theme::AMBER()) } else { RichText::new(crate::i18n::tr("Mise à jour")) };
                ui.menu_button(title, |ui| {
                    if ui.button(crate::i18n::tr("Rechercher une mise à jour")).clicked() {
                        ui.close_menu();
                        self.upd_win = true;
                        updater::check(self.shared.clone(), self.upd.clone(), true);
                    }
                    if avail && ui.button(crate::i18n::tr("Installer la nouvelle version…")).clicked() {
                        ui.close_menu();
                        self.upd_win = true;
                    }
                    ui.hyperlink_to(crate::i18n::tr("Page des versions sur GitHub"), updater::PAGE);
                    if ui.button(crate::i18n::tr("Signer une version (auteur)…")).clicked() {
                        ui.close_menu();
                        self.sign.open = true;
                    }
                    ui.label(RichText::new(crate::i18n::tr(format!("Version installée : {}", updater::VERSION))).small().color(theme::MUTED()));
                });
                ui.menu_button(crate::i18n::tr("Aide"), |ui| {
                    if ui.button(crate::i18n::tr("Mode d'emploi (PDF)")).clicked() {
                        ui.close_menu();
                        let path = settings::data_dir().join(format!("OndeLog-mode-emploi-{}.pdf", updater::VERSION));
                        if !path.exists() {
                            let _ = std::fs::write(&path, include_bytes!("../assets/manuel.pdf"));
                        }
                        qsl::open_file(&path);
                    }
                    ui.separator();
                    if ui.button(crate::i18n::tr("À propos et licences…")).clicked() {
                        ui.close_menu();
                        self.about_win = true;
                    }
                    ui.hyperlink_to(crate::i18n::tr("Code source sur GitHub"), "https://github.com/F4JCF/ondelog");
                });

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if !self.shared.settings().show_station_panel {
                        ui.label(RichText::new(crate::i18n::tr(chrono::Utc::now().format("%d/%m/%Y  %H:%M:%S UTC").to_string())).monospace());
                        ui.separator();
                    }
                    let active = self.shared.settings().active_profile;
                    let label = self
                        .active_profile()
                        .map(|p| format!("{}  ({})", p.name, if p.station_callsign.is_empty() { "indicatif ?" } else { &p.station_callsign }))
                        .unwrap_or_else(|| "—".into());
                    let mut choice = active.clone();
                    egui::ComboBox::from_id_salt("profile")
                        .selected_text(RichText::new(crate::i18n::tr(label)).strong())
                        .width(240.0)
                        .show_ui(ui, |ui| {
                            for p in &self.profiles {
                                ui.selectable_value(&mut choice, p.name.clone(), crate::i18n::tr(format!("{} ({})", p.name, p.station_callsign)));
                            }
                        });
                    ui.label(crate::i18n::tr("Profil :"));
                    if choice != active {
                        self.set_active_profile(&choice);
                        self.form.q.tx_pwr = self.active_profile().map(|p| p.tx_pwr.clone()).unwrap_or_default();
                    }
                });
            });
        });
    }

    fn status_bar(&mut self, ctx: &egui::Context) {
        let st = self.shared.status.lock().unwrap();
        let peers: Vec<String> = st.peers.values().map(|p| p.name.clone()).collect();
        let sync_msg = st.sync_msg.clone();
        let backup_msg = st.backup_msg.clone();
        let at_home = st.at_home;
        let rig = st.rig.clone();
        let rig_msg = st.rig_msg.clone();
        drop(st);
        let cfg = self.shared.settings();
        egui::TopBottomPanel::bottom("status").show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(crate::i18n::tr(format!("{} QSO", self.qsos.len())));
                ui.separator();
                if let Some((t, _)) = vault::notice().filter(|n| n.1) {
                    ui.colored_label(theme::ORANGE(), crate::i18n::tr("⚠ Mots de passe")).on_hover_text(crate::i18n::tr(t));
                    ui.separator();
                }
                if self.bat.pc.is_some() || rig.is_some() {
                    self.battery_widgets(ui, false);
                    ui.separator();
                }
                if !cfg.sync_enabled {
                    ui.label(crate::i18n::tr("Synchro : désactivée"));
                } else if cfg.sync_key.is_empty() {
                    ui.colored_label(
                        theme::tint(Color32::from_rgb(220, 150, 0)),
                        crate::i18n::tr("Synchro : définir une clé (Paramètres)"),
                    );
                } else if peers.is_empty() {
                    let hint = if cfg!(target_os = "linux") {
                        format!("{sync_msg}\n\nUn autre PC voit celui-ci mais pas l'inverse ? Le pare-feu bloque l'arrivée :\nsudo ufw allow {}", cfg.sync_port)
                    } else {
                        format!("{sync_msg}\n\nVérifiez la même clé sur les deux PC, et que le pare-feu autorise OndeLog sur les réseaux privés.")
                    };
                    ui.label(crate::i18n::tr("Synchro : aucun autre PC détecté")).on_hover_text(crate::i18n::tr(hint));
                } else {
                    ui.colored_label(
                        theme::tint(Color32::from_rgb(60, 180, 75)),
                        crate::i18n::tr(format!("Synchro : {}", peers.join(", "))),
                    )
                    .on_hover_text(crate::i18n::tr(&sync_msg));
                }
                ui.separator();
                if cfg.nc_enabled {
                    let home = match at_home {
                        Some(true) => "domicile",
                        Some(false) => "hors domicile",
                        None => "…",
                    };
                    let last = self
                        .db
                        .meta_get("nc_last_time")
                        .unwrap_or_else(|| "jamais".into());
                    let cloud = self.shared.status.lock().unwrap().cloud_msg.clone();
                    let tip = if cfg.nc_sync && !cloud.is_empty() { format!("{}\n{}", crate::i18n::tr(&backup_msg), crate::i18n::tr(&cloud)) } else { crate::i18n::tr(&backup_msg) };
                    ui.label(crate::i18n::tr(format!("Nextcloud ({home}) : dernière sauvegarde {last}")))
                        .on_hover_text(tip);
                } else {
                    ui.label(crate::i18n::tr("Nextcloud : non configuré"));
                }
                if cfg.rig_backend != "none" {
                    ui.separator();
                    let drops: Vec<(chrono::DateTime<chrono::Local>, bool)> = self.shared.status.lock().unwrap().cat_drops.clone();
                    let recent: Vec<&(chrono::DateTime<chrono::Local>, bool)> = drops.iter().filter(|(d, _)| (chrono::Local::now() - *d).num_minutes() < 30).collect();
                    let drop_tip = if recent.is_empty() {
                        String::new()
                    } else {
                        let lst: Vec<String> = recent.iter().map(|(d, tx)| format!("{}{}", d.format("%H:%M:%S"), if *tx { " (en émission)" } else { "" })).collect();
                        format!(
                            "Coupures de la liaison CAT ces 30 dernières minutes : {}\nOndeLog se reconnecte tout seul.\nCoupure en émission = HF qui revient sur le câble USB : ferrites sur le câble USB (côté poste et côté PC), câble court, prise de terre commune, self de choc (balun 1:1) sur le coaxial, antenne plus loin de la station.",
                            lst.join(", ")
                        )
                    };
                    match rig {
                        Some(r) if !recent.is_empty() => ui
                            .colored_label(theme::ORANGE(), crate::i18n::tr(format!("Poste : {:.4} MHz {} · ⚠ {} coupure(s) CAT", r.freq, r.mode, recent.len())))
                            .on_hover_text(crate::i18n::tr(&drop_tip)),
                        Some(r) => ui.label(crate::i18n::tr(format!("Poste : {:.4} MHz {}", r.freq, r.mode))),
                        None if !recent.is_empty() => ui
                            .colored_label(theme::ORANGE(), crate::i18n::tr("Poste : reconnexion…"))
                            .on_hover_text(crate::i18n::tr(format!("{rig_msg}\n\n{drop_tip}"))),
                        None => ui
                            .colored_label(Color32::GRAY, crate::i18n::tr("Poste : —"))
                            .on_hover_text(crate::i18n::tr(&rig_msg)),
                    };
                    // première coupure en émission : un conseil, une seule fois par lancement
                    if drops.iter().any(|(_, tx)| *tx) && !self.cat_drop_told {
                        self.cat_drop_told = true;
                        self.toast("Liaison CAT coupée pendant l'émission : la HF revient sur le câble USB. OndeLog se reconnecte seul ; pour l'éviter : ferrites sur le câble USB, terre commune, self de choc sur le coaxial.");
                    }
                }
                if cfg.wsjtx_on {
                    ui.separator();
                    let g = self.wsjtx.lock().unwrap();
                    match g.status.as_ref().filter(|(_, at)| at.elapsed().as_secs() < 30) {
                        Some((x, _)) => {
                            let mut t = format!("{} : {:.3} MHz {}", x.program, x.dial_hz as f64 / 1e6, x.mode);
                            if !x.dx_call.is_empty() {
                                t += &format!(" · {}", x.dx_call);
                            }
                            let c = if x.transmitting { theme::RED() } else { theme::GREEN() };
                            ui.colored_label(c, crate::i18n::tr(t)).on_hover_text(crate::i18n::tr(&g.msg));
                        }
                        None => {
                            ui.colored_label(Color32::GRAY, crate::i18n::tr("WSJT-X : —")).on_hover_text(crate::i18n::tr(if g.msg.is_empty() { "en attente" } else { &g.msg }));
                        }
                    }
                }
                let fill = *self.fill.progress.lock().unwrap();
                if let Some((d, n)) = fill {
                    ui.separator();
                    ui.spinner();
                    ui.colored_label(theme::CYAN(), crate::i18n::tr(format!("Recherche d'indicatifs : {d}/{n}")));
                }
                if self.wspr_ui.running || self.wspr_ui.rx_on {
                    ui.separator();
                    let tx = self.wspr_ui.tx.lock().unwrap().is_some();
                    let t = RichText::new(crate::i18n::tr(if tx {
                        "WSPR : émission"
                    } else if self.wspr_ui.running {
                        "WSPR : balise en marche"
                    } else {
                        "WSPR : écoute"
                    }));
                    if ui.add(egui::Label::new(if tx { t.color(theme::RED()).strong() } else { t.color(theme::CYAN()) }).sense(egui::Sense::click())).on_hover_text(crate::i18n::tr("Ouvrir la fenêtre WSPR")).clicked() {
                        self.wspr_ui.open = true;
                    }
                }
                if let Some((t, warn)) = self.outbox_status() {
                    ui.separator();
                    let t = RichText::new(crate::i18n::tr(t));
                    if ui.add(egui::Label::new(if warn { t.color(theme::ORANGE()).strong() } else { t.color(theme::MUTED()) }).sense(egui::Sense::click())).on_hover_text(crate::i18n::tr("File d'envoi")).clicked() {
                        self.outbox.open = true;
                    }
                }
                if let Some((t, warn)) = self.usb_status() {
                    ui.separator();
                    let t = RichText::new(crate::i18n::tr(t));
                    if ui.add(egui::Label::new(if warn { t.color(theme::ORANGE()).strong() } else { t.color(theme::MUTED()) }).sense(egui::Sense::click())).on_hover_text(crate::i18n::tr("Sauvegarde sur clé USB")).clicked() {
                        self.usb.open = true;
                    }
                }
                if let Some((t, new)) = self.aprs_status() {
                    ui.separator();
                    let t = RichText::new(crate::i18n::tr(t));
                    if ui.add(egui::Label::new(if new { t.color(theme::ORANGE()).strong() } else { t.color(theme::CYAN()) }).sense(egui::Sense::click())).on_hover_text(crate::i18n::tr("Ouvrir la fenêtre APRS")).clicked() {
                        self.aprs_ui.open = true;
                    }
                }
                let busy = self.qslnet.running.lock().unwrap().clone();
                if let Some(b) = busy {
                    ui.separator();
                    ui.spinner();
                    ui.colored_label(theme::CYAN(), crate::i18n::tr(b));
                }
                if let Some((t, at)) = &self.toast {
                    if at.elapsed().as_secs() < 6 {
                        ui.separator();
                        ui.label(RichText::new(crate::i18n::tr(t)).strong());
                    }
                }
            });
        });
    }

    fn entry_panel(&mut self, ctx: &egui::Context) {
        // Suivi du poste (rigctld)
        let rig = self
            .shared
            .status
            .lock()
            .unwrap()
            .rig
            .as_ref()
            .map(|r| (r.freq, r.mode.clone()));
        let left_editing = self.was_editing && !self.form.editing;
        self.was_editing = self.form.editing;
        if rig != self.last_rig || left_editing {
            if let Some((f, m)) = &rig {
                if !self.form.editing {
                    if self.qo100 {
                        // sans transverter connu, la fréquence du poste ne dit rien : on garde celle tapée à la main
                        if let Some(up) = qo100::from_rig(*f, self.shared.settings().qo100_lo) {
                            self.form.freq = format!("{up:.4}");
                        }
                    } else {
                        self.form.freq = format!("{f:.4}");
                        self.form.q.band = bands::band_for(*f).unwrap_or("").to_string();
                    }
                    let digital = matches!(
                        self.form.q.mode.as_str(),
                        "FT8"
                            | "FT4"
                            | "RTTY"
                            | "PSK"
                            | "JS8"
                            | "JT65"
                            | "MFSK"
                            | "OLIVIA"
                            | "SSTV"
                    ) || self.form.q.mode.starts_with("VARA");
                    if !(digital && m.starts_with("PKT")) {
                        let nm = bands::hamlib_mode(m).to_string();
                        if nm != self.form.q.mode {
                            self.form.q.rst_sent = bands::default_rst(&nm).into();
                            self.form.q.rst_rcvd = bands::default_rst(&nm).into();
                            self.form.q.mode = nm;
                        }
                    }
                }
            }
            self.last_rig = rig;
        }

        if self.qo100 && !self.form.editing {
            self.form.q.band = "13cm".into();
        }

        // Recherche automatique de l'indicatif (QRZ.com / HamQTH / QRZCQ) après une courte pause de frappe
        let cur_call = quick::first_word(&self.form.q.call);
        if cur_call != self.last_call {
            self.last_call = cur_call.clone();
            self.call_changed_at = Instant::now();
            // l'indicatif a changé : on efface ce que la recherche précédente avait rempli
            if !self.form.editing {
                let q = &mut self.form.q;
                for (field, auto) in [&mut q.name, &mut q.qth, &mut q.gridsquare]
                    .into_iter()
                    .zip(self.auto_fill.iter_mut())
                {
                    if !auto.is_empty() && *field == *auto {
                        field.clear();
                    }
                    auto.clear();
                }
                for (k, auto) in ["STATE", "IOTA"].into_iter().zip(self.auto_extra.iter_mut()) {
                    if !auto.is_empty() && ex(q, k) == auto.as_str() {
                        q.extra.remove(k);
                    }
                    auto.clear();
                }
                self.lookup_applied.clear();
            }
        }
        let cfg = self.shared.settings();
        let lookup_ok = cfg.lookup_enabled && !self.form.editing && cur_call.len() >= 3;
        if lookup_ok && !self.lookup_requested.contains(&cur_call) {
            if self.call_changed_at.elapsed().as_millis() > 450 {
                self.lookup_requested.insert(cur_call.clone());
                self.lookup.request(&cur_call);
            } else {
                ctx.request_repaint_after(std::time::Duration::from_millis(480));
            }
        }
        let lookup_res = if lookup_ok {
            self.lookup.get(&cur_call)
        } else {
            None
        };
        if let Some(Ok(info)) = &lookup_res {
            if self.lookup_applied != cur_call {
                self.lookup_applied = cur_call.clone();
                let q = &mut self.form.q;
                let vals = [info.full_name(), info.qth.clone(), info.grid.clone()];
                for ((field, auto), v) in [&mut q.name, &mut q.qth, &mut q.gridsquare]
                    .into_iter()
                    .zip(self.auto_fill.iter_mut())
                    .zip(vals)
                {
                    // on remplace un champ vide ou rempli par une recherche précédente, jamais une saisie manuelle
                    if field.is_empty() || *field == *auto {
                        *field = v.clone();
                        *auto = v;
                    }
                }
                // État (USA) ou département (France), île IOTA : pour le suivi des diplômes
                let sub = awards::qso_dxcc(q)
                    .and_then(|d| awards::subdivision(d, &info.state, &info.zip))
                    .unwrap_or_default();
                let iota = awards::norm_iota(&info.iota).unwrap_or_default();
                for ((k, auto), v) in ["STATE", "IOTA"].into_iter().zip(self.auto_extra.iter_mut()).zip([sub, iota]) {
                    let cur = ex(q, k).to_string();
                    if !v.is_empty() && (cur.is_empty() || cur == *auto) {
                        set_ex(q, k, &v);
                        *auto = v;
                    }
                }
            }
        }
        // photo de la station
        let photo_for = match &lookup_res {
            Some(Ok(i)) if cfg.lookup_photo => i.photo.clone().map(|p| (cur_call.clone(), p)),
            _ => None,
        };
        match photo_for {
            Some((c, bytes)) => {
                if self.photo_tex.as_ref().map(|t| t.0 != c).unwrap_or(true) {
                    self.photo_tex = image::load_from_memory(&bytes).ok().map(|img| {
                        let img = img.thumbnail(600, 600).to_rgba8();
                        let ci = egui::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw());
                        (c.clone(), ctx.load_texture(format!("photo-{c}"), ci, egui::TextureOptions::LINEAR))
                    });
                }
            }
            None => self.photo_tex = None,
        }
        // station en activation d'après les spots : on remplit la ligne Activation
        if !self.form.editing {
            let (ac, ap, ar, _) = self.p2p_auto.clone();
            if !ac.is_empty() && ac != cur_call {
                if self.form.p2p_prog == ap && self.form.p2p_ref == ar {
                    self.form.p2p_prog.clear();
                    self.form.p2p_ref.clear();
                }
                self.p2p_auto = Default::default();
            }
            if cur_call.len() >= 3 && self.call_changed_at.elapsed().as_millis() > 450 {
                let old = self.spots.age().map(|a| a.as_secs() > 180).unwrap_or(true);
                if old && self.spot_req.map(|t| t.elapsed().as_secs() > 180).unwrap_or(true) {
                    self.spot_req = Some(Instant::now());
                    self.spots.refresh.store(true, std::sync::atomic::Ordering::SeqCst);
                }
                if self.p2p_auto.0 != cur_call && self.form.p2p_ref.trim().is_empty() {
                    if let Some((p, r, t)) = self.spots.activation_of(&cur_call) {
                        self.form.p2p_prog = p.clone();
                        self.form.p2p_ref = r.clone();
                        self.p2p_auto = (cur_call.clone(), p, r, t);
                    }
                }
            }
        }
        let spot_note = (self.p2p_auto.0 == cur_call && !cur_call.is_empty())
            .then(|| format!("En activation d'après les spots {} ({} UTC)", self.p2p_auto.1, self.p2p_auto.3));
        let pending =
            lookup_ok && lookup_res.is_none() && self.lookup_requested.contains(&cur_call);
        let flags = (self.flags.id(), self.flags.size_vec2());

        // concours : échange automatique, doublon, opérateur de ce PC
        let cont = self.form_contest().cloned();
        let mut dupe_of: Option<String> = None;
        if let Some(o) = &cont {
            if !self.form.editing && self.form.stx_auto {
                self.form.stx = self.auto_stx(o);
            }
            let except = if self.form.editing { self.form.q.uuid.clone() } else { String::new() };
            dupe_of = contest::dupe(&self.qsos, &o.uuid, &quick::first_word(&self.form.q.call), &self.form.q.band, &self.form.q.mode, &except)
                .map(|q| format!("{} UTC, {} {}", q.start.get(11..16).unwrap_or(""), q.band, q.mode));
        }
        let (mut c_op, mut c_tx) = {
            let st = self.shared.settings();
            (st.contest_op, st.contest_tx)
        };
        let (c_op0, c_tx0) = (c_op.clone(), c_tx.clone());

        if cfg.terrain {
            self.terrain_panel(ctx, &lookup_res, lookup_ok && lookup_res.is_none(), &dupe_of);
            return;
        }
        let rig_on = self.last_rig.is_some();
        let mut qsy_to: Option<f64> = None;
        let mut open_gear = false;
        let (qo_home, mut qo_on, mut qo_lo) = (self.carte_home(), self.qo100, cfg.qo100_lo);
        let qo_was = qo_on;
        egui::SidePanel::left("entry").resizable(true).default_width(430.0).min_width(320.0).frame(egui::Frame::new().fill(theme::BG()).inner_margin(egui::Margin { left: 8, right: 4, top: 0, bottom: 8 })).show(ctx, |ui| {
            let title = if self.form.editing { "Modifier le QSO" } else { "Opération / Nouveau QSO" };
            theme::titled(ui, title, None, |ui| {
            egui::Frame::new()
                .stroke(egui::Stroke::new(1.0_f32, theme::BORDER()))
                .corner_radius(6)
                .inner_margin(egui::Margin::same(8))
                .show(ui, |ui| {
                    ui.label(RichText::new(crate::i18n::tr("Indicatif / saisie du QSO").to_uppercase()).strong().size(13.0).color(theme::TEXT()));
                    egui::ScrollArea::vertical().show(ui, |ui| {
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    if let Some(d) = self.qrec.current() {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(RichText::new(format!("🔴 REC {}:{:02}", d.as_secs() / 60, d.as_secs() % 60)).small().strong().color(theme::RED()))
                                .on_hover_text(crate::i18n::tr("Enregistrement audio du QSO en cours (Trafic › Enregistrement audio des QSO)"));
                        });
                        ui.ctx().request_repaint_after(std::time::Duration::from_millis(500));
                    }
                });
                ui.add_space(4.0);
                let f = &mut self.form;
                let by_qo100 = if f.editing { qo100::is(&f.q) } else { qo_on };
                let mut save = false;

                if f.editing {
                    // profil du QSO : appliqué à la fiche, enregistré avec les autres modifications
                    ui.horizontal(|ui| {
                        ui.label(crate::i18n::tr("Profil"));
                        let cur = ex(&f.q, "APP_ONDELOG_PROFILE").to_string();
                        let mut pick = cur.clone();
                        egui::ComboBox::from_id_salt("edit_profile")
                            .selected_text(if cur.is_empty() { "—".to_string() } else { cur.clone() })
                            .width(220.0)
                            .show_ui(ui, |ui| {
                                for p in &self.profiles {
                                    ui.selectable_value(&mut pick, p.name.clone(), format!("{} ({})", p.name, p.station_callsign));
                                }
                            })
                            .response
                            .on_hover_text(crate::i18n::tr("Change l'indicatif, le locator, le poste, l'antenne… de ce QSO pour ceux du profil choisi. Les références de l'activation sont gardées."));
                        if pick != cur {
                            let old = self.profiles.iter().find(|p| p.name == cur);
                            if let Some(p) = self.profiles.iter().find(|p| p.name == pick) {
                                p.reassign(old, &mut f.q);
                            }
                        }
                    });
                    ui.label(RichText::new(format!("{}  ·  {}", f.q.station_callsign, f.q.my_gridsquare)).small().color(theme::MUTED()));
                }
                let call = ui.add(
                    egui::TextEdit::singleline(&mut f.q.call)
                        .hint_text(crate::i18n::tr("Indicatif"))
                        .font(egui::TextStyle::Heading)
                        .desired_width(f32::INFINITY),
                );
                if f.focus_call {
                    call.request_focus();
                    f.focus_call = false;
                }
                if call.changed() {
                    f.q.call = quick::upper_call(&f.q.call);
                }
                if call.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                    save = true;
                }
                call.on_hover_text(crate::i18n::tr(QUICK_HELP));
                if quick::is_line(&f.q.call) {
                    ui.label(RichText::new(crate::i18n::tr(format!("Entrée notera : {}", quick::summary(&quick::parse(&f.q.call))))).small().color(theme::CYAN()));
                }
                if let Some(d) = &dupe_of {
                    ui.label(RichText::new(crate::i18n::tr(format!("DOUBLON : déjà contacté dans ce concours ({d})"))).strong().color(theme::RED()));
                }
                // Pays + drapeau + résultat de la recherche
                if let Some(e) = dxcc::lookup(&quick::first_word(&f.q.call)) {
                    ui.horizontal(|ui| {
                        draw_flag(ui, flags, e.flag, 20.0);
                        ui.label(RichText::new(crate::i18n::tr(&e.name)).strong());
                        ui.label(RichText::new(crate::i18n::tr(format!("{}  ·  CQ {}  ·  DXCC {}", e.continent, e.cq, e.dxcc))).small().color(theme::MUTED()));
                    });
                }
                match &lookup_res {
                    Some(Ok(i)) => {
                        theme::card().inner_margin(egui::Margin::same(8)).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.label(RichText::new(crate::i18n::tr(i.full_name())).strong().size(15.0));
                            let place = [i.qth.as_str(), i.grid.as_str(), i.country.as_str()].iter().filter(|x| !x.is_empty()).cloned().collect::<Vec<_>>().join("  ·  ");
                            if !place.is_empty() {
                                ui.label(RichText::new(crate::i18n::tr(place)).color(theme::MUTED()));
                            }
                            ui.label(RichText::new(crate::i18n::tr(format!("source : {}", i.source))).small().color(theme::MUTED()));
                        });
                    }
                    Some(Err(e)) if e.starts_with("aucun service") => {
                        ui.label(RichText::new(crate::i18n::tr("Recherche du nom : aucun identifiant QRZ.com, HamQTH ou QRZCQ sur ce PC (Paramètres › Recherche ; chaque PC a ses propres réglages)")).small().color(theme::ORANGE()));
                    }
                    Some(Err(e)) => {
                        ui.label(RichText::new(crate::i18n::tr(format!("Recherche : {e}"))).small().color(theme::MUTED()));
                    }
                    _ if pending => {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(RichText::new(crate::i18n::tr("Recherche de l'indicatif…")).small().color(theme::MUTED()));
                        });
                    }
                    _ if !cfg.lookup_enabled && !f.editing && quick::first_word(&f.q.call).len() >= 3 => {
                        ui.label(RichText::new(crate::i18n::tr("Recherche du nom désactivée sur ce PC (Paramètres › Recherche, première case)")).small().color(theme::ORANGE()));
                    }
                    _ => {}
                }

                egui::Grid::new("form").num_columns(2).spacing([8.0, 6.0]).show(ui, |ui| {
                    let mut enter = |r: egui::Response, ui: &mut egui::Ui| {
                        if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                            save = true;
                        }
                    };
                    ui.label(crate::i18n::tr("Date / heure UTC"));
                    ui.horizontal(|ui| {
                        if f.auto_time && !f.editing {
                            let now = chrono::Utc::now();
                            f.date = now.format("%Y-%m-%d").to_string();
                            f.time = now.format("%H:%M:%S").to_string();
                        }
                        let r1 = ui.add_enabled(!f.auto_time || f.editing, egui::TextEdit::singleline(&mut f.date).desired_width(90.0));
                        let r2 = ui.add_enabled(!f.auto_time || f.editing, egui::TextEdit::singleline(&mut f.time).desired_width(70.0));
                        enter(r1, ui);
                        enter(r2, ui);
                        if !f.editing {
                            ui.checkbox(&mut f.auto_time, crate::i18n::tr("auto"));
                        }
                    });
                    ui.end_row();

                    ui.label(crate::i18n::tr("Fréquence (MHz)"));
                    ui.horizontal(|ui| {
                        let r = ui.add(egui::TextEdit::singleline(&mut f.freq).desired_width(90.0));
                        if r.changed() {
                            if let Ok(v) = f.freq.replace(',', ".").parse::<f64>() {
                                if let Some(b) = bands::band_for(v) {
                                    f.q.band = b.to_string();
                                }
                            }
                        }
                        enter(r, ui);
                        if rig_on && (!by_qo100 || qo_lo != 0.0) && ui.small_button(crate::i18n::tr("QSY")).on_hover_text(crate::i18n::tr("Placer le poste sur cette fréquence")).clicked() {
                            if let Some(v) = parse_freq_input(&f.freq) {
                                qsy_to = if by_qo100 { qo100::uplink(v).and_then(|up| qo100::to_rig(up, qo_lo)) } else { Some(v) };
                            }
                        }
                        egui::ComboBox::from_id_salt("band")
                            .selected_text(crate::i18n::tr(if f.q.band.is_empty() { "bande" } else { &f.q.band }))
                            .width(70.0)
                            .show_ui(ui, |ui| {
                                for (b, _, _) in bands::BANDS {
                                    ui.selectable_value(&mut f.q.band, b.to_string(), crate::i18n::tr(*b));
                                }
                            });
                        if let Some(v) = parse_freq_input(&f.freq) {
                            if v > 0.0 && !by_qo100 && bandplan::band_at((v * 1e6).round() as u64).is_none() {
                                ui.label(RichText::new(crate::i18n::tr("⚠ hors bande")).color(theme::RED()))
                                    .on_hover_text(crate::i18n::tr(format!("Fréquence hors des bandes amateurs de la Région {} (plan IARU)", bandplan::region())));
                            }
                        }
                    });
                    ui.end_row();

                    ui.label(crate::i18n::tr("Mode"));
                    let before = f.q.mode.clone();
                    egui::ComboBox::from_id_salt("mode").selected_text(crate::i18n::tr(&f.q.mode)).width(110.0).show_ui(ui, |ui| {
                        for m in bands::MODES {
                            ui.selectable_value(&mut f.q.mode, m.to_string(), crate::i18n::tr(*m));
                        }
                    });
                    if before != f.q.mode && !f.editing {
                        f.q.rst_sent = bands::default_rst(&f.q.mode).into();
                        f.q.rst_rcvd = bands::default_rst(&f.q.mode).into();
                    }
                    ui.end_row();

                    qo100::form_row(ui, f, &mut qo_on, &mut qo_lo, qo_home);

                    ui.label(crate::i18n::tr("RST envoyé / reçu"));
                    ui.horizontal(|ui| {
                        let a = ui.add(egui::TextEdit::singleline(&mut f.q.rst_sent).desired_width(50.0));
                        enter(a, ui);
                        let b = ui.add(egui::TextEdit::singleline(&mut f.q.rst_rcvd).desired_width(50.0));
                        enter(b, ui);
                    });
                    ui.end_row();

                    if let Some(o) = &cont {
                        ui.label(RichText::new(crate::i18n::tr("Échange envoyé / reçu")).strong());
                        ui.horizontal(|ui| {
                            let a = ui.add(egui::TextEdit::singleline(&mut f.stx).desired_width(90.0))
                                .on_hover_text(crate::i18n::tr("Rempli tout seul : numéro de série suivant (partagé entre les PC du concours) et partie fixe"));
                            if a.changed() {
                                f.stx_auto = false;
                            }
                            enter(a, ui);
                            let b = ui.add(egui::TextEdit::singleline(&mut f.srx).hint_text(crate::i18n::tr("reçu")).desired_width(110.0));
                            enter(b, ui);
                            if !f.stx_auto && !f.editing && ui.small_button(crate::i18n::tr("auto")).on_hover_text(crate::i18n::tr("Revenir au numéro automatique")).clicked() {
                                f.stx_auto = true;
                            }
                        });
                        ui.end_row();
                        if !f.editing {
                            ui.label(crate::i18n::tr("Opérateur au micro"));
                            ui.horizontal(|ui| {
                                ui.add(egui::TextEdit::singleline(&mut c_op).hint_text(crate::i18n::tr(if o.operator.is_empty() { "indicatif" } else { &o.operator })).desired_width(90.0))
                                    .on_hover_text(crate::i18n::tr("Propre à ce PC : chaque poste du multi-opérateur indique qui opère"));
                                if o.contest.cat_transmitter == "TWO" || o.contest.cat_operator == "MULTI-OP" {
                                    ui.label(crate::i18n::tr("Émetteur n°"));
                                    ui.add(egui::TextEdit::singleline(&mut c_tx).desired_width(30.0));
                                }
                            });
                            ui.end_row();
                        }
                    }

                    for (label, val) in [
                        ("Nom", &mut f.q.name),
                        ("QTH", &mut f.q.qth),
                        ("Locator", &mut f.q.gridsquare),
                    ] {
                        ui.label(crate::i18n::tr(label));
                        let r = ui.add(egui::TextEdit::singleline(val).desired_width(f32::INFINITY));
                        enter(r, ui);
                        ui.end_row();
                    }
                    ui.label(crate::i18n::tr("État / dépt."));
                    ui.horizontal(|ui| {
                        let mut st = ex(&f.q, "STATE").to_string();
                        let r = ui.add(egui::TextEdit::singleline(&mut st).desired_width(46.0))
                            .on_hover_text(crate::i18n::tr("État des USA (MA, CA…) ou département français (06, 2A, 974…) : suivi WAS et DDFM"));
                        if r.changed() {
                            set_ex(&mut f.q, "STATE", &st.trim().to_uppercase());
                        }
                        enter(r, ui);
                        ui.label(crate::i18n::tr("IOTA"));
                        let mut io = ex(&f.q, "IOTA").to_string();
                        let r = ui.add(egui::TextEdit::singleline(&mut io).desired_width(70.0));
                        if r.changed() {
                            set_ex(&mut f.q, "IOTA", &io.trim().to_uppercase());
                        }
                        enter(r, ui);
                    });
                    ui.end_row();
                    ops_ui::p2p_row(ui, &mut f.p2p_prog, &mut f.p2p_ref, self.refdb.as_ref());
                    if let Some(n) = &spot_note {
                        ui.label("");
                        ui.label(RichText::new(crate::i18n::tr(n)).small().color(theme::ORANGE()));
                        ui.end_row();
                    }
                    for (label, val) in [
                        ("Puissance (W)", &mut f.q.tx_pwr),
                        ("Commentaire", &mut f.q.comment),
                    ] {
                        ui.label(crate::i18n::tr(label));
                        let r = ui.add(egui::TextEdit::singleline(val).desired_width(f32::INFINITY));
                        enter(r, ui);
                        ui.end_row();
                    }
                    if gear_ui::gear_form_row(ui, &self.shared, &self.gear_list, f.editing, &f.q) {
                        open_gear = true;
                    }
                });

                if f.editing {
                    qslview::badges(ui, &f.q);
                }
                egui::CollapsingHeader::new(crate::i18n::tr("QSL")).default_open(false).show(ui, |ui| {
                    egui::Grid::new("qsl").num_columns(5).spacing([6.0, 4.0]).show(ui, |ui| {
                        ui.label("");
                        ui.label(RichText::new(crate::i18n::tr("Envoyée")).strong());
                        ui.label(RichText::new(crate::i18n::tr("le")).strong());
                        ui.label(RichText::new(crate::i18n::tr("Reçue")).strong());
                        ui.label(RichText::new(crate::i18n::tr("le")).strong());
                        ui.end_row();
                        for (label, sf, sd, rf, rd) in QSL_KINDS {
                            ui.label(crate::i18n::tr(*label));
                            qsl_combo(ui, &mut f.q, sf, sd, SENT_VALUES);
                            date_edit(ui, &mut f.q, sd);
                            qsl_combo(ui, &mut f.q, rf, rd, RCVD_VALUES);
                            date_edit(ui, &mut f.q, rd);
                            ui.end_row();
                        }
                        ui.label(crate::i18n::tr("Club Log"));
                        qsl_combo(ui, &mut f.q, "CLUBLOG_QSO_UPLOAD_STATUS", "CLUBLOG_QSO_UPLOAD_DATE", &[("", "—"), ("Y", "Oui"), ("N", "Non"), ("M", "Modifié")]);
                        date_edit(ui, &mut f.q, "CLUBLOG_QSO_UPLOAD_DATE");
                        ui.end_row();
                    });
                    ui.horizontal(|ui| {
                        ui.label(crate::i18n::tr("Envoi papier par"));
                        qsl_combo(ui, &mut f.q, "QSL_SENT_VIA", "", VIA_VALUES);
                        ui.label(crate::i18n::tr("Manager"));
                        let mut v = ex(&f.q, "QSL_VIA").to_string();
                        if ui.add(egui::TextEdit::singleline(&mut v).desired_width(80.0)).changed() {
                            set_ex(&mut f.q, "QSL_VIA", &v.to_uppercase());
                        }
                    });
                });

                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui.add(theme::primary(if f.editing { "Enregistrer les modifications" } else { "Enregistrer  ⏎" })).clicked() {
                        save = true;
                    }
                    if ui.button({ let t = crate::i18n::tr(if f.editing { "Annuler" } else { "Effacer (Échap)" }); if theme::graphite() { t.to_uppercase() } else { t } }).clicked()
                        || ui.input(|i| i.key_pressed(Key::Escape))
                    {
                        f.next();
                    }
                });
                if let Some((c, tex)) = &self.photo_tex {
                    ui.add_space(6.0);
                    theme::card().inner_margin(egui::Margin::same(6)).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        let sz = tex.size_vec2();
                        let w = ui.available_width().min(sz.x.max(1.0) * 2.0);
                        let h = (w * sz.y / sz.x.max(1.0)).min(300.0);
                        let w = h * sz.x / sz.y.max(1.0);
                        ui.vertical_centered(|ui| {
                            ui.add(egui::Image::new((tex.id(), egui::vec2(w, h))).corner_radius(4.0));
                            ui.label(RichText::new(crate::i18n::tr(c)).small().color(theme::MUTED()));
                        });
                    });
                }
                if f.editing {
                    let station = format!("Station : {}  {}  {}", f.q.station_callsign, f.q.my_gridsquare, ex(&f.q, "APP_ONDELOG_PROFILE"));
                    ui.label(RichText::new(crate::i18n::tr(station)).weak());
                }
                if self.form.editing {
                    self.qsl_images(ui);
                    self.qrec_form_buttons(ui);
                }
                if save {
                    self.save_form();
                }
                if open_gear {
                    self.gear_ui.open = true;
                    self.gear_ui.tab = 1;
                }

                // QSO précédents avec cet indicatif
                let call = quick::first_word(&self.form.q.call);
                if call.len() >= 3 {
                    if self.dupe_cache.0 != call {
                        let list = self.qsos.iter().enumerate().filter(|(_, q)| q.call == call).map(|(i, _)| i).take(200).collect();
                        self.dupe_cache = (call.clone(), list);
                    }
                    let list = &self.dupe_cache.1;
                    ui.separator();
                    if list.is_empty() {
                        ui.colored_label(theme::tint(Color32::from_rgb(60, 180, 75)), crate::i18n::tr("Nouvel indicatif"));
                    } else {
                        let same = list.iter().any(|&i| self.qsos[i].band == self.form.q.band && self.qsos[i].mode == self.form.q.mode);
                        if same && !self.form.editing {
                            ui.colored_label(theme::tint(Color32::from_rgb(230, 120, 0)), crate::i18n::tr("Doublon : déjà contacté sur cette bande et ce mode"));
                        }
                        ui.label(crate::i18n::tr(format!("Déjà contacté {} fois :", list.len())));
                        for &i in list.iter().take(12) {
                            let q = &self.qsos[i];
                            ui.label(RichText::new(crate::i18n::tr(format!("{}  {:>5} {:<5} {}", st16(&q.start), q.band, q.mode, q.name))).monospace().small());
                        }
                        if let Some(&i) = list.first() {
                            let q = &self.qsos[i];
                            if !self.form.editing && self.form.q.name.is_empty() && !q.name.is_empty() {
                                if ui.small_button(crate::i18n::tr(format!("Reprendre nom/QTH/locator ({})", q.name))).clicked() {
                                    self.form.q.name = q.name.clone();
                                    self.form.q.qth = q.qth.clone();
                                    self.form.q.gridsquare = q.gridsquare.clone();
                                }
                            }
                        }
                    }
                }
            });
                });
            });
        });
        if c_op != c_op0 || c_tx != c_tx0 {
            let mut ns = self.shared.settings();
            ns.contest_op = c_op.trim().to_uppercase();
            ns.contest_tx = c_tx.trim().to_string();
            ns.save();
            *self.shared.settings.write().unwrap() = ns;
        }
        if qo_lo != cfg.qo100_lo {
            let mut ns = self.shared.settings();
            ns.qo100_lo = qo_lo;
            ns.save();
            *self.shared.settings.write().unwrap() = ns;
            self.last_rig = None;
        }
        if qo_on != qo_was {
            self.qo100_set(qo_on);
        }
        if let Some(v) = qsy_to {
            self.shared.rig_cmd(cat::RigCmd::Freq(v));
        }
    }

    fn log_table(&mut self, ctx: &egui::Context) {
        self.refresh_view();
        let flags = (self.flags.id(), self.flags.size_vec2());
        egui::CentralPanel::default().frame(egui::Frame::new().fill(theme::BG()).inner_margin(egui::Margin { left: 4, right: 8, top: 0, bottom: 8 })).show(ctx, |ui| {
            theme::titled(ui, "Carnet de trafic des QSO", None, |ui| {
            ui.horizontal(|ui| {
                ui.label(crate::i18n::tr("Rechercher"));
                ui.add(
                    egui::TextEdit::singleline(&mut self.search)
                        .hint_text(crate::i18n::tr("indicatif, nom, locator, référence, date, bande…"))
                        .desired_width(220.0),
                );
                egui::ComboBox::from_id_salt("filter")
                    .selected_text(crate::i18n::tr(self.filter.label()))
                    .width(260.0)
                    .show_ui(ui, |ui| {
                        for v in ViewFilter::ALL {
                            ui.selectable_value(&mut self.filter, v, crate::i18n::tr(v.label()));
                        }
                    });
                ui.label(crate::i18n::tr(format!("{} affichés", self.view.len())));
                if !self.selected.is_empty() {
                    ui.separator();
                    ui.label(crate::i18n::tr(format!("{} sélectionnés", self.selected.len())));
                    if ui.small_button(crate::i18n::tr("Désélectionner")).clicked() {
                        self.selected.clear();
                    }
                    if ui.small_button(crate::i18n::tr("Supprimer…")).clicked() {
                        self.confirm_delete = true;
                    }
                    if ui.small_button(crate::i18n::tr("Corriger en lot…")).clicked() {
                        self.batch.open = true;
                        self.batch.use_view = false;
                        self.batch.use_sel = true;
                    }
                }
            });
            ui.separator();

            let mut clicked: Option<(usize, bool)> = None;
            let mut dbl: Option<usize> = None;
            let mut play: Option<Qso> = None;
            let mut col_edit: Option<&'static str> = None;
            let playing_uuid = self.qrec.playing.lock().unwrap().clone();
            let row_h = ui.text_style_height(&egui::TextStyle::Body) + 4.0;
            let view = &self.view;
            let qsos = &self.qsos;
            let selected = &self.selected;
            TableBuilder::new(ui)
                .striped(true)
                .resizable(true)
                .sense(egui::Sense::click())
                .cell_layout(Layout::left_to_right(Align::Center))
                .column(Column::initial(130.0).at_least(90.0))
                .column(Column::initial(90.0).at_least(60.0))
                .column(Column::initial(150.0).at_least(40.0))
                .column(Column::initial(50.0))
                .column(Column::initial(80.0))
                .column(Column::initial(55.0))
                .column(Column::initial(40.0))
                .column(Column::initial(40.0))
                .column(Column::initial(115.0).clip(true))
                .column(Column::initial(115.0).clip(true))
                .column(Column::initial(110.0))
                .column(Column::initial(65.0))
                .column(Column::initial(90.0))
                .column(Column::initial(45.0))
                .column(Column::initial(45.0))
                .column(Column::remainder().at_least(80.0))
                .header(row_h + 2.0, |mut h| {
                    for t in [
                        "Date UTC",
                        "Indicatif",
                        "Pays",
                        "Bande",
                        "Fréq.",
                        "Mode",
                        "Env.",
                        "Reçu",
                        "Activation",
                        "Chasse",
                        "Nom",
                        "Locator",
                        "Station",
                        "QSL E",
                        "QSL R",
                        "Commentaire",
                    ] {
                        h.col(|ui| {
                            let r = if theme::graphite() && !theme::sun() {
                                ui.painter().rect_filled(ui.max_rect().expand2(egui::vec2(4.0, 2.0)), 0.0, theme::TITLEBAR());
                                ui.add(egui::Label::new(RichText::new(crate::i18n::tr(t).to_uppercase()).strong().size(13.0).color(theme::TEXT())).sense(egui::Sense::click()))
                            } else {
                                ui.add(egui::Label::new(RichText::new(crate::i18n::tr(t)).strong()).sense(egui::Sense::click()))
                            };
                            // colonne modifiable d'un coup : clic sur le titre -> correction en lot de ce champ
                            if let Some(key) = batch_ui::column_field(t) {
                                let r = r.on_hover_text(crate::i18n::tr("Clic : changer cette colonne pour tous les QSO sélectionnés (ou tous ceux affichés)"));
                                if r.clicked() {
                                    col_edit = Some(key);
                                }
                                r.context_menu(|ui| {
                                    if ui.button(crate::i18n::tr(format!("✏ Modifier toute la colonne « {t} »…"))).clicked() {
                                        col_edit = Some(key);
                                        ui.close_menu();
                                    }
                                });
                            }
                        });
                    }
                })
                .body(|body| {
                    body.rows(row_h, view.len(), |mut row| {
                        let vi = row.index();
                        let q = &qsos[view[vi]];
                        row.set_selected(selected.contains(&q.uuid));
                        row.col(|ui| {
                            if theme::graphite() {
                                ui.label(crate::i18n::tr(st16(&q.start)));
                            } else {
                                ui.label(RichText::new(crate::i18n::tr(st16(&q.start))).monospace());
                            }
                        });
                        row.col(|ui| {
                            ui.label(RichText::new(crate::i18n::tr(&q.call)).strong().color(if theme::graphite() { theme::ORANGE() } else { theme::TEXT() }));
                            if q.extra.contains_key(qsorec::FIELD) {
                                let on = playing_uuid.as_deref() == Some(q.uuid.as_str());
                                if ui.add(egui::Label::new(RichText::new(if on { "⏹" } else { "🔊" }).small().color(theme::CYAN())).sense(egui::Sense::click()))
                                    .on_hover_text(crate::i18n::tr(if on { "Arrêter l'écoute" } else { "Écouter l'enregistrement du QSO" }))
                                    .clicked()
                                {
                                    play = Some(q.clone());
                                }
                            }
                        });
                        row.col(|ui| {
                            if let Some(e) = dxcc::lookup(&q.call) {
                                draw_flag(ui, flags, e.flag, 14.0);
                                ui.label(RichText::new(crate::i18n::tr(&e.name)).color(theme::MUTED()));
                            }
                        });
                        row.col(|ui| {
                            if qo100::is(q) {
                                ui.label(RichText::new(qo100::NAME).small().color(theme::CYAN())).on_hover_text(crate::i18n::tr("Contact par le satellite QO-100 : montée 13 cm, descente 3 cm"));
                            } else {
                                ui.label(crate::i18n::tr(&q.band));
                            }
                        });
                        row.col(|ui| {
                            if q.freq > 0.0 {
                                ui.label(crate::i18n::tr(format!("{:.4}", q.freq)));
                            }
                        });
                        row.col(|ui| {
                            ui.label(crate::i18n::tr(&q.mode));
                        });
                        row.col(|ui| {
                            ui.label(crate::i18n::tr(&q.rst_sent));
                        });
                        row.col(|ui| {
                            ui.label(crate::i18n::tr(&q.rst_rcvd));
                        });
                        row.col(|ui| {
                            match q.extra.get("CONTEST_ID").filter(|c| !c.is_empty()) {
                                Some(c) => {
                                    ui.colored_label(theme::ORANGE(), crate::i18n::tr(format!("{} / {}", contest::exchange(q, true), contest::exchange(q, false)))).on_hover_text(crate::i18n::tr(c.as_str()));
                                }
                                None => {
                                    ui.colored_label(theme::ORANGE(), crate::i18n::tr(refs::ref_label(refs::my_ref(&q.extra))));
                                }
                            }
                        });
                        row.col(|ui| {
                            ui.colored_label(theme::CYAN(), crate::i18n::tr(refs::ref_label(refs::their_ref(&q.extra))));
                        });
                        row.col(|ui| {
                            ui.label(crate::i18n::tr(&q.name));
                        });
                        row.col(|ui| {
                            ui.label(crate::i18n::tr(&q.gridsquare));
                        });
                        row.col(|ui| {
                            ui.label(crate::i18n::tr(&q.station_callsign));
                        });
                        row.col(|ui| {
                            ui.label(crate::i18n::tr(qsl_summary(q, true)));
                        });
                        row.col(|ui| {
                            ui.colored_label(theme::tint(Color32::from_rgb(60, 180, 75)), crate::i18n::tr(qsl_summary(q, false)));
                        });
                        row.col(|ui| {
                            ui.label(crate::i18n::tr(&q.comment));
                        });
                        let r = row.response();
                        if r.double_clicked() {
                            dbl = Some(vi);
                        } else if r.clicked() {
                            clicked = Some((vi, false));
                        }
                    });
                });

            if let Some(q) = play.take() {
                self.qrec_play(&q);
            }
            if let Some(key) = col_edit {
                self.batch_column(key);
            }
            let mods = ctx.input(|i| i.modifiers);
            if let Some(vi) = dbl {
                let q = self.qsos[self.view[vi]].clone();
                self.form.load(&q);
            } else if let Some((vi, _)) = clicked {
                let uuid = self.qsos[self.view[vi]].uuid.clone();
                if mods.shift {
                    if let Some(a) = self.last_clicked {
                        let (lo, hi) = (a.min(vi), a.max(vi));
                        for i in lo..=hi.min(self.view.len() - 1) {
                            self.selected.insert(self.qsos[self.view[i]].uuid.clone());
                        }
                    }
                } else if mods.command {
                    if !self.selected.remove(&uuid) {
                        self.selected.insert(uuid);
                    }
                } else if self.selected.len() == 1 && self.selected.contains(&uuid) {
                    self.selected.clear();
                } else {
                    self.selected.clear();
                    self.selected.insert(uuid);
                }
                self.last_clicked = Some(vi);
            }
            });
        });
        if !self.selected.is_empty()
            && ctx.input(|i| i.key_pressed(Key::Delete))
            && !ctx.wants_keyboard_input()
        {
            self.confirm_delete = true;
        }
    }

    // ----------------------------------------------------------------------------- panneau station

    /// Afficheur de fréquence : molette sur un chiffre pour le faire varier, double-clic pour taper une fréquence
    fn freq_display(&mut self, ui: &mut egui::Ui, freq: f64) {
        let font = egui::FontId::monospace(34.0);
        if let Some(buf) = &mut self.freq_edit {
            let r = ui.add(
                egui::TextEdit::singleline(buf)
                    .font(font)
                    .desired_width(250.0)
                    .text_color(theme::CYAN()),
            );
            r.request_focus();
            let done = ui.input(|i| i.key_pressed(Key::Enter));
            if done {
                match parse_freq_input(buf) {
                    Some(f) => {
                        self.shared.rig_cmd(cat::RigCmd::Freq(f));
                        self.freq_edit = None;
                    }
                    None => self.toast("Fréquence non comprise (ex. 14.074 ou 14074)"),
                }
            } else if ui.input(|i| i.key_pressed(Key::Escape)) || r.lost_focus() {
                self.freq_edit = None;
            }
            return;
        }
        let txt = fmt_freq(freq);
        let bold = theme::graphite() && !theme::sun();
        let font = if bold { egui::FontId::proportional(42.0) } else { egui::FontId::monospace(34.0) };
        let col = theme::CYAN();
        let galley = ui.painter().layout_no_wrap(crate::i18n::tr(&txt), font, col);
        let (rect, r) = ui.allocate_exact_size(galley.size() + egui::vec2(1.0, 0.0), egui::Sense::click());
        if bold {
            // gras simulé : deux passages décalés d'un demi-pixel
            ui.painter().galley(rect.min + egui::vec2(0.8, 0.0), galley.clone(), col);
        }
        ui.painter().galley(rect.min, galley.clone(), col);
        if r.double_clicked() {
            self.freq_edit = Some(format!("{:.3}", freq * 1000.0));
            return;
        }
        if r.hovered() {
            let scroll = ui.input(|i| i.raw_scroll_delta.y);
            let key = ui.input(|i| {
                if i.key_pressed(Key::ArrowUp) {
                    1
                } else if i.key_pressed(Key::ArrowDown) {
                    -1
                } else {
                    0
                }
            });
            let dir = if scroll > 0.0 {
                1
            } else if scroll < 0.0 {
                -1
            } else {
                key
            };
            if let Some(p) = r.hover_pos() {
                // chiffre sous la souris, d'après la position de chaque caractère
                let glyphs: Vec<(char, f32, f32)> = galley.rows.iter().flat_map(|row| row.glyphs.iter().map(|g| (g.chr, g.pos.x, g.advance_width))).collect();
                let x = p.x - rect.left();
                if let Some(idx) = glyphs.iter().position(|(_, gx, w)| x >= *gx && x < gx + w) {
                    let (c, gx, gw) = glyphs[idx];
                    if c.is_ascii_digit() {
                        let digits_right = glyphs.iter().skip(idx + 1).filter(|g| g.0.is_ascii_digit()).count();
                        let x0 = rect.left() + gx;
                        ui.painter().line_segment(
                            [egui::pos2(x0 + 2.0, rect.bottom()), egui::pos2(x0 + gw - 2.0, rect.bottom())],
                            egui::Stroke::new(2.0_f32, theme::ORANGE()),
                        );
                        if dir != 0 {
                            let step = 10f64.powi(digits_right as i32) / 1e6;
                            let nf = ((freq + dir as f64 * step) * 1e6).round() / 1e6;
                            if nf > 0.0 {
                                self.shared.rig_cmd(cat::RigCmd::Freq(nf));
                            }
                        }
                    }
                }
            }
            r.on_hover_text(crate::i18n::tr("Molette ou flèches sur un chiffre : le faire varier.\nDouble-clic : taper une fréquence (MHz, ou kHz sans virgule)."));
        }
    }

    /// Change de bande : revient à la dernière fréquence et au dernier mode utilisés sur cette bande
    fn qsy_band(&mut self, band: &str, cur: &cat::RigState) {
        let mut s = self.shared.settings();
        if let Some(b) = bands::band_for(cur.freq) {
            s.band_mem
                .insert(b.to_string(), (cur.freq, cur.mode.clone()));
        }
        let def = qsy_default(band);
        // une fréquence mémorisée hors des limites de la région (changement de profil) est ignorée
        let in_region = |f: f64| bandplan::band_at((f * 1e6).round() as u64).is_some();
        let target = s
            .band_mem
            .get(band)
            .cloned()
            .filter(|(f, _)| in_region(*f))
            .or(def);
        s.save();
        *self.shared.settings.write().unwrap() = s;
        if let Some((f, m)) = target {
            self.shared.rig_cmd(cat::RigCmd::Freq(f));
            if m != cur.mode {
                self.shared.rig_cmd(cat::RigCmd::Mode(m));
            }
        }
    }

    fn station_panel(&mut self, ctx: &egui::Context) {
        let rig = self.shared.status.lock().unwrap().rig.clone();
        let cfg = self.shared.settings();
        // mise à jour de la texture du waterfall si de nouvelles lignes sont arrivées
        let (wf_msg, wf_max) = {
            let wf = self.wf.lock().unwrap();
            if cfg.wf_enabled && wf.generation != self.wf_gen {
                self.wf_gen = wf.generation;
                let mut img = egui::ColorImage::new(
                    [audio::WF_COLS, audio::WF_ROWS],
                    theme::tint(Color32::from_rgb(8, 12, 28)),
                );
                for (y, row) in wf.rows.iter().rev().enumerate() {
                    for (x, v) in row.iter().enumerate().take(audio::WF_COLS) {
                        img.pixels[y * audio::WF_COLS + x] = audio::colorize(*v);
                    }
                }
                match &mut self.wf_tex {
                    Some(t) => t.set(img, egui::TextureOptions::LINEAR),
                    None => {
                        self.wf_tex =
                            Some(ctx.load_texture("wf", img, egui::TextureOptions::LINEAR))
                    }
                }
            }
            (wf.msg.clone(), wf.max_hz)
        };

        self.facade(ctx, &rig, &cfg, &wf_msg, wf_max);
    }

    /// Pastilles bande / mode / RX-TX sous la fréquence (menus de changement)
    /// parts : 1 bande, 2 mode, 4 RX/TX, 8 message quand le poste est absent
    pub(crate) fn freq_pills(&mut self, ui: &mut egui::Ui, rig: &Option<cat::RigState>, cfg: &settings::Settings, parts: u8) {
        ui.horizontal(|ui| match rig {
            Some(r) => {
                if parts & 1 != 0 {
                let bp = pill_button(
                    ui,
                    bands::band_for(r.freq).unwrap_or("—"),
                    theme::ACCENT(),
                )
                .on_hover_text(crate::i18n::tr("Changer de bande"));
                let bid = ui.make_persistent_id("bandpop");
                if bp.clicked() {
                    ui.memory_mut(|m| m.toggle_popup(bid));
                }
                egui::popup_below_widget(
                    ui,
                    bid,
                    &bp,
                    egui::PopupCloseBehavior::CloseOnClick,
                    |ui| {
                        ui.set_min_width(220.0);
                        egui::Grid::new("bandgrid")
                            .num_columns(4)
                            .spacing([4.0, 4.0])
                            .show(ui, |ui| {
                                for (i, (b, _)) in QSY_BANDS
                                    .iter()
                                    .filter(|(b, _)| {
                                        bandplan::limits()
                                            .iter()
                                            .any(|l| l.0 == *b)
                                    })
                                    .enumerate()
                                {
                                    let cur =
                                        bands::band_for(r.freq) == Some(*b);
                                    if ui
                                        .add(
                                            egui::Button::new(crate::i18n::tr(*b))
                                                .selected(cur)
                                                .min_size(egui::vec2(
                                                    52.0, 24.0,
                                                )),
                                        )
                                        .clicked()
                                    {
                                        self.qsy_band(b, r);
                                    }
                                    if i % 4 == 3 {
                                        ui.end_row();
                                    }
                                }
                            });
                    },
                );
                }
                if parts & 2 != 0 {
                let mp =
                    pill_button(ui, match r.mode.as_str() { "PKTUSB" => "USB-D", "PKTLSB" => "LSB-D", "PKTFM" => "FM-D", m => m }, if theme::graphite() { theme::AMBER() } else { theme::tint(Color32::from_rgb(110, 90, 200)) })
                        .on_hover_text(crate::i18n::tr("Changer de mode"));
                let mid = ui.make_persistent_id("modepop");
                if mp.clicked() {
                    ui.memory_mut(|m| m.toggle_popup(mid));
                }
                egui::popup_below_widget(
                    ui,
                    mid,
                    &mp,
                    egui::PopupCloseBehavior::CloseOnClick,
                    |ui| {
                        ui.set_min_width(150.0);
                        for m in [
                            "LSB", "USB", "CW", "AM", "FM", "C4FM", "RTTY", "PKTUSB",
                            "PKTLSB", "PKTFM",
                        ] {
                            let label = match m {
                                "PKTUSB" => "USB-D (FT8…)",
                                "C4FM" => "C4FM (Fusion)",
                                "PKTLSB" => "LSB-D",
                                "PKTFM" => "FM-D",
                                x => x,
                            };
                            if ui.selectable_label(r.mode == m, crate::i18n::tr(label)).clicked()
                            {
                                self.shared
                                    .rig_cmd(cat::RigCmd::Mode(m.into()));
                            }
                        }
                    },
                );
                }
                if parts & 4 != 0 {
                if r.tx {
                    pill(ui, "TX", theme::RED());
                } else {
                    pill(ui, "RX", theme::GREEN());
                }
                }
            }
            None if parts & 8 == 0 => {}
                None => {
                let msg = if cfg.rig_backend == "none" {
                    "Poste non configuré".to_string()
                } else {
                    self.shared.status.lock().unwrap().rig_msg.clone()
                };
                ui.label(RichText::new(crate::i18n::tr(msg)).small().color(theme::MUTED()));
            }
        });
    }

    /// Waterfall (ou réglages audio du poste) dans la façade
    pub(crate) fn wf_block(&mut self, ui: &mut egui::Ui, size: egui::Vec2, rig: &Option<cat::RigState>, cfg: &settings::Settings, wf_msg: &String, wf_max: f32) {
        if cfg.station_audio {
            if self.audio_vignette(ui, size) {
                let mut s = self.shared.settings();
                s.station_audio = false;
                s.save();
                *self.shared.settings.write().unwrap() = s;
            }
        } else if cfg.wf_enabled {
            if let Some(t) = &self.wf_tex {
                let r = ui.add(
                    egui::Image::new(egui::load::SizedTexture::new(
                        t.id(),
                        size,
                    ))
                    .corner_radius(6.0),
                );
                let p = ui.painter_at(r.rect);
                // graduations espacées d'au moins 70 px
                let step = [250.0, 500.0, 1000.0, 2000.0, 5000.0]
                    .into_iter()
                    .find(|st| r.rect.width() * st / wf_max >= 70.0)
                    .unwrap_or(5000.0);
                let mut hz = step;
                while hz < wf_max {
                    let x = r.rect.left() + r.rect.width() * hz / wf_max;
                    p.line_segment(
                        [
                            egui::pos2(x, r.rect.top()),
                            egui::pos2(x, r.rect.top() + 6.0),
                        ],
                        egui::Stroke::new(1.0_f32, theme::tint(Color32::WHITE)),
                    );
                    let label = match rig {
                        Some(rg)
                            if rg.mode.contains("USB") || rg.mode == "USB" =>
                        {
                            format!(
                                "{:.1}",
                                rg.freq * 1000.0 + hz as f64 / 1000.0
                            )
                        }
                        _ => format!("{hz:.0}"),
                    };
                    p.text(
                        egui::pos2(x, r.rect.top() + 8.0),
                        egui::Align2::CENTER_TOP,
                        label,
                        egui::FontId::monospace(10.0),
                        Color32::from_white_alpha(200),
                    );
                    hz += step;
                }
                p.text(
                    r.rect.left_bottom() + egui::vec2(6.0, -4.0),
                    egui::Align2::LEFT_BOTTOM,
                    &wf_msg,
                    egui::FontId::proportional(10.5),
                    Color32::from_white_alpha(150),
                );
            } else {
                ui.allocate_ui(size, |ui| {
                    ui.centered_and_justified(|ui| {
                        ui.label(
                            RichText::new(crate::i18n::tr(if wf_msg.is_empty() {
                                "Démarrage de l'audio…".to_string()
                            } else {
                                wf_msg.clone()
                            }))
                            .color(theme::MUTED()),
                        )
                    });
                });
            }
        } else {
            ui.allocate_ui(size, |ui| {
                ui.centered_and_justified(|ui| {
                    ui.label(
                        RichText::new(
                            crate::i18n::tr("Waterfall désactivé : Paramètres › Waterfall"),
                        )
                        .color(theme::MUTED()),
                    );
                });
            });
        }
        if !cfg.station_audio {
            let r = ui.min_rect();
            let b = egui::Rect::from_min_size(r.right_top() + egui::vec2(-30.0, 2.0), egui::vec2(26.0, 20.0));
            if ui
                .put(b, egui::Button::new("🔊").small())
                .on_hover_text(crate::i18n::tr("Afficher les réglages audio du poste à la place du waterfall"))
                .clicked()
            {
                let mut s = self.shared.settings();
                s.station_audio = true;
                s.save();
                *self.shared.settings.write().unwrap() = s;
            }
        }
    }


    // ----------------------------------------------------------------------------- fenêtres

    fn windows(&mut self, ctx: &egui::Context) {
        // ----- mises à jour
        let (avail, ver) = {
            let u = self.upd.lock().unwrap();
            (
                u.available(),
                u.latest
                    .as_ref()
                    .map(|r| r.version.clone())
                    .unwrap_or_default(),
            )
        };
        if avail && !self.upd_notified {
            self.upd_notified = true;
            self.toast(format!(
                "Nouvelle version {ver} disponible : menu « Mise à jour »"
            ));
        }
        if self.upd_win {
            let mut open = true;
            let mut action: Option<u8> = None;
            egui::Window::new(crate::i18n::tr("Mise à jour")).open(&mut open).collapsible(false).resizable(false).default_width(460.0).show(ctx, |ui| {
                let u = self.upd.lock().unwrap();
                ui.label(crate::i18n::tr(format!("Version installée : {}", updater::VERSION)));
                if u.checking {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(crate::i18n::tr("Recherche sur GitHub…"));
                    });
                } else if let Some(p) = &u.progress {
                    ui.label(crate::i18n::tr("Téléchargement de la nouvelle version…"));
                    let frac = if p.1 > 0 { p.0 as f32 / p.1 as f32 } else { 0.0 };
                    ui.add(egui::ProgressBar::new(frac).show_percentage());
                } else if let Some(r) = u.latest.as_ref().filter(|_| u.available()) {
                    ui.label(RichText::new(crate::i18n::tr(format!("Nouvelle version disponible : {}", r.version))).strong().color(theme::AMBER()));
                    if !r.notes.is_empty() {
                        theme::card().show(ui, |ui| {
                            egui::ScrollArea::vertical().max_height(220.0).show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.label(crate::i18n::tr(&r.notes));
                            });
                        });
                    }
                    ui.horizontal(|ui| {
                        if r.url.is_empty() {
                            ui.label(RichText::new(crate::i18n::tr("Pas de fichier pour ce système dans cette version.")).color(theme::MUTED()));
                        } else if ui.add(theme::primary("Mettre à jour maintenant")).clicked() {
                            action = Some(1);
                        }
                        ui.hyperlink_to(crate::i18n::tr("Voir la page"), &r.page);
                    });
                    ui.label(RichText::new(crate::i18n::tr("OndeLog télécharge le nouveau fichier, vérifie son empreinte, le remplace puis redémarre. Vos QSO et réglages sont conservés.")).small().color(theme::MUTED()));
                } else if let Some((v, why)) = u.refused() {
                    ui.label(crate::i18n::tr(format!("La version {v} est publiée, mais OndeLog ne l'installe pas :")));
                    ui.colored_label(theme::ORANGE(), crate::i18n::tr(why));
                } else if u.latest.is_some() {
                    ui.colored_label(theme::GREEN(), crate::i18n::tr("OndeLog est à jour."));
                }
                if let Some(e) = &u.error {
                    ui.colored_label(theme::RED(), crate::i18n::tr(e));
                }
                if let Some(path) = &u.downloaded {
                    let _ = path;
                    action = Some(2);
                }
            });
            match action {
                Some(1) => updater::download(self.shared.clone(), self.upd.clone()),
                Some(2) => {
                    let path = self.upd.lock().unwrap().downloaded.take();
                    if let Some(p) = path {
                        // le poste est éteint pendant la relance, puis rallumé par la nouvelle version
                        let relight = cat::power_off_for_update(&self.shared);
                        if let Err(e) = updater::install_and_restart(&p, relight) {
                            self.upd.lock().unwrap().error = Some(format!("Installation impossible : {e}. Téléchargez la version depuis la page GitHub."));
                        }
                    }
                }
                _ => {}
            }
            self.upd_win = open;
        }
        if let Some(mut d) = self.qsl_win.take() {
            let mut open = true;
            let prof = self.active_profile().cloned();
            match d.show(ctx, prof.as_ref(), &mut open) {
                qsl::Action::UseLog => {
                    d.qsos = self.targets();
                }
                qsl::Action::MarkSent(uuids) => {
                    let set: std::collections::HashSet<String> = uuids.into_iter().collect();
                    let dev = self.device_id();
                    let _ = self.db.conn.execute_batch("BEGIN");
                    let mut n = 0;
                    for q in self.qsos.iter().filter(|q| set.contains(&q.uuid)) {
                        let mut q = q.clone();
                        set_ex(&mut q, "QSL_SENT", "Y");
                        set_ex(&mut q, "QSLSDATE", &today());
                        set_ex(&mut q, "QSL_SENT_VIA", "B");
                        let _ = self.db.save_local(&mut q, &dev);
                        n += 1;
                    }
                    let _ = self.db.conn.execute_batch("COMMIT");
                    self.local_changed();
                    d.msg
                        .push_str(&format!(" · {n} QSO marqués QSL papier envoyée"));
                }
                qsl::Action::None => {}
            }
            if open {
                self.qsl_win = Some(d);
            }
        }
        self.about_window(ctx);
        self.sign_window(ctx);

        if self.confirm_delete {
            egui::Window::new(crate::i18n::tr("Confirmer la suppression"))
                .collapsible(false)
                .resizable(false)
                .show(ctx, |ui| {
                    ui.label(crate::i18n::tr(format!(
                        "Supprimer {} QSO ? La suppression sera aussi synchronisée sur l'autre PC.",
                        self.selected.len()
                    )));
                    ui.horizontal(|ui| {
                        if ui.button(crate::i18n::tr("Supprimer")).clicked() {
                            let n = self.update_many(|q| q.deleted = true);
                            self.selected.clear();
                            self.confirm_delete = false;
                            self.toast(format!("{n} QSO supprimés"));
                        }
                        if ui.button(crate::i18n::tr("Annuler")).clicked() {
                            self.confirm_delete = false;
                        }
                    });
                });
        }

        self.stats_window(ctx);
        self.awards_window(ctx);
        self.bilan_window(ctx);
        self.propag_window(ctx);
        self.gear_window(ctx);
        self.qslnet_poll();
        self.qslnet_auto(ctx);
        self.hrdlog_onair_tick();
        self.qrec_tick();
        self.qrec_window(ctx);
        self.wspr_tick();
        self.wspr_window(ctx);
        self.aprs_tick();
        self.aprs_window(ctx);
        self.usb_tick();
        self.usb_window(ctx);
        self.outbox_tick();
        self.outbox_window(ctx);
        self.qsl_big_window(ctx);
        self.fill_poll();

        if let Some((idx, mut p)) = self.profiles_win.take() {
            let mut keep = true;
            let mut sel = idx;
            egui::Window::new(crate::i18n::tr("Profils de station")).collapsible(false).resizable(false).open(&mut keep).show(ctx, |ui| {
                ui.label(crate::i18n::tr("Un profil par situation : station fixe, portable (/P), mobile, opération depuis un autre pays (EA/F4XXX)…"));
                ui.separator();
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(170.0);
                        for (i, pr) in self.profiles.iter().enumerate() {
                            if ui.selectable_label(sel == Some(i), crate::i18n::tr(&pr.name)).clicked() {
                                sel = Some(i);
                                p = pr.clone();
                            }
                        }
                        if ui.button(crate::i18n::tr("+ Nouveau profil")).clicked() {
                            sel = None;
                            p = Profile { name: "Nouveau profil".into(), ..p.clone() };
                        }
                    });
                    ui.separator();
                    ui.vertical(|ui| {
                        egui::Grid::new("pf").num_columns(2).show(ui, |ui| {
                            ui.label(crate::i18n::tr("Nom du profil"));
                            ui.add_enabled(sel.is_none(), egui::TextEdit::singleline(&mut p.name));
                            ui.end_row();
                            for (l, v, hint) in [
                                ("Indicatif utilisé", &mut p.station_callsign, "F4XXX, F4XXX/P, EA/F4XXX"),
                                ("Opérateur", &mut p.operator, "votre indicatif personnel"),
                                ("Locator", &mut p.my_gridsquare, "JN18EU"),
                                ("Ville / QTH", &mut p.my_city, ""),
                                ("Pays", &mut p.my_country, "France"),
                                ("N° DXCC", &mut p.my_dxcc, "227 = France"),
                                ("Référence SOTA", &mut p.my_sota_ref, ""),
                                ("Référence POTA", &mut p.my_pota_ref, ""),
                                ("Poste", &mut p.my_rig, ""),
                                ("Antenne", &mut p.my_antenna, ""),
                                ("Puissance (W)", &mut p.tx_pwr, ""),
                            ] {
                                ui.label(crate::i18n::tr(l));
                                ui.add(egui::TextEdit::singleline(v).hint_text(crate::i18n::tr(hint)));
                                ui.end_row();
                            }
                            ui.label(crate::i18n::tr("Région IARU")).on_hover_text(crate::i18n::tr("Détermine les bandes, leurs limites et le plan de bandes affiché"));
                            let guess = bandplan::guess_region(&p.station_callsign, &p.my_gridsquare);
                            let txt = |r: u8| bandplan::REGION_NAMES.iter().find(|x| x.0 == r).map(|x| x.1).unwrap_or("");
                            let cur = if p.region == 0 { format!("Auto : {}", txt(guess)) } else { txt(p.region).to_string() };
                            egui::ComboBox::from_id_salt("pf_region").selected_text(crate::i18n::tr(cur)).width(330.0).show_ui(ui, |ui| {
                                ui.selectable_value(&mut p.region, 0, crate::i18n::tr(format!("Auto (d'après l'indicatif et le locator : R{guess})")));
                                for (r, n) in bandplan::REGION_NAMES {
                                    ui.selectable_value(&mut p.region, r, crate::i18n::tr(n));
                                }
                            });
                            ui.end_row();
                        });
                        ui.horizontal(|ui| {
                            let exists = sel.is_none() && self.profiles.iter().any(|x| x.name == p.name.trim());
                            if ui.add_enabled(!p.name.trim().is_empty() && !exists, egui::Button::new(crate::i18n::tr("Enregistrer"))).clicked() {
                                p.name = p.name.trim().to_string();
                                p.station_callsign = p.station_callsign.trim().to_uppercase();
                                if p.region == 0 && !p.station_callsign.is_empty() {
                                    p.region = bandplan::guess_region(&p.station_callsign, &p.my_gridsquare);
                                }
                                p.deleted = false;
                                self.db.save_profile(&mut p);
                                let name = p.name.clone();
                                self.local_changed();
                                sel = self.profiles.iter().position(|x| x.name == name);
                                if self.active_profile().is_none() {
                                    self.set_active_profile(&name);
                                }
                                self.toast(format!("Profil « {name} » enregistré"));
                            }
                            if ui.button(crate::i18n::tr("Utiliser ce profil")).clicked() && sel.is_some() {
                                let name = p.name.clone();
                                self.set_active_profile(&name);
                                self.form.q.tx_pwr = p.tx_pwr.clone();
                            }
                            if sel.is_some() && self.profiles.len() > 1 && ui.button(crate::i18n::tr("Supprimer")).clicked() {
                                p.deleted = true;
                                self.db.save_profile(&mut p);
                                self.local_changed();
                                if self.active_profile().is_none() {
                                    let n = self.profiles[0].name.clone();
                                    self.set_active_profile(&n);
                                }
                                sel = Some(0);
                                p = self.profiles[0].clone();
                            }
                            if exists {
                                ui.colored_label(theme::tint(Color32::from_rgb(230, 120, 0)), crate::i18n::tr("Ce nom existe déjà"));
                            }
                        });
                    });
                });
            });
            if keep {
                self.profiles_win = Some((sel, p));
            }
        }

        if let Some(mut s) = self.settings_win.take() {
            let mut keep = true;
            egui::Window::new(crate::i18n::tr("Paramètres")).collapsible(false).resizable(false).fixed_size([600.0, 470.0]).show(ctx, |ui| {
                ui.horizontal(|ui| {
                    for (i, t) in ["Général", "Synchro", "Nextcloud", "Poste (CAT)", "Recherche", "Waterfall", "WSJT-X, VarAC", "QSL en ligne"].iter().enumerate() {
                        if ui.selectable_label(self.settings_tab == i as u8, RichText::new(crate::i18n::tr(*t)).strong()).clicked() {
                            self.settings_tab = i as u8;
                        }
                    }
                });
                ui.separator();
                // onglets qui contiennent des mots de passe
                if let Some((t, warn)) = vault::notice().filter(|n| n.1 || matches!(self.settings_tab, 1 | 2 | 4 | 7)) {
                    ui.label(RichText::new(crate::i18n::tr(t)).small().color(if warn { theme::ORANGE() } else { theme::GREEN() }));
                }
                egui::ScrollArea::vertical().max_height(380.0).auto_shrink([false, false]).show(ui, |ui| match self.settings_tab {
                    0 => {
                        theme::section(ui, "Ce PC");
                        egui::Grid::new("g0").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
                            ui.label(crate::i18n::tr("Nom de ce PC"));
                            ui.text_edit_singleline(&mut s.device_name);
                            ui.end_row();
                            ui.label(crate::i18n::tr("Panneau station"));
                            ui.checkbox(&mut s.show_station_panel, crate::i18n::tr("Afficher fréquence, vu-mètres et waterfall"));
                            ui.end_row();
                            ui.label(crate::i18n::tr("Alerte batterie du PC"));
                            ui.horizontal(|ui| {
                                ui.add(egui::DragValue::new(&mut s.bat_pc_low).range(0..=90).suffix(" %"));
                                ui.label(RichText::new(crate::i18n::tr("(0 : pas d'alerte)")).small().color(theme::MUTED()));
                            });
                            ui.end_row();
                            ui.label(crate::i18n::tr("Alerte batterie du poste"));
                            ui.horizontal(|ui| {
                                ui.add(egui::DragValue::new(&mut s.bat_rig_low).range(0.0..=30.0).speed(0.1).fixed_decimals(1).suffix(" V"));
                                ui.label(RichText::new(crate::i18n::tr("12 V plomb : 11,8 V · LiFePO4 : 12,0 V · 0 : pas d'alerte")).small().color(theme::MUTED()));
                            });
                            ui.end_row();
                            ui.label(crate::i18n::tr("Batterie extérieure du poste"));
                            ui.vertical(|ui| {
                                ui.checkbox(&mut s.ext_bat_on, crate::i18n::tr("Afficher la charge et l'autonomie dans la vignette Station"));
                                ui.add_enabled_ui(s.ext_bat_on, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.radio_value(&mut s.ext_bat_chem, "lifepo4".to_string(), "LiFePO4");
                                        ui.radio_value(&mut s.ext_bat_chem, "plomb".to_string(), crate::i18n::tr("Plomb (AGM, gel)"));
                                        ui.label(crate::i18n::tr("Capacité"));
                                        ui.add(egui::DragValue::new(&mut s.ext_bat_ah).range(1.0..=500.0).speed(1.0).fixed_decimals(0).suffix(" Ah"));
                                    });
                                    ui.horizontal(|ui| {
                                        ui.label(crate::i18n::tr("Consommation : réception"));
                                        ui.add(egui::DragValue::new(&mut s.ext_bat_rx_a).range(0.1..=10.0).speed(0.1).fixed_decimals(1).suffix(" A"));
                                        ui.label(crate::i18n::tr("émission"));
                                        ui.add(egui::DragValue::new(&mut s.ext_bat_tx_a).range(0.5..=40.0).speed(0.5).fixed_decimals(1).suffix(" A"));
                                    });
                                    ui.label(RichText::new(crate::i18n::tr("Estimation d'après la tension au repos lue par le CAT. En émission, l'intensité lue par le poste remplace la valeur saisie. FT-991A à 100 W : environ 1,5 A en réception, 20 A en émission (10 A en BLU).")).small().color(theme::MUTED()));
                                });
                            });
                            ui.end_row();
                            ui.label("Langue / Language");
                            ui.horizontal(|ui| {
                                for (code, name) in i18n::LANGS {
                                    if ui.radio(s.lang == *code, *name).clicked() {
                                        s.lang = code.to_string();
                                        i18n::set_lang(code);
                                    }
                                }
                            });
                            ui.end_row();
                        });
                        ui.add_space(8.0);
                        ui.label(RichText::new(crate::i18n::tr("Les profils de station (fixe, portable, étranger) se règlent dans le menu Station.")).color(theme::MUTED()));
                    }
                    1 => {
                        theme::section(ui, "Synchronisation sur le réseau local");
                        ui.checkbox(&mut s.sync_enabled, crate::i18n::tr("Synchroniser automatiquement avec les autres PC du réseau"));
                        egui::Grid::new("g1").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
                            ui.label(crate::i18n::tr("Clé de synchro"));
                            ui.horizontal(|ui| {
                                ui.add(egui::TextEdit::singleline(&mut s.sync_key).password(true).desired_width(200.0));
                                if ui.button(crate::i18n::tr("Générer")).clicked() {
                                    s.sync_key = hex::encode(rand::random::<[u8; 12]>());
                                }
                                if ui.button(crate::i18n::tr("Copier")).clicked() {
                                    ui.ctx().copy_text(s.sync_key.clone());
                                }
                            });
                            ui.end_row();
                            ui.label(crate::i18n::tr("Port (UDP + TCP)"));
                            ui.add(egui::DragValue::new(&mut s.sync_port).range(1024..=65535));
                            ui.end_row();
                            ui.label(crate::i18n::tr("Intervalle (s)"));
                            ui.add(egui::DragValue::new(&mut s.sync_interval_s).range(10..=3600));
                            ui.end_row();
                        });
                        ui.label(RichText::new(crate::i18n::tr("Saisissez la même clé sur le portable et le fixe. Chaque nouveau QSO est transmis immédiatement à l'autre PC s'il est allumé.")).color(theme::MUTED()));
                    }
                    2 => {
                        theme::section(ui, "Sauvegarde Nextcloud");
                        ui.checkbox(&mut s.nc_enabled, crate::i18n::tr("Sauvegarder automatiquement quand je suis au domicile"));
                        egui::Grid::new("g2").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
                            ui.label(crate::i18n::tr("Adresse du serveur"));
                            ui.vertical(|ui| {
                                ui.add(egui::TextEdit::singleline(&mut s.nc_url).hint_text(crate::i18n::tr("https://cloud.mondomaine.fr")));
                                if let Some(w) = backup::url_problem(&s.nc_url) {
                                    ui.label(RichText::new(crate::i18n::tr(w)).small().color(theme::AMBER()));
                                }
                            });
                            ui.end_row();
                            ui.label(crate::i18n::tr("Utilisateur"));
                            ui.text_edit_singleline(&mut s.nc_user);
                            ui.end_row();
                            ui.label(crate::i18n::tr("Mot de passe d'application"));
                            ui.add(egui::TextEdit::singleline(&mut s.nc_password).password(true));
                            ui.end_row();
                            ui.label(crate::i18n::tr("Dossier distant"));
                            ui.text_edit_singleline(&mut s.nc_folder);
                            ui.end_row();
                            ui.label(crate::i18n::tr("Wi-Fi du domicile (SSID)"));
                            ui.horizontal(|ui| {
                                ui.add(egui::TextEdit::singleline(&mut s.home_ssids).hint_text(crate::i18n::tr("Livebox-1234, Freebox-ABC")).desired_width(200.0));
                                if ui.button(crate::i18n::tr("Wi-Fi actuel")).clicked() {
                                    match backup::current_ssid() {
                                        Some(ssid) => {
                                            if !s.home_ssids.split(',').any(|x| x.trim() == ssid) {
                                                if !s.home_ssids.trim().is_empty() {
                                                    s.home_ssids.push_str(", ");
                                                }
                                                s.home_ssids.push_str(&ssid);
                                            }
                                        }
                                        None => self.toast = Some(("Aucun Wi-Fi détecté (connexion filaire ?)".into(), Instant::now())),
                                    }
                                }
                            });
                            ui.end_row();
                            ui.label(crate::i18n::tr("Sauvegarde au plus toutes les (min)"));
                            ui.add(egui::DragValue::new(&mut s.nc_interval_min).range(5..=1440));
                            ui.end_row();
                            ui.label(crate::i18n::tr("Sauvegardes gardées"));
                            ui.add(egui::DragValue::new(&mut s.nc_keep).range(1..=500));
                            ui.end_row();
                        });
                        ui.label(RichText::new(crate::i18n::tr("Créez un mot de passe d'application dans Nextcloud : Paramètres personnels > Sécurité > Appareils et sessions. Sans SSID renseigné, le domicile est détecté dès que le serveur répond. Un PC fixe en filaire teste seulement le serveur.")).color(theme::MUTED()));
                        ui.add_space(10.0);
                        theme::section(ui, "Synchro par Nextcloud (téléphone Android)");
                        ui.checkbox(&mut s.nc_sync, crate::i18n::tr("Échanger aussi les QSO par Nextcloud avec le téléphone et les appareils hors du réseau local"));
                        ui.horizontal(|ui| {
                            ui.label(crate::i18n::tr("Toutes les (min)"));
                            ui.add(egui::DragValue::new(&mut s.nc_sync_min).range(1..=240));
                        });
                        if s.nc_sync && s.sync_key.is_empty() {
                            ui.label(RichText::new(crate::i18n::tr("Renseignez d'abord une clé de synchro (onglet Synchro) : la même que sur le téléphone.")).color(theme::AMBER()));
                        }
                        let cmsg = self.shared.status.lock().unwrap().cloud_msg.clone();
                        if !cmsg.is_empty() {
                            ui.label(crate::i18n::tr(&cmsg));
                        }
                        ui.label(RichText::new(crate::i18n::tr("Utilise le même serveur, le même dossier et la même clé de synchro que le téléphone. Fonctionne même si le PC n'est pas au domicile, dès que le serveur répond.")).color(theme::MUTED()));
                    }
                    3 => {
                        theme::section(ui, "Contrôle du poste");
                        ui.horizontal(|ui| {
                            ui.radio_value(&mut s.rig_backend, "none".to_string(), crate::i18n::tr("Aucun"));
                            ui.radio_value(&mut s.rig_backend, "cat".to_string(), crate::i18n::tr("CAT direct (port série / USB)"));
                            ui.radio_value(&mut s.rig_backend, "rigctld".to_string(), crate::i18n::tr("Hamlib rigctld"));
                            ui.radio_value(&mut s.rig_backend, "remote".to_string(), crate::i18n::tr("Station OndeLog distante"));
                        });
                        ui.add_space(6.0);
                        if s.rig_backend == "cat" {
                            if self.ports_cache.is_empty() {
                                self.ports_cache = cat::list_ports();
                            }
                            egui::Grid::new("g3").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
                                ui.label(crate::i18n::tr("Modèle"));
                                let before = s.cat_model.clone();
                                egui::ComboBox::from_id_salt("model").selected_text(crate::i18n::tr(cat::model(&s.cat_model).name)).width(300.0).show_ui(ui, |ui| {
                                    for m in cat::MODELS {
                                        ui.selectable_value(&mut s.cat_model, m.id.to_string(), crate::i18n::tr(m.name));
                                    }
                                });
                                if before != s.cat_model {
                                    let m = cat::model(&s.cat_model);
                                    s.cat_baud = m.baud;
                                    if m.civ != 0 {
                                        s.cat_civ = m.civ;
                                    }
                                }
                                ui.end_row();
                                ui.label(crate::i18n::tr("Port"));
                                ui.horizontal(|ui| {
                                    let cur = self.ports_cache.iter().find(|(n, _)| *n == s.cat_port).map(|(n, d)| if d.is_empty() { n.clone() } else { format!("{n} — {d}") }).unwrap_or_else(|| s.cat_port.clone());
                                    egui::ComboBox::from_id_salt("port").selected_text(crate::i18n::tr(cur)).width(330.0).show_ui(ui, |ui| {
                                        for (n, d) in &self.ports_cache {
                                            let label = if d.is_empty() { n.clone() } else { format!("{n} — {d}") };
                                            ui.selectable_value(&mut s.cat_port, n.clone(), crate::i18n::tr(label));
                                        }
                                    });
                                    if ui.button("⟳").on_hover_text(crate::i18n::tr("Rechercher les ports")).clicked() {
                                        self.ports_cache = cat::list_ports();
                                    }
                                });
                                ui.end_row();
                                ui.label(crate::i18n::tr("Port (saisie libre)"));
                                ui.text_edit_singleline(&mut s.cat_port);
                                ui.end_row();
                                ui.label(crate::i18n::tr("Vitesse (bauds)"));
                                egui::ComboBox::from_id_salt("baud").selected_text(crate::i18n::tr(s.cat_baud.to_string())).show_ui(ui, |ui| {
                                    for b in [4800u32, 9600, 19200, 38400, 57600, 115200] {
                                        ui.selectable_value(&mut s.cat_baud, b, crate::i18n::tr(b.to_string()));
                                    }
                                });
                                ui.end_row();
                                if cat::model(&s.cat_model).proto == cat::Proto::Icom {
                                    ui.label(crate::i18n::tr("Adresse CI-V (hex)"));
                                    let mut t = format!("{:02X}", s.cat_civ);
                                    if ui.add(egui::TextEdit::singleline(&mut t).desired_width(50.0)).changed() {
                                        if let Ok(v) = u8::from_str_radix(t.trim(), 16) {
                                            s.cat_civ = v;
                                        }
                                    }
                                    ui.end_row();
                                }
                                ui.label(crate::i18n::tr("Marche / arrêt"));
                                ui.vertical(|ui| {
                                    ui.checkbox(&mut s.cat_power_on, crate::i18n::tr("Allumer le poste au lancement d'OndeLog"));
                                    ui.checkbox(&mut s.cat_power_off, crate::i18n::tr("Éteindre le poste à la fermeture d'OndeLog"));
                                    ui.checkbox(&mut s.cat_power_cycle_update, crate::i18n::tr("Lors d'une mise à jour d'OndeLog : éteindre le poste, puis le rallumer au redémarrage"));
                                });
                                ui.end_row();
                                ui.label(crate::i18n::tr("Lignes RTS / DTR"));
                                ui.horizontal(|ui| {
                                    ui.checkbox(&mut s.cat_lines_auto, crate::i18n::tr("Automatique (recommandé)"));
                                    if !s.cat_lines_auto {
                                        ui.checkbox(&mut s.cat_rts, crate::i18n::tr("RTS"));
                                        ui.checkbox(&mut s.cat_dtr, crate::i18n::tr("DTR"));
                                    }
                                });
                                ui.end_row();
                            });
                            ui.add_space(4.0);
                            ui.horizontal_wrapped(|ui| {
                                let (running, result) = self.probe.lock().unwrap().clone();
                                if running {
                                    ui.spinner();
                                    ui.label(crate::i18n::tr("Recherche du poste sur les ports et vitesses…"));
                                } else {
                                    if ui.add(theme::primary("Détecter le poste")).on_hover_text(crate::i18n::tr("Essaie chaque port série à chaque vitesse courante")).clicked() {
                                        let probe = self.probe.clone();
                                        let sh = self.shared.clone();
                                        let (m, civ, auto, rts, dtr, cur) = (s.cat_model.clone(), s.cat_civ, s.cat_lines_auto, s.cat_rts, s.cat_dtr, s.cat_port.clone());
                                        *probe.lock().unwrap() = (true, None);
                                        std::thread::spawn(move || {
                                            sh.cat_pause.store(true, Ordering::SeqCst);
                                            std::thread::sleep(std::time::Duration::from_millis(600));
                                            let r = cat::probe(&m, civ, auto, rts, dtr, Some(cur));
                                            sh.cat_pause.store(false, Ordering::SeqCst);
                                            *probe.lock().unwrap() = (false, Some(r));
                                            sh.ctx.request_repaint();
                                        });
                                    }
                                    match result {
                                        Some(Ok((port, baud, f))) => {
                                            if s.cat_port != port || s.cat_baud != baud {
                                                s.cat_port = port.clone();
                                                s.cat_baud = baud;
                                            }
                                            ui.colored_label(theme::GREEN(), crate::i18n::tr(format!("Poste trouvé sur {port} à {baud} bauds ({f:.4} MHz). Cliquez sur Enregistrer.")));
                                        }
                                        Some(Err(e)) => {
                                            ui.colored_label(theme::RED(), crate::i18n::tr(format!("{e}. Le poste est-il allumé ? Vérifiez le câble, le pilote et le menu CAT du poste.")));
                                        }
                                        None => {}
                                    }
                                }
                            });
                            ui.label(RichText::new(crate::i18n::tr(match cat::model(&s.cat_model).proto {
                                cat::Proto::YaesuNew => "Yaesu (FT-991A, FT-710, FTDX10…) : câble USB direct, pilote Silicon Labs CP210x. Choisissez le port « Enhanced COM Port » (l'autre, « Standard », sert à la manipulation). Menu du poste : CAT RATE = même vitesse qu'ici (38400 conseillé), CAT RTS = ENABLE. Fermez les autres logiciels qui utilisent le port (WSJT-X, CAT Pilot, Hamlib…).",
                                cat::Proto::Icom => "Icom : menu CI-V USB Baud Rate = même vitesse qu'ici (ou Auto), CI-V USB Echo Back = OFF, adresse CI-V identique au poste.",
                                cat::Proto::YaesuOld => "FT-817/818/857/897 : câble CAT (CT-62 ou équivalent), menu CAT RATE = même vitesse qu'ici (4800 ou 9600 en général).",
                                _ => "Kenwood / Elecraft : réglez la même vitesse dans le menu COM/USB du poste.",
                            })).color(theme::MUTED()));
                        } else if s.rig_backend == "rigctld" {
                            egui::Grid::new("g3b").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
                                ui.label(crate::i18n::tr("Hôte"));
                                ui.text_edit_singleline(&mut s.rig_host);
                                ui.end_row();
                                ui.label(crate::i18n::tr("Port"));
                                ui.add(egui::DragValue::new(&mut s.rig_port));
                                ui.end_row();
                            });
                            ui.label(RichText::new(crate::i18n::tr("Pour les postes non listés en CAT direct : lancez rigctld (Hamlib), par exemple rigctld -m 3073 -r COM3.")).color(theme::MUTED()));
                        } else if s.rig_backend == "remote" {
                            ui.label(RichText::new(crate::i18n::tr("Le poste est relié à un autre PC qui fait tourner OndeLog. Adresse, mot de passe et audio : menu Réseau › Accès à distance.")).color(theme::MUTED()));
                            if ui.button(crate::i18n::tr("Ouvrir Réseau › Accès à distance…")).clicked() {
                                self.remote_ui.open = true;
                            }
                        }
                    }
                    4 => {
                        theme::section(ui, "Recherche automatique de l'indicatif");
                        ui.checkbox(&mut s.lookup_enabled, crate::i18n::tr("Remplir nom, prénom, QTH et locator pendant la saisie"));
                        ui.checkbox(&mut s.lookup_photo, crate::i18n::tr("Afficher la photo de la station sous la saisie (QRZ.com : abonnement XML ; HamQTH)"));
                        ui.add_space(4.0);
                        ui.label(crate::i18n::tr("Ordre d'interrogation (le premier qui répond gagne) :"));
                        let mut swap = None;
                        for (i, p) in s.lookup_order.iter().enumerate() {
                            ui.horizontal(|ui| {
                                ui.label(crate::i18n::tr(format!("{}.", i + 1)));
                                ui.label(RichText::new(crate::i18n::tr(match p.as_str() { "qrz" => "QRZ.com", "hamqth" => "HamQTH.com", _ => "QRZCQ.com" })).strong());
                                if i > 0 && ui.small_button("▲").clicked() {
                                    swap = Some(i);
                                }
                            });
                        }
                        if let Some(i) = swap {
                            s.lookup_order.swap(i, i - 1);
                        }
                        ui.add_space(6.0);
                        egui::Grid::new("g4").num_columns(3).spacing([12.0, 8.0]).show(ui, |ui| {
                            ui.label("");
                            ui.label(RichText::new(crate::i18n::tr("Identifiant")).color(theme::MUTED()));
                            ui.label(RichText::new(crate::i18n::tr("Mot de passe")).color(theme::MUTED()));
                            ui.end_row();
                            for (name, u, pw) in [
                                ("QRZ.com", &mut s.qrz_user, &mut s.qrz_password),
                                ("HamQTH.com", &mut s.hamqth_user, &mut s.hamqth_password),
                                ("QRZCQ.com", &mut s.qrzcq_user, &mut s.qrzcq_password),
                            ] {
                                ui.label(crate::i18n::tr(name));
                                ui.add_sized([150.0, 22.0], egui::TextEdit::singleline(u));
                                ui.add_sized([150.0, 22.0], egui::TextEdit::singleline(pw).password(true));
                                ui.end_row();
                            }
                        });
                        ui.add_space(8.0);
                        theme::section(ui, "Programmes d'activation");
                        ui.horizontal(|ui| {
                            ui.label(crate::i18n::tr("Clé API PARC"));
                            ui.add_sized([300.0, 22.0], egui::TextEdit::singleline(&mut s.parc_key).password(true));
                        });
                        ui.label(RichText::new(crate::i18n::tr("La liste des parcs PARC se télécharge avec une clé personnelle, à demander sur parc-community.com (page Contact).")).color(theme::MUTED()));
                        ui.add_space(8.0);
                        ui.label(RichText::new(crate::i18n::tr("QRZ.com : l'accès XML complet nécessite un abonnement XML Data. HamQTH.com : compte gratuit. QRZCQ.com : compte gratuit (certaines données réservées au Premium). Laissez vide un service que vous n'utilisez pas.")).color(theme::MUTED()));
                        ui.label(RichText::new(crate::i18n::tr("Club Log et HRDLog.net ne donnent ni nom, ni QTH, ni locator d'un indicatif : ils se règlent dans l'onglet « QSL en ligne », pour l'envoi des QSO (et le statut « On Air » de HRDLog.net).")).color(theme::MUTED()));
                    }
                    6 => {
                        theme::section(ui, "Lien avec WSJT-X, JTDX, MSHV ou JS8Call");
                        ui.checkbox(&mut s.wsjtx_on, crate::i18n::tr("Recevoir les QSO notés dans WSJT-X et les ajouter au carnet"));
                        egui::Grid::new("g6").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
                            ui.label(crate::i18n::tr("Adresse UDP"));
                            ui.add_sized([160.0, 22.0], egui::TextEdit::singleline(&mut s.wsjtx_addr));
                            ui.end_row();
                            ui.label(crate::i18n::tr("Port UDP"));
                            ui.add(egui::DragValue::new(&mut s.wsjtx_port).range(1024..=65535));
                            ui.end_row();
                        });
                        let m = self.wsjtx.lock().unwrap().msg.clone();
                        if !m.is_empty() {
                            ui.label(RichText::new(crate::i18n::tr(format!("État : {m}"))).color(theme::CYAN()));
                        }
                        ui.add_space(6.0);
                        ui.label(RichText::new(crate::i18n::tr("Dans WSJT-X : Fichier › Paramètres, onglet « Reporting » (Rapports), rubrique « UDP Server » : indiquez la même adresse et le même port (127.0.0.1 et 2237 par défaut). Si JTAlert ou GridTracker utilisent déjà ce port, mettez une adresse de multidiffusion, par exemple 224.0.0.1, dans WSJT-X et ici : chaque programme reçoit alors les messages. Un QSO déjà présent au carnet n'est pas ajouté une seconde fois.")).color(theme::MUTED()));
                        ui.add_space(14.0);
                        theme::section(ui, "Réception des QSO de VarAC et d'autres logiciels");
                        ui.checkbox(&mut s.logrx_on, crate::i18n::tr("Recevoir les QSO envoyés par VarAC, JS8Call, Fldigi… (ADIF, N1MM ou DXKeeper)"));
                        egui::Grid::new("g6b").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
                            ui.label(crate::i18n::tr("Port (UDP et TCP)"));
                            ui.add(egui::DragValue::new(&mut s.logrx_port).range(1024..=65535));
                            ui.end_row();
                        });
                        ui.checkbox(&mut s.logrx_lan, crate::i18n::tr("Accepter aussi les QSO venant d'un autre PC du réseau local"));
                        let (m, last) = {
                            let g = self.logrx.lock().unwrap();
                            (g.msg.clone(), g.last.clone())
                        };
                        if !m.is_empty() {
                            ui.label(RichText::new(crate::i18n::tr(format!("État : {m}"))).color(theme::CYAN()));
                        }
                        if let Some((src, call, at)) = last {
                            ui.label(RichText::new(crate::i18n::tr(format!("Dernier QSO reçu : {call} ({src}, {at})"))).color(theme::GREEN()));
                        }
                        ui.add_space(6.0);
                        ui.label(RichText::new(crate::i18n::tr("Dans VarAC : Settings › Logging, « Send log to » = Log4OM (UDP), IP 127.0.0.1, port 2333 (le même qu'ici), Mode DYNAMIC et Submode VARA HF. Le mode d'emploi (chapitre 21) détaille les réglages.")).color(theme::MUTED()));
                    }
                    7 => qslnet::settings_tab(ui, &mut s, &qslnet::calls_of(&self.qsos)),
                    _ => {
                        theme::section(ui, "Waterfall");
                        ui.checkbox(&mut s.wf_enabled, crate::i18n::tr("Afficher le waterfall de l'audio reçu"));
                        if self.audio_cache.is_empty() {
                            self.audio_cache = audio::input_devices();
                        }
                        egui::Grid::new("g5").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
                            ui.label(crate::i18n::tr("Entrée audio"));
                            ui.horizontal(|ui| {
                                egui::ComboBox::from_id_salt("audio")
                                    .selected_text(crate::i18n::tr(if s.wf_device.is_empty() { "Périphérique par défaut" } else { &s.wf_device }))
                                    .width(300.0)
                                    .show_ui(ui, |ui| {
                                        ui.selectable_value(&mut s.wf_device, String::new(), crate::i18n::tr("Périphérique par défaut"));
                                        for d in &self.audio_cache {
                                            ui.selectable_value(&mut s.wf_device, d.clone(), crate::i18n::tr(d));
                                        }
                                    });
                                if ui.button("⟳").clicked() {
                                    self.audio_cache = audio::input_devices();
                                }
                            });
                            ui.end_row();
                            ui.label(crate::i18n::tr("Largeur affichée (Hz)"));
                            ui.add(egui::Slider::new(&mut s.wf_max_hz, 1000.0..=6000.0).step_by(500.0));
                            ui.end_row();
                        });
                        ui.label(RichText::new(crate::i18n::tr("Choisissez le codec audio USB du poste (« USB Audio CODEC » sur Icom / Yaesu / Kenwood) ou l'entrée de la carte son reliée à la sortie audio du récepteur.")).color(theme::MUTED()));
                    }
                });
                ui.separator();
                ui.horizontal(|ui| {
                    if ui.add(theme::primary("Enregistrer")).clicked() {
                        let old_port = self.shared.settings().sync_port;
                        s.save();
                        *self.shared.settings.write().unwrap() = s.clone();
                        self.shared.local_change.store(true, Ordering::SeqCst);
                        if s.nc_enabled {
                            self.shared.backup_now.store(true, Ordering::SeqCst);
                        }
                        self.lookup_requested.clear();
                        self.lookup.results.lock().unwrap().retain(|_, v| v.is_ok());
                        self.toast(if old_port != s.sync_port {
                            "Paramètres enregistrés. Redémarrez OndeLog pour appliquer le nouveau port."
                        } else {
                            "Paramètres enregistrés"
                        });
                        keep = false;
                    }
                    if ui.button(crate::i18n::tr("Annuler")).clicked() {
                        i18n::set_lang(&self.shared.settings().lang);
                        keep = false;
                    }
                });
            });
            if keep {
                self.settings_win = Some(s);
            }
        }
    }
}

fn qsl_combo(
    ui: &mut egui::Ui,
    q: &mut Qso,
    field: &str,
    date_field: &str,
    values: &[(&str, &str)],
) {
    let cur = ex(q, field).to_string();
    let label = values
        .iter()
        .find(|(v, _)| *v == cur)
        .map(|(_, l)| *l)
        .unwrap_or(cur.as_str())
        .to_string();
    let mut v = cur.clone();
    egui::ComboBox::from_id_salt(field)
        .selected_text(crate::i18n::tr(label))
        .width(74.0)
        .show_ui(ui, |ui| {
            for (val, l) in values {
                ui.selectable_value(&mut v, val.to_string(), crate::i18n::tr(*l));
            }
        });
    if v != cur {
        set_ex(q, field, &v);
        if v == "Y" && !date_field.is_empty() && ex(q, date_field).is_empty() {
            set_ex(q, date_field, &today());
        }
    }
}

fn date_edit(ui: &mut egui::Ui, q: &mut Qso, field: &str) {
    let mut v = ex(q, field).to_string();
    if ui
        .add(
            egui::TextEdit::singleline(&mut v)
                .hint_text(crate::i18n::tr("AAAAMMJJ"))
                .desired_width(72.0),
        )
        .changed()
    {
        set_ex(q, field, v.trim());
    }
}

fn fmt_freq(mhz: f64) -> String {
    let hz = (mhz * 1e6).round() as u64;
    format!(
        "{}.{:03}.{:03}",
        hz / 1_000_000,
        (hz / 1000) % 1000,
        hz % 1000
    )
}

fn swr_frac(v: f32) -> f32 {
    let pts = [
        (1.0, 0.0),
        (1.5, 0.25),
        (2.0, 0.45),
        (3.0, 0.7),
        (5.0, 0.9),
        (10.0, 1.0),
    ];
    for w in pts.windows(2) {
        let ((x0, y0), (x1, y1)) = (w[0], w[1]);
        if v <= x1 {
            return (y0 + (v.max(1.0) - x0) * (y1 - y0) / (x1 - x0)).clamp(0.0, 1.0);
        }
    }
    1.0
}

/// Pastille cliquable (bande, mode)
fn pill_button(ui: &mut egui::Ui, text: &str, color: Color32) -> egui::Response {
    // aspect graphite : étiquette encadrée, texte de la couleur du cadre (comme sur une façade)
    let (txt, fill, r) = if theme::graphite() && !theme::sun() { (color, theme::INSET(), 4) } else { (theme::tint(Color32::WHITE), color.gamma_multiply(0.25), 10) };
    ui.add(
        egui::Button::new(RichText::new(crate::i18n::tr(text)).small().strong().color(txt))
            .fill(fill)
            .stroke(egui::Stroke::new(1.2_f32, color))
            .corner_radius(egui::CornerRadius::same(r))
            .min_size(egui::vec2(0.0, 20.0)),
    )
    .on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn pill(ui: &mut egui::Ui, text: &str, color: Color32) -> egui::Response {
    let (txt, fill, r) = if theme::graphite() && !theme::sun() { (color, theme::INSET(), 4) } else { (theme::tint(Color32::WHITE), color.gamma_multiply(0.25), 10) };
    egui::Frame::default()
        .fill(fill)
        .stroke(egui::Stroke::new(1.2_f32, color))
        .corner_radius(egui::CornerRadius::same(r))
        .inner_margin(egui::Margin::symmetric(8, 1))
        .show(ui, |ui| {
            ui.label(RichText::new(crate::i18n::tr(text)).small().strong().color(txt));
        })
        .response
}


/// Barre du plan de bandes IARU R1 : segments colorés, repère sur la fréquence, nature du segment
fn band_plan_bar(ui: &mut egui::Ui, freq_mhz: f64, tx: bool) -> Option<f64> {
    let hz = (freq_mhz * 1e6).round() as u64;
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, 8.0), egui::Sense::click());
    let mut qsy = None;
    let p = ui.painter_at(rect.expand(2.0));
    let rgb = |c: [u8; 3]| Color32::from_rgb(c[0], c[1], c[2]);
    match bandplan::band_at(hz) {
        Some((_, lo, hi)) => {
            let span = (hi - lo) as f32;
            for &(slo, shi, k) in bandplan::segments() {
                if shi <= lo || slo >= hi {
                    continue;
                }
                let x0 = rect.left() + (slo.max(lo) - lo) as f32 / span * w;
                let x1 = rect.left() + (shi.min(hi) - lo) as f32 / span * w;
                p.rect_filled(
                    egui::Rect::from_min_max(
                        egui::pos2(x0, rect.top()),
                        egui::pos2(x1.max(x0 + 1.0), rect.bottom()),
                    ),
                    0.0,
                    rgb(bandplan::kind(k).1),
                );
            }
            if resp.clicked() {
                if let Some(p) = resp.interact_pointer_pos() {
                    let f =
                        lo as f64 + ((p.x - rect.left()) / w).clamp(0.0, 1.0) as f64 * span as f64;
                    // arrondi à 500 Hz
                    qsy = Some((f / 500.0).round() * 500.0 / 1e6);
                }
            }
            let x = rect.left() + (hz - lo) as f32 / span * w;
            p.line_segment(
                [
                    egui::pos2(x, rect.top() - 2.0),
                    egui::pos2(x, rect.bottom() + 2.0),
                ],
                egui::Stroke::new(2.5_f32, if tx { theme::RED() } else { theme::tint(Color32::WHITE) }),
            );
            if let Some((txt, col)) = bandplan::describe(hz) {
                let c = rgb(col);
                let light = Color32::from_rgb(
                    c.r().saturating_add(70),
                    c.g().saturating_add(70),
                    c.b().saturating_add(70),
                );
                ui.label(RichText::new(crate::i18n::tr(txt)).size(11.0).color(light));
            }
        }
        None => {
            p.rect_filled(rect, 2.0, theme::tint(Color32::from_rgb(58, 11, 8)));
            ui.label(
                RichText::new(crate::i18n::tr(format!(
                    "⚠ Hors des bandes amateurs (Région {})",
                    bandplan::region()
                )))
                .size(11.0)
                .color(theme::RED()),
            );
        }
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(crate::i18n::tr(format!(
            "Plan de bandes IARU Région {}, à titre indicatif. Cliquez pour y placer le poste.",
            bandplan::region()
        )));
    qsy
}

/// Fréquence proposée en arrivant sur une bande sans mémoire (MHz, mode)
const QSY_BANDS: &[(&str, (f64, &str))] = &[
    ("160m", (1.840, "LSB")),
    ("80m", (3.700, "LSB")),
    ("60m", (5.357, "PKTUSB")),
    ("40m", (7.100, "LSB")),
    ("30m", (10.136, "PKTUSB")),
    ("20m", (14.200, "USB")),
    ("17m", (18.130, "USB")),
    ("15m", (21.250, "USB")),
    ("12m", (24.950, "USB")),
    ("10m", (28.500, "USB")),
    ("6m", (50.150, "USB")),
    ("2m", (144.300, "USB")),
    ("1.25m", (222.100, "USB")),
    ("70cm", (432.200, "USB")),
    ("33cm", (903.100, "USB")),
];

/// Fréquence d'arrivée par défaut sur une bande, adaptée à la région IARU active
fn qsy_default(band: &str) -> Option<(f64, String)> {
    let r = bandplan::region();
    let special = match (r, band) {
        (2, "160m") => Some((1.900, "LSB")),
        (2, "80m") => Some((3.850, "LSB")),
        (2, "40m") => Some((7.200, "LSB")),
        (2, "2m") => Some((144.200, "USB")),
        (2, "70cm") => Some((432.100, "USB")),
        (2, "1.25m") => Some((222.100, "USB")),
        (2, "33cm") => Some((903.100, "USB")),
        (3, "40m") => Some((7.100, "LSB")),
        (3, "2m") => Some((144.200, "USB")),
        _ => None,
    };
    special
        .or_else(|| QSY_BANDS.iter().find(|(b, _)| *b == band).map(|(_, x)| *x))
        .map(|(f, m)| (f, m.to_string()))
}

/// "14.074" ou "14,074" (MHz), "14074" ou "439000" (kHz), "14074000" (Hz), "14.074.000" -> MHz
fn parse_freq_input(s: &str) -> Option<f64> {
    let t: String = s.trim().replace(' ', "");
    let dotted = t.matches('.').count() == 1 || t.matches(',').count() == 1;
    let t = if t.matches('.').count() > 1 {
        t.replace('.', "")
    } else {
        t.replace(',', ".")
    };
    let v: f64 = t.parse().ok()?;
    let mhz = if dotted {
        if v < 1000.0 || bands::band_for(v).is_some() {
            v
        } else {
            v / 1000.0
        }
    } else if v < 1000.0 {
        v
    } else if v < 10_000_000.0 {
        v / 1000.0
    } else {
        v / 1e6
    };
    (mhz > 0.0 && mhz < 11_000.0).then_some(mhz)
}

fn draw_flag(ui: &mut egui::Ui, flags: (egui::TextureId, egui::Vec2), slot: i32, h: f32) {
    if let Some(uv) = dxcc::flag_uv(slot, flags.1.x, flags.1.y) {
        ui.add(
            egui::Image::new(egui::load::SizedTexture::new(
                flags.0,
                egui::vec2(h * 4.0 / 3.0, h),
            ))
            .uv(uv)
            .corner_radius(2.0),
        );
    } else {
        ui.add_space(h * 4.0 / 3.0 + ui.spacing().item_spacing.x);
    }
}

impl eframe::App for App {
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        cat::power_off(&self.shared);
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let report = self.shared.status.lock().unwrap().sync_report.take();
        if let Some(r) = report {
            self.toast = Some((r, Instant::now()));
        }
        if self.shared.data_version.load(Ordering::SeqCst) != self.seen_version {
            self.reload();
        }
        let cfg = self.shared.settings();
        self.region_check(ctx);
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::F11)) {
            self.set_terrain(ctx, !cfg.terrain);
            return;
        }
        self.fit_window(ctx, &cfg);
        theme::set_screen(ctx.screen_rect());
        self.crash_window(ctx);
        self.battery_check(ctx);
        self.gps_tick();
        self.gps_window(ctx);
        self.autospot_window(ctx);
        self.prep_window(ctx);
        if cfg.terrain {
            // mode terrain : ni menu, ni liste, ni panneau station ; les fenêtres ouvertes restent utilisables
            self.entry_panel(ctx);
            self.prop_check(ctx);
            self.prop_windows(ctx);
            self.windows(ctx);
            self.spots_window(ctx);
            self.dxalert_tick(ctx);
            self.dxalert_windows(ctx);
            self.bigmap_viewport(ctx);
            self.wsjtx_poll();
            ctx.request_repaint_after(std::time::Duration::from_millis(1000));
            return;
        }
        self.menu(ctx);
        self.status_bar(ctx);
        if !(cfg.show_station_panel && !cfg.compact) {
            // sinon l'opération en cours est dans le bandeau de la façade
            self.op_header(ctx);
        }
        if cfg.show_station_panel && !cfg.compact {
            self.station_panel(ctx);
        }
        // la liste latérale des opérations est retirée (à sa demande) : menu Opération › Choisir l'opération active
        self.entry_panel(ctx);
        if cfg.compact {
            self.compact_panel(ctx);
        } else {
            self.log_table(ctx);
        }
        self.prop_check(ctx);
        self.prop_windows(ctx);
        self.windows(ctx);
        self.ops_windows(ctx);
        self.spots_window(ctx);
        self.dxalert_tick(ctx);
        self.dxalert_windows(ctx);
        self.bigmap_viewport(ctx);
        self.cw_window(ctx);
        self.mem_window(ctx);
        self.dig_window(ctx);
        self.kbd_window(ctx);
        self.vara_window(ctx);
        self.sstv_window(ctx);
        self.carte_window(ctx);
        self.wsjtx_poll();
        self.voice_window(ctx);
        self.rotor_window(ctx);
        self.sat_window(ctx);
        self.remote_window(ctx);
        self.rig_poll(ctx);
        self.rig_window(ctx);
        self.import_window(ctx);
        self.batch_window(ctx);
        // essai : ONDELOG_IMPORT=fichier.adi lance l'import au démarrage
        static IMPORT_ENV: std::sync::Once = std::sync::Once::new();
        IMPORT_ENV.call_once(|| {
            if let Some(p) = std::env::var_os("ONDELOG_IMPORT") {
                if let Ok(b) = std::fs::read(&p) {
                    self.import_start(&String::from_utf8_lossy(&b), &std::path::Path::new(&p).display().to_string());
                }
            }
        });
        // fichier ADIF déposé sur la fenêtre : même import, avec contrôle des doublons
        let dropped: Vec<egui::DroppedFile> = ctx.input(|i| i.raw.dropped_files.clone());
        for f in dropped {
            let Some(p) = f.path else { continue };
            let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
            if (ext == "adi" || ext == "adif") && self.import_plan.is_none() {
                if let Ok(b) = std::fs::read(&p) {
                    let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                    self.import_start(&String::from_utf8_lossy(&b), &name);
                }
            }
        }
        self.txaudio_window(ctx);
        // horloge : un rafraîchissement par seconde suffit (pas de consommation CPU inutile)
        ctx.request_repaint_after(std::time::Duration::from_millis(1000));
    }
}

#[cfg(test)]
mod ui_tests {
    #[test]
    fn freq_input() {
        let p = |s: &str| super::parse_freq_input(s).map(|v| (v * 1e6).round() as u64);
        assert_eq!(p("14.074"), Some(14_074_000));
        assert_eq!(p("14,0745"), Some(14_074_500));
        assert_eq!(p("14074"), Some(14_074_000));
        assert_eq!(p("439000"), Some(439_000_000));
        assert_eq!(p("14074000"), Some(14_074_000));
        assert_eq!(p("14.074.000"), Some(14_074_000));
        assert_eq!(p("1296.2"), Some(1_296_200_000));
        assert_eq!(p("3650.5"), Some(3_650_500));
        assert_eq!(p("144"), Some(144_000_000));
        assert_eq!(p("abc"), None);
    }
}

impl App {
    /// Au démarrage : fenêtre agrandie à l'écran du PC, et jamais plus grande que lui
    /// (certains gestionnaires de fenêtres Linux ignorent la demande d'agrandissement au lancement)
    fn fit_window(&mut self, ctx: &egui::Context, cfg: &settings::Settings) {
        if self.fit_frames > 60 || cfg.compact || cfg.terrain {
            return;
        }
        self.fit_frames += 1;
        if self.fit_frames != 8 && self.fit_frames != 40 {
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
            return;
        }
        let (mon, outer, maxi) = ctx.input(|i| (i.viewport().monitor_size, i.viewport().outer_rect, i.viewport().maximized));
        if let (Some(m), Some(o)) = (mon, outer) {
            if m.x > 100.0 && m.y > 100.0 && (o.width() > m.x + 2.0 || o.height() > m.y + 2.0 || o.left() < -2.0 || o.top() < -2.0) {
                // trop grande pour l'écran : on la ramène dans l'écran (barre des tâches comprise)
                ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(egui::pos2(0.0, 0.0)));
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(m.x - 10.0, m.y - 90.0)));
            }
        }
        if maxi == Some(false) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(true));
        }
    }

    /// Après un plantage : sa cause, à copier et à envoyer
    fn crash_window(&mut self, ctx: &egui::Context) {
        let Some(t) = self.crash.clone() else { return };
        let mut open = true;
        let mut close = false;
        egui::Window::new(crate::i18n::tr("⚠ OndeLog s'est fermé brusquement"))
            .open(&mut open)
            .default_size([640.0, 360.0])
            .show(ctx, |ui| {
                ui.label(crate::i18n::tr("La dernière fois, OndeLog s'est arrêté à cause d'une erreur. Votre carnet n'est pas touché. Copiez ce rapport et envoyez-le pour que l'erreur soit corrigée."));
                ui.horizontal(|ui| {
                    if ui.button(crate::i18n::tr("📋 Copier le rapport")).clicked() {
                        ui.ctx().copy_text(t.clone());
                    }
                    if ui.button(crate::i18n::tr("Fermer")).clicked() {
                        close = true;
                    }
                });
                egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                    ui.label(RichText::new(t.lines().take(40).collect::<Vec<_>>().join("\n")).monospace().small());
                });
            });
        if !open || close {
            self.crash = None;
        }
    }
}

/// Fichier où un plantage est décrit, montré au démarrage suivant
fn crash_file() -> std::path::PathBuf {
    settings::data_dir().join("plantage.txt")
}

fn main() -> eframe::Result {
    // un plantage ferme le logiciel (panic = abort) : on en garde la cause pour la montrer au démarrage suivant
    std::panic::set_hook(Box::new(|info| {
        let bt = std::backtrace::Backtrace::force_capture();
        let thread = std::thread::current().name().unwrap_or("?").to_string();
        let t = format!(
            "OndeLog {} — {} UTC — fil « {thread} »\n{info}\n\n{bt}\n",
            updater::VERSION,
            chrono::Utc::now().format("%Y-%m-%d %H:%M:%S")
        );
        let _ = std::fs::write(crash_file(), &t);
        eprintln!("{t}");
    }));
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--version") {
        println!("OndeLog {}", updater::VERSION);
        return Ok(());
    }
    let settings = Settings::load();
    // Import en ligne de commande : ondelog --import carnet.adi  (pratique pour reprendre un carnet existant)
    // ondelog --import-refs POTA all_parks_ext.csv : charge une liste de références déjà téléchargée
    if let Some(i) = args.iter().position(|a| a == "--import-refs") {
        let (prog, path) = (
            args.get(i + 1).expect("programme"),
            args.get(i + 2).expect("fichier"),
        );
        let raw = std::fs::read(path).expect("fichier illisible");
        let rows = match refs::program(prog) {
            Some(p) if !p.url.is_empty() && p.key != "PARC" => {
                refs::parse_program(prog, &String::from_utf8_lossy(&raw))
            }
            Some(_) => refs::parse_user_csv(prog, &raw),
            None => panic!("programme inconnu : {prog}"),
        };
        let n = refs::RefDb::open()
            .expect("base")
            .replace(prog, rows.into_iter())
            .expect("enregistrement");
        println!("{prog} : {n} références");
        return Ok(());
    }
    if let Some(i) = args.iter().position(|a| a == "--import") {
        let path = args
            .get(i + 1)
            .expect("usage : ondelog --import fichier.adi");
        let text =
            String::from_utf8_lossy(&std::fs::read(path).expect("fichier illisible")).to_string();
        let mut db = Db::open(&db::db_path()).expect("base");
        let existing = db.all_active();
        let plan = import_ui::analyse(&existing, &settings.device_id, &text, path);
        let n = db.merge_many(&plan.to_write()).expect("import");
        let d = plan.dups.len();
        println!("{n} QSO importés, {d} doublons ignorés");
        return Ok(());
    }
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("OndeLog — carnet de trafic")
            .with_inner_size(if settings.compact { [900.0, 640.0] } else { [1280.0, 760.0] })
            // s'ouvre à la taille de l'écran du PC (la mise en page suit la largeur et la hauteur)
            .with_maximized(!settings.compact)
            .with_min_inner_size([900.0, 500.0])
            .with_icon(
                image::load_from_memory(ICON_PNG)
                    .map(|i| {
                        let i = i.to_rgba8();
                        egui::IconData {
                            width: i.width(),
                            height: i.height(),
                            rgba: i.into_raw(),
                        }
                    })
                    .unwrap_or_default(),
            ),
        ..Default::default()
    };
    eframe::run_native(
        "OndeLog",
        options,
        Box::new(|cc| Ok(Box::new(App::new(cc, settings)))),
    )
}

//! QSL en ligne : envoi à LoTW (par TQSL), eQSL, Club Log, QRZ Logbook, HRDLog.net, HamQTH et QRZCQ, et téléchargement des confirmations LoTW / eQSL.
//! Les échanges réseau tournent dans un fil à part ; le résultat revient par `Job`.
use crate::db::Qso;
use crate::settings::Settings;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Service {
    Lotw,
    Eqsl,
    Clublog,
    Qrz,
    Hrdlog,
    Hamqth,
    Qrzcq,
}

pub const ALL: [Service; 7] = [Service::Qrz, Service::Lotw, Service::Eqsl, Service::Clublog, Service::Hrdlog, Service::Hamqth, Service::Qrzcq];

impl Service {
    pub fn name(self) -> &'static str {
        match self {
            Service::Lotw => "LoTW",
            Service::Eqsl => "eQSL",
            Service::Clublog => "Club Log",
            Service::Qrz => "QRZ Logbook",
            Service::Hrdlog => "HRDLog.net",
            Service::Hamqth => "HamQTH",
            Service::Qrzcq => "QRZCQ",
        }
    }
    /// champs ADIF « envoyé » (statut, date)
    pub fn sent_fields(self) -> (&'static str, &'static str) {
        match self {
            Service::Lotw => ("LOTW_QSL_SENT", "LOTW_QSLSDATE"),
            Service::Eqsl => ("EQSL_QSL_SENT", "EQSL_QSLSDATE"),
            Service::Clublog => ("CLUBLOG_QSO_UPLOAD_STATUS", "CLUBLOG_QSO_UPLOAD_DATE"),
            Service::Qrz => ("QRZCOM_QSO_UPLOAD_STATUS", "QRZCOM_QSO_UPLOAD_DATE"),
            Service::Hrdlog => ("HRDLOG_QSO_UPLOAD_STATUS", "HRDLOG_QSO_UPLOAD_DATE"),
            Service::Hamqth => ("HAMQTH_QSO_UPLOAD_STATUS", "HAMQTH_QSO_UPLOAD_DATE"),
            // pas de champ ADIF officiel pour QRZCQ
            Service::Qrzcq => ("APP_ONDELOG_QRZCQ_STATUS", "APP_ONDELOG_QRZCQ_DATE"),
        }
    }
    /// clé de `Settings::auto_since`
    pub fn key(self) -> &'static str {
        match self {
            Service::Lotw => "lotw",
            Service::Eqsl => "eqsl",
            Service::Clublog => "clublog",
            Service::Qrz => "qrz",
            Service::Hrdlog => "hrdlog",
            Service::Hamqth => "hamqth",
            Service::Qrzcq => "qrzcq",
        }
    }
    /// envoi automatique activé sur ce PC
    pub fn auto(self, s: &Settings) -> bool {
        match self {
            Service::Lotw => s.auto_lotw,
            Service::Eqsl => s.auto_eqsl,
            Service::Clublog => s.auto_clublog,
            Service::Qrz => s.auto_qrz,
            Service::Hrdlog => s.auto_hrdlog,
            Service::Hamqth => s.auto_hamqth,
            Service::Qrzcq => s.auto_qrzcq,
        }
    }
    fn auto_mut(self, s: &mut Settings) -> &mut bool {
        match self {
            Service::Lotw => &mut s.auto_lotw,
            Service::Eqsl => &mut s.auto_eqsl,
            Service::Clublog => &mut s.auto_clublog,
            Service::Qrz => &mut s.auto_qrz,
            Service::Hrdlog => &mut s.auto_hrdlog,
            Service::Hamqth => &mut s.auto_hamqth,
            Service::Qrzcq => &mut s.auto_qrzcq,
        }
    }
    /// réglages minimaux présents pour ce service
    pub fn configured(self, s: &Settings) -> bool {
        match self {
            Service::Lotw => !s.tqsl_location.trim().is_empty(),
            Service::Eqsl => !s.eqsl_user.trim().is_empty() && !s.eqsl_password.is_empty(),
            Service::Clublog => !s.clublog_token.trim().is_empty() && !s.clublog_call.trim().is_empty(),
            Service::Qrz => !s.qrz_logbook_key.trim().is_empty(),
            Service::Hrdlog => !s.hrdlog_call.trim().is_empty() && !s.hrdlog_code.trim().is_empty(),
            Service::Hamqth => !s.hamqth_user.trim().is_empty() && !s.hamqth_password.is_empty(),
            Service::Qrzcq => !s.qrzcq_key.trim().is_empty(),
        }
    }
}

/// Compte QSL d'un indicatif autre que le principal (F4XXX/P, FR/F4XXX/P…). Un champ vide = service non utilisé.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Account {
    pub call: String,
    pub tqsl_location: String,
    pub eqsl_password: String,
    pub eqsl_nick: String,
    pub eqsl_since: String,
    /// le compte Club Log principal (même jeton) a un journal à cet indicatif
    pub clublog: bool,
    pub qrz_key: String,
    pub hrdlog_code: String,
    /// le compte HamQTH principal gère aussi le carnet de cet indicatif
    pub hamqth: bool,
    pub qrzcq_key: String,
}

/// Les comptes sont écrits dans settings.json en un seul texte, que vault.rs chiffre comme un mot de passe
pub mod accounts_text {
    use super::Account;
    use serde::{Deserialize, Deserializer, Serializer};
    pub fn serialize<S: Serializer>(v: &[Account], s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&if v.is_empty() { String::new() } else { serde_json::to_string(v).unwrap_or_default() })
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<Account>, D::Error> {
        Ok(serde_json::from_str(&String::deserialize(d)?).unwrap_or_default())
    }
}

/// Indicatif exact utilisé pour ce QSO ; vide s'il n'est pas noté
pub fn station(q: &Qso) -> String {
    q.station_callsign.trim().to_uppercase()
}

fn same_call(a: &str, b: &str) -> bool {
    a.trim().eq_ignore_ascii_case(b.trim())
}

/// QSO regroupés par indicatif exact, dans l'ordre alphabétique
pub fn by_station(qsos: &[Qso]) -> BTreeMap<String, Vec<Qso>> {
    let mut m: BTreeMap<String, Vec<Qso>> = BTreeMap::new();
    for q in qsos {
        m.entry(station(q)).or_default().push(q.clone());
    }
    m
}

/// Indicatifs utilisés dans le carnet et nombre de QSO
pub fn calls_of(qsos: &[Qso]) -> Vec<(String, usize)> {
    let mut v: Vec<(String, usize)> = vec![];
    for q in qsos.iter().filter(|q| !q.deleted && !q.station_callsign.trim().is_empty()) {
        match v.iter_mut().find(|x| same_call(&x.0, &q.station_callsign)) {
            Some(x) => x.1 += 1,
            None => v.push((station(q), 1)),
        }
    }
    v.sort();
    v
}

/// « qsl.adi » → « qsl-FR_F4XXX_P.adi », sans écraser un fichier existant
pub fn file_for_call(base: &std::path::Path, call: &str) -> std::path::PathBuf {
    let stem = base.file_stem().unwrap_or_default().to_string_lossy().to_string();
    let call: String = if call.is_empty() { "sans-indicatif".into() } else { call.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect() };
    let mut p = base.with_file_name(format!("{stem}-{call}.adi"));
    let mut n = 2;
    while p.exists() {
        p = base.with_file_name(format!("{stem}-{call} ({n}).adi"));
        n += 1;
    }
    p
}

/// Indicatif des comptes principaux ; à défaut, celui que donnent les identifiants (LoTW, eQSL… s'ouvrent à son indicatif)
pub fn main_call(s: &Settings) -> String {
    let is_call = |c: &&String| c.chars().any(|x| x.is_ascii_digit()) && c.chars().any(|x| x.is_ascii_alphabetic()) && c.chars().all(|x| x.is_ascii_alphanumeric() || x == '/');
    [&s.qsl_call, &s.lotw_user, &s.eqsl_user, &s.hrdlog_call, &s.clublog_call, &s.hamqth_user, &s.qrzcq_user].map(|c| c.trim().to_uppercase()).iter().find(is_call).cloned().unwrap_or_default()
}

/// Réglages à utiliser pour les QSO faits sous cet indicatif exact ; None = pas de compte pour lui
pub fn settings_for(s: &Settings, call: &str) -> Option<Settings> {
    if call.trim().is_empty() {
        return None;
    }
    if same_call(&main_call(s), call) {
        return Some(s.clone());
    }
    let a = s.qsl_accounts.iter().find(|a| same_call(&a.call, call))?;
    let call = a.call.trim().to_uppercase();
    let only = |on: bool| if on { call.clone() } else { String::new() };
    let mut c = s.clone();
    c.tqsl_location = a.tqsl_location.clone();
    c.eqsl_user = only(!a.eqsl_password.is_empty());
    c.eqsl_password = a.eqsl_password.clone();
    c.eqsl_nick = a.eqsl_nick.clone();
    c.eqsl_since = a.eqsl_since.clone();
    c.clublog_call = only(a.clublog);
    c.qrz_logbook_key = a.qrz_key.clone();
    c.hrdlog_call = only(!a.hrdlog_code.is_empty());
    c.hrdlog_code = a.hrdlog_code.clone();
    if !a.hamqth {
        c.hamqth_user.clear();
    }
    c.qrzcq_key = a.qrzcq_key.clone();
    c.qsl_call = call;
    Some(c)
}

/// Autre indicatif auquel est ouvert le compte principal de ce service : les QSO y partiraient sous le mauvais indicatif
pub fn other_owner(svc: Service, s: &Settings) -> Option<String> {
    let owner = match svc {
        Service::Eqsl => &s.eqsl_user,
        Service::Clublog => &s.clublog_call,
        Service::Hrdlog => &s.hrdlog_call,
        // HamQTH et QRZCQ : l'indicatif du QSO est donné avec chaque envoi, le site refuse s'il n'est pas à ce compte
        Service::Lotw | Service::Qrz | Service::Hamqth | Service::Qrzcq => return None,
    };
    (!owner.trim().is_empty() && !same_call(owner, &main_call(s))).then(|| owner.trim().to_uppercase())
}

/// Le service a un compte à cet indicatif exact
fn ready(svc: Service, s: &Settings, call: &str) -> bool {
    settings_for(s, call).is_some_and(|c| svc.configured(&c) && other_owner(svc, &c).is_none())
}

/// Indicatifs pour lesquels ce service a un compte complet
pub fn ready_calls(svc: Service, s: &Settings) -> Vec<String> {
    let mut v = vec![main_call(s)];
    v.extend(s.qsl_accounts.iter().map(|a| a.call.trim().to_uppercase()));
    v.retain(|c| ready(svc, s, c));
    v
}

pub fn no_account(svc: Service, call: &str, n: usize) -> String {
    if call.is_empty() {
        format!("{n} QSO sans indicatif de station : non envoyés, à compléter dans le carnet")
    } else {
        format!("{call} : {n} QSO non envoyés, pas de compte {} à cet indicatif", svc.name())
    }
}

pub enum Outcome {
    /// envoi réussi de ces QSO (uuid) ; si la liste est partielle, le message dit pourquoi
    Sent(Service, Vec<String>, String),

    /// confirmations téléchargées, et indicatifs des comptes lus sans erreur
    Confirmations(Service, Vec<BTreeMap<String, String>>, String, Vec<String>),
    Error(Service, String),
}

/// Travail en cours et résultats à appliquer
#[derive(Clone, Default)]
pub struct Job {
    pub running: Arc<Mutex<Option<String>>>,
    pub done: Arc<Mutex<Vec<Outcome>>>,
}

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(120))
        .user_agent(crate::lookup::AGENT)
        .build()
}

/// Erreur réseau à montrer à l'écran, sans l'adresse demandée : LoTW et eQSL y mettent l'identifiant et le mot de passe
pub fn net_err(e: ureq::Error) -> String {
    match e {
        ureq::Error::Status(c, _) => format!("le serveur a répondu {c}"),
        ureq::Error::Transport(t) => match t.message() {
            Some(m) => format!("{} ({m})", t.kind()),
            None => t.kind().to_string(),
        },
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

/// Corps multipart/form-data : champs texte + un fichier
fn multipart(fields: &[(&str, &str)], file_field: &str, file_name: &str, data: &[u8]) -> (String, Vec<u8>) {
    let boundary = format!("----OndeLog{}", chrono::Utc::now().timestamp_micros());
    let mut b = vec![];
    for (k, v) in fields {
        b.extend_from_slice(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{k}\"\r\n\r\n{v}\r\n").as_bytes());
    }
    b.extend_from_slice(
        format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{file_field}\"; filename=\"{file_name}\"\r\nContent-Type: application/octet-stream\r\n\r\n").as_bytes(),
    );
    b.extend_from_slice(data);
    b.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    (format!("multipart/form-data; boundary={boundary}"), b)
}

fn post_multipart(url: &str, fields: &[(&str, &str)], file_field: &str, adif: &str) -> Result<String, String> {
    let (ct, body) = multipart(fields, file_field, "ondelog.adi", adif.as_bytes());
    match agent().post(url).set("Content-Type", &ct).send_bytes(&body) {
        Ok(r) => r.into_string().map_err(|e| e.to_string()),
        Err(ureq::Error::Status(code, r)) => Err(format!("{code} {}", r.into_string().unwrap_or_default().trim())),
        Err(e) => Err(net_err(e)),
    }
}

fn strip_html(s: &str) -> String {
    let mut out = String::new();
    let mut tag = false;
    for c in s.chars() {
        match c {
            '<' => tag = true,
            '>' => {
                tag = false;
                out.push(' ');
            }
            _ if !tag => out.push(c),
            _ => {}
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Réponse d'eQSL à un envoi : « Result: 3 out of 3 records added », ou l'erreur
pub fn eqsl_result(html: &str) -> Result<String, String> {
    let t = strip_html(html);
    if let Some(p) = t.find("Result:") {
        let r = t[p..].chars().take(120).collect::<String>();
        let r = r.split(" Warning").next().unwrap_or(&r).trim().to_string();
        if t.contains("Error:") && r.contains(" 0 out of") {
            let e = t[t.find("Error:").unwrap()..].chars().take(160).collect::<String>();
            return Err(e);
        }
        return Ok(r);
    }
    if let Some(p) = t.find("Error:") {
        return Err(t[p..].chars().take(160).collect());
    }
    Err("réponse inattendue d'eQSL".into())
}

pub fn eqsl_upload(cfg: &Settings, adif: &str) -> Result<String, String> {
    if cfg.eqsl_user.trim().is_empty() {
        return Err("identifiant eQSL non renseigné (Paramètres › QSL en ligne)".into());
    }
    let html = post_multipart(
        "https://www.eqsl.cc/qslcard/ImportADIF.cfm",
        &[("EQSL_USER", cfg.eqsl_user.trim()), ("EQSL_PSWD", &cfg.eqsl_password)],
        "Filename",
        adif,
    )?;
    eqsl_result(&html)
}

/// Lien du fichier ADIF dans la page DownloadInBox d'eQSL
pub fn eqsl_link(html: &str) -> Option<String> {
    let l = html.to_lowercase();
    let p = l.find(".adi\"")?;
    let start = l[..p].rfind('"')? + 1;
    let path = html[start..p + 4].replace('\\', "/");
    let path = path.trim_start_matches("..").trim_start_matches('/').to_string();
    Some(if path.starts_with("http") { path } else { format!("https://www.eqsl.cc/{path}") })
}

pub fn eqsl_download(cfg: &Settings, since: &str) -> Result<Vec<BTreeMap<String, String>>, String> {
    if cfg.eqsl_user.trim().is_empty() {
        return Err("identifiant eQSL non renseigné (Paramètres › QSL en ligne)".into());
    }
    let mut url = format!(
        "https://www.eqsl.cc/qslcard/DownloadInBox.cfm?UserName={}&Password={}&ConfirmedOnly=1",
        enc(cfg.eqsl_user.trim()),
        enc(&cfg.eqsl_password)
    );
    if !since.is_empty() {
        url.push_str(&format!("&RcvdSince={}", since.replace('-', "")));
    }
    if !cfg.eqsl_nick.trim().is_empty() {
        url.push_str(&format!("&QTHNickname={}", enc(cfg.eqsl_nick.trim())));
    }
    let a = agent();
    let html = a.get(&url).call().map_err(net_err)?.into_string().map_err(|e| e.to_string())?;
    let Some(link) = eqsl_link(&html) else {
        let t = strip_html(&html);
        if t.contains("You have no log entries") || t.contains("no QSLs") {
            return Ok(vec![]);
        }
        return Err(t.find("Error:").map(|p| t[p..].chars().take(160).collect()).unwrap_or_else(|| "réponse inattendue d'eQSL".into()));
    };
    let adi = a.get(&link).call().map_err(net_err)?.into_string().map_err(|e| e.to_string())?;
    Ok(crate::adif::parse(&adi))
}

pub fn lotw_download(cfg: &Settings, since: &str) -> Result<Vec<BTreeMap<String, String>>, String> {
    if cfg.lotw_user.trim().is_empty() {
        return Err("identifiant LoTW non renseigné (Paramètres › QSL en ligne)".into());
    }
    let mut url = format!(
        "https://lotw.arrl.org/lotwuser/lotwreport.adi?login={}&password={}&qso_query=1&qso_qsl=yes&qso_qsldetail=yes&qso_withown=yes",
        enc(cfg.lotw_user.trim()),
        enc(&cfg.lotw_password)
    );
    if !since.is_empty() {
        url.push_str(&format!("&qso_qslsince={since}"));
    }
    let txt = agent().get(&url).call().map_err(net_err)?.into_string().map_err(|e| e.to_string())?;
    if !txt.to_uppercase().contains("<EOH>") {
        return Err(if txt.to_lowercase().contains("password") {
            "identifiant ou mot de passe LoTW refusé".into()
        } else {
            "réponse inattendue de LoTW".into()
        });
    }
    Ok(crate::adif::parse(&txt))
}

/// Lieux de station de TQSL : (nom, indicatif du certificat)
pub fn tqsl_locations(xml: &str) -> Vec<(String, String)> {
    let un = |s: &str| s.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&");
    xml.split("<StationData ")
        .skip(1)
        .filter_map(|b| {
            let b = b.split("</StationData>").next()?;
            let q = b.split_once("name=")?.1;
            let quote = q.chars().next()?;
            let name = q[1..].split(quote).next()?;
            let call = b.split_once("<CALL>").and_then(|x| x.1.split('<').next()).unwrap_or("");
            Some((un(name), call.trim().to_uppercase()))
        })
        .collect()
}

fn read_tqsl_locations() -> Option<Vec<(String, String)>> {
    let dir = if cfg!(windows) {
        std::path::PathBuf::from(std::env::var_os("APPDATA")?).join("TrustedQSL")
    } else {
        std::path::PathBuf::from(std::env::var_os("HOME")?).join(".tqsl")
    };
    let b = std::fs::read(dir.join("station_data")).ok()?;
    Some(tqsl_locations(&String::from_utf8_lossy(&b)))
}

/// Refuse un lieu de station dont le certificat est à un autre indicatif
pub fn check_location(locs: &[(String, String)], name: &str, call: &str) -> Result<(), String> {
    match locs.iter().find(|l| l.0 == name.trim()) {
        Some((n, c)) if !c.is_empty() && c != "NONE" && !same_call(c, call) => {
            Err(format!("le lieu de station TQSL « {n} » est à l'indicatif {c}, pas {call} : rien n'a été envoyé"))
        }
        _ => Ok(()),
    }
}

/// Envoi à LoTW : TQSL signe et envoie le fichier (ligne de commande, sans fenêtre)
pub fn lotw_upload(cfg: &Settings, adif: &str) -> Result<String, String> {
    let tqsl = if cfg.tqsl_path.trim().is_empty() { default_tqsl() } else { cfg.tqsl_path.trim().to_string() };
    if cfg.tqsl_location.trim().is_empty() {
        return Err("lieu de station TQSL non renseigné (Paramètres › QSL en ligne)".into());
    }
    if let Some(l) = read_tqsl_locations() {
        check_location(&l, &cfg.tqsl_location, &main_call(cfg))?;
    }
    let f = std::env::temp_dir().join(format!("ondelog-lotw-{}.adi", chrono::Utc::now().timestamp()));
    std::fs::write(&f, adif).map_err(|e| e.to_string())?;
    let out = std::process::Command::new(&tqsl)
        .args(["-q", "-d", "-u", "-a", "compliant", "-x", "-l", cfg.tqsl_location.trim()])
        .arg(&f)
        .output();
    let _ = std::fs::remove_file(&f);
    let out = out.map_err(|e| format!("TQSL introuvable ({tqsl}) : {e}. Installez TQSL ou indiquez son chemin."))?;
    let msg = String::from_utf8_lossy(&out.stderr).trim().to_string();
    match out.status.code().unwrap_or(-1) {
        0 => Ok("signé et envoyé par TQSL".into()),
        8 => Ok("envoyé ; certains QSO étaient déjà envoyés ou hors des dates du certificat".into()),
        9 => Ok("tous ces QSO étaient déjà envoyés".into()),
        1 => Err("annulé dans TQSL".into()),
        2 => Err(format!("refusé par LoTW : {msg}")),
        4 => Err(format!("erreur TQSL (certificat, lieu de station ?) : {msg}")),
        5 => Err("fichier illisible pour TQSL".into()),
        6 | 7 => Err(format!("envoi impossible (réseau ?) : {msg}")),
        c => Err(format!("TQSL a répondu {c} : {msg}")),
    }
}

pub fn default_tqsl() -> String {
    if cfg!(windows) {
        for p in [r"C:\Program Files (x86)\TrustedQSL\tqsl.exe", r"C:\Program Files\TrustedQSL\tqsl.exe"] {
            if std::path::Path::new(p).exists() {
                return p.into();
            }
        }
        r"C:\Program Files (x86)\TrustedQSL\tqsl.exe".into()
    } else {
        "tqsl".into()
    }
}

/// Club Log : nouvelle API (jeton « cl_… » créé dans Settings › API), envoi d'un fichier ADIF
pub fn clublog_upload(cfg: &Settings, adif: &str) -> Result<String, String> {
    let token = cfg.clublog_token.trim();
    let call = cfg.clublog_call.trim().to_uppercase();
    if token.is_empty() || call.is_empty() {
        return Err("jeton ou indicatif Club Log non renseigné (Paramètres › QSL en ligne)".into());
    }
    let ua = format!("OndeLog/{} ({call})", crate::updater::VERSION);
    let a = ureq::AgentBuilder::new().timeout(Duration::from_secs(120)).user_agent(&ua).build();
    let (ct, body) = multipart(&[], "file", "ondelog.adi", adif.as_bytes());
    let url = format!("https://clublog.org/api/v1/logs/{}/uploads", enc(&call));
    let res = a
        .post(&url)
        .set("Authorization", &format!("Bearer {token}"))
        .set("Content-Type", &ct)
        .send_bytes(&body);
    let j: serde_json::Value = match res {
        Ok(r) => serde_json::from_str(&r.into_string().unwrap_or_default()).unwrap_or_default(),
        Err(ureq::Error::Status(code, r)) => {
            let j: serde_json::Value = serde_json::from_str(&r.into_string().unwrap_or_default()).unwrap_or_default();
            let m = j["message"].as_str().unwrap_or("").to_string();
            return Err(match code {
                401 => "jeton Club Log refusé (vérifiez-le dans Settings › API)".into(),
                403 => format!("l'indicatif {call} n'est pas sur ce compte Club Log"),
                409 => "ce fichier a déjà été envoyé ces 3 derniers jours".into(),
                429 => "trop de demandes, réessayez dans quelques minutes".into(),
                c => format!("Club Log a répondu {c} {m}"),
            });
        }
        Err(e) => return Err(net_err(e)),
    };
    // l'import se fait en file d'attente : on suit son avancement un moment
    let id = j["upload_id"].as_str().map(|s| s.to_string()).or_else(|| j["upload_id"].as_i64().map(|n| n.to_string()));
    let Some(id) = id else {
        return Ok("fichier reçu par Club Log".into());
    };
    for _ in 0..12 {
        std::thread::sleep(Duration::from_secs(5));
        let r = a
            .get(&format!("{url}/{id}"))
            .set("Authorization", &format!("Bearer {token}"))
            .call();
        if let Ok(r) = r {
            let v: serde_json::Value = serde_json::from_str(&r.into_string().unwrap_or_default()).unwrap_or_default();
            if v["status"].as_str() == Some("finished") {
                return Ok("fichier importé par Club Log".into());
            }
        }
    }
    Ok("fichier reçu par Club Log, import en cours chez eux".into())
}

/// Décode une réponse QRZ Logbook « CLE=valeur&CLE=valeur » (valeurs encodées comme une URL)
pub fn qrz_parse(body: &str) -> BTreeMap<String, String> {
    let dec = |v: &str| {
        let b = v.as_bytes();
        let mut out = vec![];
        let mut i = 0;
        while i < b.len() {
            match b[i] {
                b'+' => out.push(b' '),
                b'%' if i + 2 < b.len() => {
                    let h = std::str::from_utf8(&b[i + 1..i + 3]).ok().and_then(|h| u8::from_str_radix(h, 16).ok());
                    match h {
                        Some(c) => {
                            out.push(c);
                            i += 2;
                        }
                        None => out.push(b'%'),
                    }
                }
                c => out.push(c),
            }
            i += 1;
        }
        String::from_utf8_lossy(&out).to_string()
    };
    body.trim()
        .split('&')
        .filter_map(|kv| {
            let (k, v) = kv.split_once('=')?;
            Some((k.trim().to_uppercase(), dec(v)))
        })
        .collect()
}

fn qrz_call(key: &str, action: &str, adif: Option<&str>) -> Result<BTreeMap<String, String>, String> {
    let url = std::env::var("ONDELOG_QRZLOG_URL").unwrap_or_else(|_| "https://logbook.qrz.com/api".into());
    let mut form = vec![("KEY", key), ("ACTION", action)];
    if let Some(a) = adif {
        form.push(("ADIF", a));
    }
    let body = form.iter().map(|(k, v)| format!("{k}={}", enc(v))).collect::<Vec<_>>().join("&");
    let r = agent()
        .post(&url)
        .set("Content-Type", "application/x-www-form-urlencoded")
        .send_string(&body)
        .map_err(|e| match e {
            ureq::Error::Status(c, _) => format!("QRZ Logbook a répondu {c}"),
            e => format!("QRZ Logbook injoignable : {}", net_err(e)),
        })?;
    Ok(qrz_parse(&r.into_string().unwrap_or_default()))
}

fn qrz_reason(m: &BTreeMap<String, String>) -> String {
    let r = m.get("REASON").cloned().unwrap_or_default();
    let l = r.to_lowercase();
    if m.get("RESULT").map(|s| s.as_str()) == Some("AUTH") || l.contains("invalid api key") || l.contains("access denied") {
        "clé QRZ Logbook refusée (vérifiez-la ; envoi réservé aux abonnés XML ou plus)".into()
    } else if r.is_empty() {
        "réponse QRZ Logbook incomprise".into()
    } else {
        r
    }
}

/// Teste la clé : rend l'indicatif du carnet et le nombre de QSO
pub fn qrz_status(key: &str) -> Result<String, String> {
    let m = qrz_call(key.trim(), "STATUS", None)?;
    if m.get("RESULT").map(|s| s.as_str()) != Some("OK") {
        return Err(qrz_reason(&m));
    }
    let call = m.get("CALLSIGN").or(m.get("BOOK_NAME")).cloned().unwrap_or_default();
    let n = m.get("COUNT").cloned().unwrap_or_else(|| "?".into());
    Ok(format!("clé valable : carnet {call}, {n} QSO chez QRZ"))
}

/// Envoie un QSO à QRZ Logbook ; Ok(true) = ajouté, Ok(false) = déjà présent chez QRZ
pub fn qrz_insert(key: &str, q: &Qso) -> Result<bool, String> {
    let adif = crate::adif::export(std::slice::from_ref(q));
    // un seul enregistrement, sans l'en-tête du fichier
    let rec = match adif.to_uppercase().find("<EOH>") {
        Some(i) => adif.get(i + 5..).unwrap_or("").trim().to_string(),
        None => adif.trim().to_string(),
    };
    let m = qrz_call(key.trim(), "INSERT", Some(&rec))?;
    match m.get("RESULT").map(|s| s.as_str()) {
        Some("OK") | Some("REPLACE") => Ok(true),
        _ if m.get("REASON").map(|r| r.to_lowercase().contains("duplicate")).unwrap_or(false) => Ok(false),
        _ => Err(qrz_reason(&m)),
    }
}

/// QRZ Logbook n'accepte qu'un QSO par demande : envoie un par un et rend ceux qui sont passés
fn qrz_upload(cfg: &Settings, qsos: &[Qso]) -> Outcome {
    if cfg.qrz_logbook_key.trim().is_empty() {
        return Outcome::Error(Service::Qrz, "clé QRZ Logbook non renseignée (Paramètres › QSL en ligne)".into());
    }
    let (mut ok, mut dup) = (vec![], 0);
    for q in qsos {
        match qrz_insert(&cfg.qrz_logbook_key, q) {
            Ok(added) => {
                if !added {
                    dup += 1;
                }
                ok.push(q.uuid.clone());
            }
            Err(e) => {
                if ok.is_empty() {
                    return Outcome::Error(Service::Qrz, e);
                }
                let n = ok.len();
                return Outcome::Sent(Service::Qrz, ok, format!("{n} QSO envoyés, puis arrêt : {e}"));
            }
        }
    }
    let n = ok.len();
    let msg = if dup > 0 { format!("{n} QSO envoyés ({dup} y étaient déjà)") } else { format!("{n} QSO envoyés") };
    Outcome::Sent(Service::Qrz, ok, msg)
}

// --- HRDLog.net : un QSO par demande (robot.hrdlog.net/NewEntry.aspx), réponse XML avec <error> en cas d'échec

fn hrdlog_url(page: &str) -> String {
    match std::env::var("ONDELOG_HRDLOG_URL") {
        Ok(u) => format!("{}/{page}", u.trim_end_matches('/')),
        Err(_) => format!("https://robot.hrdlog.net/{page}"),
    }
}

fn hrdlog_post(page: &str, form: &[(&str, &str)]) -> Result<String, String> {
    let body = form.iter().map(|(k, v)| format!("{k}={}", enc(v))).collect::<Vec<_>>().join("&");
    let r = agent()
        .post(&hrdlog_url(page))
        .set("Content-Type", "application/x-www-form-urlencoded")
        .send_string(&body)
        .map_err(|e| match e {
            ureq::Error::Status(c, _) => format!("HRDLog.net a répondu {c}"),
            e => format!("HRDLog.net injoignable : {}", net_err(e)),
        })?;
    Ok(r.into_string().unwrap_or_default())
}

/// Texte de la balise <error> d'une réponse HRDLog.net (None = accepté)
pub fn hrdlog_error(body: &str) -> Option<String> {
    let l = body.to_lowercase();
    let i = l.find("<error>")?;
    let rest = body.get(i + 7..).unwrap_or("");
    let end = rest.to_lowercase().find("</error>").unwrap_or(rest.len());
    Some(rest.get(..end).unwrap_or("").trim().to_string())
}

fn adif_record(q: &Qso) -> String {
    let adif = crate::adif::export(std::slice::from_ref(q));
    match adif.to_uppercase().find("<EOH>") {
        Some(i) => adif.get(i + 5..).unwrap_or("").trim().to_string(),
        None => adif.trim().to_string(),
    }
}

/// Envoie un QSO ; Ok(false) = déjà présent chez HRDLog.net
pub fn hrdlog_insert(cfg: &Settings, q: &Qso) -> Result<bool, String> {
    let rec = adif_record(q);
    let call = cfg.hrdlog_call.trim().to_uppercase();
    let app = format!("OndeLog {}", crate::updater::VERSION);
    let body = hrdlog_post("NewEntry.aspx", &[("Callsign", &call), ("Code", cfg.hrdlog_code.trim()), ("App", &app), ("ADIFData", &rec)])?;
    match hrdlog_error(&body) {
        None => Ok(true),
        Some(e) if { let l = e.to_lowercase(); l.contains("duplicate") || l.contains("already") } => Ok(false),
        Some(e) if e.to_lowercase().contains("code") || e.to_lowercase().contains("callsign") => {
            Err(format!("HRDLog.net refuse l'indicatif ou le code d'envoi ({e})"))
        }
        Some(e) if e.is_empty() => Err("HRDLog.net a refusé le QSO".into()),
        Some(e) => Err(format!("HRDLog.net : {e}")),
    }
}

fn hrdlog_upload(cfg: &Settings, qsos: &[Qso]) -> Outcome {
    if !Service::Hrdlog.configured(cfg) {
        return Outcome::Error(Service::Hrdlog, "indicatif ou code d'envoi HRDLog.net non renseigné (Paramètres › QSL en ligne)".into());
    }
    let (mut ok, mut dup) = (vec![], 0);
    for q in qsos {
        match hrdlog_insert(cfg, q) {
            Ok(added) => {
                if !added {
                    dup += 1;
                }
                ok.push(q.uuid.clone());
            }
            Err(e) => {
                if ok.is_empty() {
                    return Outcome::Error(Service::Hrdlog, e);
                }
                let n = ok.len();
                return Outcome::Sent(Service::Hrdlog, ok, format!("{n} QSO envoyés, puis arrêt : {e}"));
            }
        }
    }
    let n = ok.len();
    let msg = if dup > 0 { format!("{n} QSO envoyés ({dup} y étaient déjà)") } else { format!("{n} QSO envoyés") };
    Outcome::Sent(Service::Hrdlog, ok, msg)
}

/// Statut « On Air » de HRDLog.net : fréquence (Hz) et mode du poste, montrés sur la page du carnet
pub fn hrdlog_onair(cfg: &Settings, freq_mhz: f64, mode: &str) -> Result<(), String> {
    let call = cfg.hrdlog_call.trim().to_uppercase();
    let app = format!("OndeLog {}", crate::updater::VERSION);
    let hz = format!("{}", (freq_mhz * 1e6).round() as u64);
    let body = hrdlog_post("OnAir.aspx", &[("Callsign", &call), ("Code", cfg.hrdlog_code.trim()), ("App", &app), ("Frequency", &hz), ("Mode", mode), ("Radio", " ")])?;
    match hrdlog_error(&body) {
        Some(e) => Err(format!("HRDLog.net : {e}")),
        None => Ok(()),
    }
}

/// Adresse du service, ou celle d'un faux serveur pour les essais
fn env_url(var: &str, url: &str) -> String {
    std::env::var(var).unwrap_or_else(|_| url.into())
}

// --- HamQTH : API v2, un QSO par demande (JSON), dans le carnet de l'indicatif indiqué

const HAMQTH_API: &str = "https://www.hamqth.com/api/v2";
/// HamQTH demande de ne pas envoyer un carnet entier QSO par QSO
const HAMQTH_MAX: usize = 500;
/// Champs ADIF décrits par HamQTH ; les autres ne sont pas envoyés
const HAMQTH_FIELDS: [&str; 20] = [
    "CALL", "QSO_DATE", "TIME_ON", "TIME_OFF", "BAND", "MODE", "SUBMODE", "FREQ", "RST_SENT", "RST_RCVD", "NAME", "QTH", "TX_PWR", "GRIDSQUARE", "MY_GRIDSQUARE", "IOTA", "DXCC", "CQZ", "ITUZ",
    "QSL_VIA",
];

fn hamqth_body(call: &str, q: &Qso) -> serde_json::Value {
    let rec = crate::adif::parse(&crate::adif::export(std::slice::from_ref(q))).into_iter().next().unwrap_or_default();
    let qso: serde_json::Map<String, serde_json::Value> =
        HAMQTH_FIELDS.iter().filter_map(|k| rec.get(*k).filter(|v| !v.trim().is_empty()).map(|v| (k.to_lowercase(), v.trim().into()))).collect();
    serde_json::json!({ "callsign": call, "qso": qso })
}

/// Demande JSON ; rend le code HTTP et la réponse, même en cas de refus
fn post_json(url: &str, token: Option<&str>, body: &serde_json::Value) -> Result<(u16, serde_json::Value), String> {
    let mut r = agent().post(url).set("Content-Type", "application/json").set("Accept", "application/json");
    if let Some(t) = token {
        r = r.set("Authorization", &format!("Bearer {t}"));
    }
    let (code, r) = match r.send_string(&body.to_string()) {
        Ok(r) => (r.status(), r),
        Err(ureq::Error::Status(c, r)) => (c, r),
        Err(e) => return Err(net_err(e)),
    };
    Ok((code, serde_json::from_str(&r.into_string().unwrap_or_default()).unwrap_or_default()))
}

fn hamqth_token(api: &str, cfg: &Settings) -> Result<String, String> {
    let (code, j) = post_json(&format!("{api}/login"), None, &serde_json::json!({ "callsign": cfg.hamqth_user.trim(), "password": cfg.hamqth_password }))?;
    match (code, j["token"].as_str()) {
        (200..=299, Some(t)) => Ok(t.to_string()),
        (401, _) => Err("identifiant ou mot de passe HamQTH refusé".into()),
        (429, _) => Err("HamQTH refuse la connexion pour l'instant (trop d'essais) ; vérifiez le mot de passe".into()),
        (c, _) => Err(format!("HamQTH a répondu {c}")),
    }
}

fn hamqth_upload(api: &str, cfg: &Settings, qsos: &[Qso]) -> Outcome {
    let svc = Service::Hamqth;
    if !svc.configured(cfg) {
        return Outcome::Error(svc, "identifiant ou mot de passe HamQTH non renseigné (Paramètres › QSL en ligne)".into());
    }
    let token = match hamqth_token(api, cfg) {
        Ok(t) => t,
        Err(e) => return Outcome::Error(svc, e),
    };
    let call = main_call(cfg);
    let (mut ok, mut dup, mut notes) = (vec![], 0, vec![]);
    // un QSO refusé (champ invalide) n'empêche pas les suivants de partir
    let (mut bad, mut why) = (0, String::new());
    for q in qsos.iter().take(HAMQTH_MAX) {
        let stop = match post_json(&format!("{api}/log/qso"), Some(&token), &hamqth_body(&call, q)) {
            Ok((200..=299, _)) => {
                ok.push(q.uuid.clone());
                continue;
            }
            Ok((409, _)) => {
                dup += 1;
                ok.push(q.uuid.clone());
                continue;
            }
            Ok((422, j)) => {
                bad += 1;
                if why.is_empty() {
                    why = format!("{} : {}", q.call, j["detail"].as_str().unwrap_or("champ invalide").chars().take(160).collect::<String>());
                }
                continue;
            }
            Ok((401, _)) => "connexion HamQTH refusée".to_string(),
            Ok((403, _)) => format!("l'indicatif {call} n'est pas géré par ce compte HamQTH"),
            Ok((c, _)) => format!("HamQTH a répondu {c}"),
            Err(e) => format!("HamQTH injoignable : {e}"),
        };
        notes.push(if ok.is_empty() { stop } else { format!("puis arrêt : {stop}") });
        break;
    }
    if bad > 0 {
        notes.push(format!("{bad} QSO refusés par HamQTH ({why})"));
    }
    if ok.is_empty() {
        return Outcome::Error(svc, notes.join(", "));
    }
    if qsos.len() > HAMQTH_MAX {
        notes.push(format!("{HAMQTH_MAX} QSO au plus par envoi : relancez pour la suite, ou importez tout le carnet (ADIF) sur hamqth.com"));
    }
    let n = ok.len();
    let mut msg = if dup > 0 { format!("{n} QSO envoyés ({dup} y étaient déjà)") } else { format!("{n} QSO envoyés") };
    for x in notes {
        msg.push_str(&format!(", {x}"));
    }
    Outcome::Sent(svc, ok, msg)
}

// --- QRZCQ : un fichier ADIF par demande (JSON), une demande par minute au plus

const QRZCQ_API: &str = "https://ssl.qrzcq.com/api/logupload";
static QRZCQ_LAST: Mutex<Option<std::time::Instant>> = Mutex::new(None);

/// Temps à attendre avant la prochaine demande à QRZCQ
fn qrzcq_wait() -> Duration {
    QRZCQ_LAST.lock().unwrap().map(|t| Duration::from_secs(65).saturating_sub(t.elapsed())).unwrap_or_default()
}

fn qrzcq_body(cfg: &Settings, qsos: &[Qso]) -> serde_json::Value {
    serde_json::json!({
        "auth": { "call": main_call(cfg), "key": cfg.qrzcq_key.trim() },
        "data": { "adif": crate::adif::export(qsos) },
    })
}

/// Réponse de QRZCQ : {"status":"OK","message":"DATA_QUEUED"} ; tout le reste est un refus
fn qrzcq_result(code: u16, j: &serde_json::Value) -> Result<String, String> {
    if (200..300).contains(&code) && j["status"].as_str().is_some_and(|s| s.eq_ignore_ascii_case("OK")) {
        return Ok("fichier reçu par QRZCQ, import en cours chez eux".into());
    }
    match j["message"].as_str().map(|m| m.trim()).filter(|m| !m.is_empty()) {
        Some(m) => Err(format!("QRZCQ a refusé l'envoi ({}) : vérifiez la clé API et l'indicatif", m.chars().take(120).collect::<String>())),
        None if (200..300).contains(&code) => Err("réponse inattendue de QRZCQ".into()),
        None => Err(format!("QRZCQ a répondu {code}")),
    }
}

fn qrzcq_upload(url: &str, cfg: &Settings, qsos: &[Qso]) -> Result<String, String> {
    if !Service::Qrzcq.configured(cfg) {
        return Err("clé API QRZCQ non renseignée (Paramètres › QSL en ligne)".into());
    }
    std::thread::sleep(qrzcq_wait());
    *QRZCQ_LAST.lock().unwrap() = Some(std::time::Instant::now());
    let (code, j) = post_json(url, None, &qrzcq_body(cfg, qsos)).map_err(|e| format!("QRZCQ injoignable : {e}"))?;
    qrzcq_result(code, &j)
}

/// Résultat du dernier test de clé QRZ Logbook (None = en cours)
static KEY_TEST: Mutex<Option<Option<Result<String, String>>>> = Mutex::new(None);

/// Envoie des QSO faits sous un même indicatif, avec les comptes de cet indicatif
fn upload_group(svc: Service, cfg: &Settings, qsos: &[Qso]) -> Outcome {
    let r = match svc {
        Service::Qrz => return qrz_upload(cfg, qsos),
        Service::Hrdlog => return hrdlog_upload(cfg, qsos),
        Service::Hamqth => return hamqth_upload(&env_url("ONDELOG_HAMQTH_URL", HAMQTH_API), cfg, qsos),
        Service::Qrzcq => qrzcq_upload(&env_url("ONDELOG_QRZCQ_URL", QRZCQ_API), cfg, qsos),
        Service::Lotw => lotw_upload(cfg, &crate::adif::export(qsos)),
        Service::Eqsl => eqsl_upload(cfg, &crate::adif::export(qsos)),
        Service::Clublog => clublog_upload(cfg, &crate::adif::export(qsos)),
    };
    match r {
        Ok(m) => Outcome::Sent(svc, qsos.iter().map(|q| q.uuid.clone()).collect(), m),
        Err(e) => Outcome::Error(svc, e),
    }
}

/// Sépare les QSO par indicatif exact et envoie chaque groupe par son compte ; sans compte, le groupe ne part pas
fn upload_by_call(svc: Service, cfg: &Settings, qsos: &[Qso], send: impl Fn(Service, &Settings, &[Qso]) -> Outcome) -> Outcome {
    let groups = by_station(qsos);
    let single = groups.len() == 1;
    let (mut sent, mut msgs) = (vec![], vec![]);
    for (call, list) in &groups {
        let c = if ready(svc, cfg, call) { settings_for(cfg, call) } else { None };
        let Some(c) = c else {
            msgs.push(no_account(svc, call, list.len()));
            continue;
        };
        let m = match send(svc, &c, list) {
            Outcome::Sent(_, u, m) => {
                sent.extend(u);
                m
            }
            Outcome::Error(_, e) => e,
            Outcome::Confirmations(..) => continue,
        };
        msgs.push(if single { m } else { format!("{call} : {m}") });
    }
    let msg = msgs.join(" · ");
    if sent.is_empty() {
        Outcome::Error(svc, msg)
    } else {
        Outcome::Sent(svc, sent, msg)
    }
}

/// Lance un envoi en arrière-plan
pub fn start_upload(job: &Job, svc: Service, cfg: Settings, qsos: Vec<Qso>, ctx: eframe::egui::Context) {
    let job = job.clone();
    *job.running.lock().unwrap() = Some(format!("Envoi de {} QSO à {}…", qsos.len(), svc.name()));
    std::thread::spawn(move || {
        let o = upload_by_call(svc, &cfg, &qsos, upload_group);
        job.done.lock().unwrap().push(o);
        *job.running.lock().unwrap() = None;
        ctx.request_repaint();
    });
}

/// Boîte de réception de chaque compte eQSL (un par indicatif) ; chaque carte garde l'indicatif du compte qui l'a reçue
fn eqsl_download_all(cfg: &Settings, get: impl Fn(&Settings) -> Result<Vec<BTreeMap<String, String>>, String>) -> Outcome {
    let calls = ready_calls(Service::Eqsl, cfg);
    if calls.is_empty() {
        return Outcome::Error(Service::Eqsl, "compte eQSL à compléter (Paramètres › QSL en ligne)".into());
    }
    let (mut recs, mut ok, mut errs) = (vec![], vec![], vec![]);
    for call in calls {
        let Some(c) = settings_for(cfg, &call) else { continue };
        match get(&c) {
            Ok(v) => {
                recs.extend(v.into_iter().map(|mut r| {
                    r.insert("STATION_CALLSIGN".into(), call.clone());
                    r
                }));
                ok.push(call);
            }
            Err(e) => errs.push(format!("{call} : {e}")),
        }
    }
    if ok.is_empty() {
        return Outcome::Error(Service::Eqsl, errs.join(" · "));
    }
    let mut msg = format!("{} confirmations reçues", recs.len());
    for e in errs {
        msg.push_str(&format!(" · {e}"));
    }
    Outcome::Confirmations(Service::Eqsl, recs, msg, ok)
}

/// Lance le téléchargement des confirmations
pub fn start_download(job: &Job, svc: Service, cfg: Settings, ctx: eframe::egui::Context) {
    let job = job.clone();
    *job.running.lock().unwrap() = Some(format!("Téléchargement des confirmations {}…", svc.name()));
    std::thread::spawn(move || {
        let o = match svc {
            Service::Lotw => match lotw_download(&cfg, &cfg.lotw_since) {
                Ok(v) => {
                    let n = v.len();
                    Outcome::Confirmations(svc, v, format!("{n} confirmations reçues"), vec![])
                }
                Err(e) => Outcome::Error(svc, e),
            },
            _ => eqsl_download_all(&cfg, |c| eqsl_download(c, &c.eqsl_since)),
        };
        job.done.lock().unwrap().push(o);
        *job.running.lock().unwrap() = None;
        ctx.request_repaint();
    });
}

fn minutes(date: &str, time: &str) -> Option<i64> {
    let d = date.replace('-', "");
    let t = time.replace(':', "");
    let dt = chrono::NaiveDateTime::parse_from_str(&format!("{d}{:0<6}", t.get(..6).unwrap_or(&t)), "%Y%m%d%H%M%S").ok()?;
    Some(dt.and_utc().timestamp() / 60)
}

/// Retrouve dans le carnet le QSO confirmé : même indicatif de station (F4XXX n'est pas F4XXX/P), même correspondant et bande, heure à 30 min près, mode identique de préférence
pub fn find_match<'a>(qsos: &'a [Qso], rec: &BTreeMap<String, String>) -> Option<&'a Qso> {
    let g = |k: &str| rec.get(k).map(|s| s.trim()).unwrap_or("");
    let call = g("CALL").to_uppercase();
    let band = g("BAND").to_lowercase();
    let t = minutes(g("QSO_DATE"), g("TIME_ON"))?;
    let mode = if g("SUBMODE").is_empty() { g("MODE").to_uppercase() } else { g("SUBMODE").to_uppercase() };
    let mine = g("STATION_CALLSIGN");
    let mut best: Option<(&Qso, i64)> = None;
    for q in qsos.iter().filter(|q| !q.deleted && q.call.eq_ignore_ascii_case(&call)) {
        if !mine.is_empty() && !q.station_callsign.trim().is_empty() && !same_call(mine, &q.station_callsign) {
            continue;
        }
        if !band.is_empty() && !q.band.eq_ignore_ascii_case(&band) {
            continue;
        }
        let (d, tm) = q.start.split_once(' ').unwrap_or((&q.start, ""));
        let Some(m) = minutes(d, tm) else { continue };
        let mut diff = (m - t).abs();
        if diff > 30 {
            continue;
        }
        let same = q.mode.eq_ignore_ascii_case(&mode) || (q.mode == "SSB" && (mode == "USB" || mode == "LSB"));
        if !same {
            diff += 60;
        }
        if best.map(|b| diff < b.1).unwrap_or(true) {
            best = Some((q, diff));
        }
    }
    best.map(|b| b.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn erreur_sans_mot_de_passe() {
        let u = "http://127.0.0.1:9/a?login=F0TEST&password=SECRET";
        let e = net_err(agent().get(u).call().unwrap_err());
        assert!(!e.contains("SECRET") && !e.contains("F0TEST"), "{e}");
        // réponse d'erreur du serveur
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let u = format!("http://{}/a?password=SECRET", l.local_addr().unwrap());
        let t = std::thread::spawn(move || {
            use std::io::{Read, Write};
            let (mut c, _) = l.accept().unwrap();
            let _ = c.read(&mut [0u8; 1024]);
            let _ = c.write_all(b"HTTP/1.1 503 Non\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        });
        let e = net_err(agent().get(&u).call().unwrap_err());
        t.join().unwrap();
        assert_eq!(e, "le serveur a répondu 503");
    }

    fn q(id: &str, me: &str) -> Qso {
        Qso { uuid: id.into(), call: "DL1ABC".into(), station_callsign: me.into(), start: "2026-05-01 10:00:00".into(), band: "20m".into(), mode: "SSB".into(), ..Default::default() }
    }
    fn cfg() -> Settings {
        Settings {
            lotw_user: "f4jcf".into(),
            tqsl_location: "Maison".into(),
            eqsl_user: "F4JCF".into(),
            eqsl_password: "fixe".into(),
            clublog_call: "F4JCF".into(),
            clublog_token: "cl_x".into(),
            qrz_logbook_key: "K1".into(),
            qsl_accounts: vec![Account { call: "f4jcf/p".into(), eqsl_password: "port".into(), tqsl_location: "Portable".into(), clublog: true, ..Default::default() }],
            ..Default::default()
        }
    }

    #[test]
    fn un_compte_par_indicatif() {
        let c = cfg();
        assert_eq!(main_call(&c), "F4JCF");
        assert_eq!(ready_calls(Service::Eqsl, &c), ["F4JCF", "F4JCF/P"]);
        assert_eq!(ready_calls(Service::Clublog, &c), ["F4JCF", "F4JCF/P"]);
        // pas de clé QRZ pour le portable : jamais celle du fixe
        assert_eq!(ready_calls(Service::Qrz, &c), ["F4JCF"]);
        assert!(settings_for(&c, "FR/F4JCF/P").is_none() && settings_for(&c, "").is_none());
        let list = [q("a", "F4JCF"), q("b", "F4JCF/P"), q("c", "FR/F4JCF/P"), q("d", ""), q("e", "f4jcf/p ")];
        let seen = std::cell::RefCell::new(vec![]);
        let send = |s: Service, c: &Settings, l: &[Qso]| {
            seen.borrow_mut().push((c.eqsl_user.clone(), c.eqsl_password.clone(), c.tqsl_location.clone(), c.clublog_call.clone(), l.len()));
            Outcome::Sent(s, l.iter().map(|q| q.uuid.clone()).collect(), "ok".into())
        };
        let Outcome::Sent(_, ids, msg) = upload_by_call(Service::Eqsl, &c, &list, send) else { panic!() };
        assert_eq!(ids, ["a", "b", "e"]);
        assert!(msg.contains("FR/F4JCF/P : 1 QSO non envoyés, pas de compte eQSL") && msg.contains("1 QSO sans indicatif"), "{msg}");
        let t = |a: &str, b: &str, l: &str, n: usize| (a.to_string(), b.to_string(), l.to_string(), a.to_string(), n);
        assert_eq!(*seen.borrow(), [t("F4JCF", "fixe", "Maison", 1), t("F4JCF/P", "port", "Portable", 2)]);
        // aucun compte : erreur, rien n'est marqué envoyé
        assert!(matches!(upload_by_call(Service::Qrz, &c, &list[1..3], send), Outcome::Error(..)));
        // compte principal ouvert à un autre indicatif : aucun envoi
        let bad = Settings { qsl_call: "F4JCF".into(), eqsl_user: "F4JCF/P".into(), ..cfg() };
        assert_eq!(ready_calls(Service::Eqsl, &bad), ["F4JCF/P"]);
        assert_eq!(settings_for(&bad, "F4JCF/P").unwrap().eqsl_password, "port");
    }

    #[test]
    fn envoi_auto_par_indicatif() {
        let mut c = cfg();
        c.auto_since.insert("eqsl".into(), "2026-01-01 00:00:00".into());
        let list = [q("a", "F4JCF"), q("b", "F4JCF/P"), q("c", "FR/F4JCF/P")];
        let ids = |call: &str| auto_todo(Service::Eqsl, call, &c, &list, 10_000_000).into_iter().map(|q| q.uuid).collect::<Vec<_>>();
        assert_eq!((ids("F4JCF"), ids("F4JCF/P")), (vec!["a".to_string()], vec!["b".to_string()]));
        assert_eq!(auto_waiting(Service::Eqsl, &c, &list), 2);
        assert_eq!(auto_blocked(Service::Eqsl, &c, &list), [("FR/F4JCF/P".to_string(), 1)]);
    }

    #[test]
    fn confirmations_par_indicatif() {
        let rec = |c: &Settings| Ok(vec![[("CALL", "DL1ABC"), ("BAND", "20M"), ("QSO_DATE", "20260501"), ("TIME_ON", "1000"), ("MODE", "SSB"), ("QSLMSG", c.eqsl_password.as_str())].iter().map(|(a, b)| (a.to_string(), b.to_string())).collect()]);
        let Outcome::Confirmations(_, recs, _, ok) = eqsl_download_all(&cfg(), rec) else { panic!() };
        assert_eq!(ok, ["F4JCF", "F4JCF/P"]);
        let list = [q("x", "FR/F4JCF/P"), q("b", "F4JCF/P"), q("a", "F4JCF")];
        assert_eq!(recs.iter().map(|r| find_match(&list, r).unwrap().uuid.as_str()).collect::<Vec<_>>(), ["a", "b"]);
        assert!(find_match(&list[..1], &recs[0]).is_none());
    }

    #[test]
    fn comptes_enregistres() {
        let v = serde_json::to_value(cfg()).unwrap();
        assert!(v["qsl_accounts"].is_string());
        assert_eq!(serde_json::from_value::<Settings>(v).unwrap().qsl_accounts, cfg().qsl_accounts);
        // réglages d'une version précédente : champ absent
        assert!(serde_json::from_str::<Settings>("{}").unwrap().qsl_accounts.is_empty());
    }

    #[test]
    fn lieux_tqsl() {
        let x = "<StationDataFile>\n  <StationData name=\"Maison &amp; jardin\">\n<CALL>F4JCF</CALL><DXCC>227</DXCC></StationData>\n<StationData name=\"Portable\"><CALL>F4JCF/P</CALL></StationData></StationDataFile>";
        let l = tqsl_locations(x);
        assert_eq!(l, [("Maison & jardin".to_string(), "F4JCF".to_string()), ("Portable".into(), "F4JCF/P".into())]);
        assert!(check_location(&l, "Portable", "F4JCF/P").is_ok());
        assert!(check_location(&l, "Portable", "F4JCF").is_err());
        assert!(check_location(&l, "Portable", "FR/F4JCF/P").is_err());
        assert_eq!(file_for_call(std::path::Path::new("/nul/qsl.adi"), "FR/F4JCF/P"), std::path::Path::new("/nul/qsl-FR_F4JCF_P.adi"));
    }

    #[test]
    fn reponse_hrdlog() {
        assert_eq!(hrdlog_error("<?xml version=\"1.0\"?><NewEntryResponse><insert>1</insert></NewEntryResponse>"), None);
        assert_eq!(hrdlog_error("<R><error>Invalid code</error></R>").as_deref(), Some("Invalid code"));
        assert_eq!(hrdlog_error("<R><Error>x</Error></R>").as_deref(), Some("x"));
    }

    /// Faux serveur : une réponse (code, corps) par demande, rend les demandes reçues
    fn serveur(rep: Vec<(u16, &'static str)>) -> (String, std::thread::JoinHandle<Vec<String>>) {
        use std::io::{Read, Write};
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", l.local_addr().unwrap());
        let t = std::thread::spawn(move || {
            rep.into_iter()
                .map(|(code, body)| {
                    let (mut c, _) = l.accept().unwrap();
                    let (mut b, mut buf) = (vec![], [0u8; 4096]);
                    loop {
                        let n = c.read(&mut buf).unwrap();
                        b.extend_from_slice(&buf[..n]);
                        let t = String::from_utf8_lossy(&b).to_string();
                        let len = t.to_lowercase().split_once("content-length: ").and_then(|x| x.1.split("\r\n").next()?.parse::<usize>().ok());
                        if n == 0 || t.find("\r\n\r\n").zip(len).is_some_and(|(h, l)| b.len() >= h + 4 + l) {
                            break;
                        }
                    }
                    write!(c, "HTTP/1.1 {code} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
                    String::from_utf8_lossy(&b).to_string()
                })
                .collect()
        });
        (url, t)
    }

    #[test]
    fn envoi_hamqth() {
        let c = Settings { hamqth_user: "F4JCF".into(), hamqth_password: "secret".into(), qsl_accounts: vec![Account { call: "F4JCF/P".into(), hamqth: true, ..Default::default() }, Account { call: "FR/F4JCF/P".into(), ..Default::default() }], ..cfg() };
        assert_eq!(ready_calls(Service::Hamqth, &c), ["F4JCF", "F4JCF/P"]);
        let p = settings_for(&c, "F4JCF/P").unwrap();
        // accepté, déjà présent, refusé (champ invalide), accepté
        let (url, t) = serveur(vec![(200, r#"{"token":"T1"}"#), (201, "{}"), (409, "{}"), (422, r#"{"detail":"band: invalid"}"#), (201, "{}")]);
        let list = [q("a", "F4JCF/P"), q("b", "F4JCF/P"), q("c", "F4JCF/P"), q("d", "F4JCF/P")];
        let Outcome::Sent(_, ids, msg) = hamqth_upload(&url, &p, &list) else { panic!() };
        assert_eq!(ids, ["a", "b", "d"]);
        assert!(msg.contains("1 y étaient déjà") && msg.contains("1 QSO refusés par HamQTH (DL1ABC : band: invalid)"), "{msg}");
        let req = t.join().unwrap();
        assert!(req[0].starts_with("POST /login ") && req[1].starts_with("POST /log/qso ") && req[1].contains("Bearer T1"));
        let j: serde_json::Value = serde_json::from_str(req[1].split_once("\r\n\r\n").unwrap().1).unwrap();
        assert_eq!(j["callsign"], "F4JCF/P");
        assert_eq!((j["qso"]["call"].as_str(), j["qso"]["qso_date"].as_str(), j["qso"]["mode"].as_str()), (Some("DL1ABC"), Some("20260501"), Some("SSB")));
        // mot de passe refusé ; indicatif non géré : rien n'est marqué envoyé
        let (url, _t) = serveur(vec![(401, "{}")]);
        assert!(matches!(hamqth_upload(&url, &p, &list), Outcome::Error(_, e) if e.contains("mot de passe HamQTH refusé")));
        let (url, _t) = serveur(vec![(200, r#"{"token":"T"}"#), (403, "{}")]);
        assert!(matches!(hamqth_upload(&url, &p, &list), Outcome::Error(_, e) if e.contains("F4JCF/P n'est pas géré")));
    }

    #[test]
    fn envoi_qrzcq() {
        let c = Settings { qrzcq_key: "K".into(), ..cfg() };
        // clé du fixe jamais utilisée pour le portable
        assert_eq!(ready_calls(Service::Qrzcq, &c), ["F4JCF"]);
        let (url, t) = serveur(vec![(200, r#"{"status":"OK","message":"DATA_QUEUED"}"#)]);
        assert!(qrzcq_upload(&url, &c, &[q("a", "F4JCF"), q("b", "F4JCF")]).is_ok());
        assert!(qrzcq_wait() > Duration::from_secs(55));
        let req = t.join().unwrap();
        let j: serde_json::Value = serde_json::from_str(req[0].split_once("\r\n\r\n").unwrap().1).unwrap();
        assert_eq!((j["auth"]["call"].as_str(), j["auth"]["key"].as_str()), (Some("F4JCF"), Some("K")));
        assert_eq!(crate::adif::parse(j["data"]["adif"].as_str().unwrap()).len(), 2);
        let no = |c: u16, t: &str| qrzcq_result(c, &serde_json::from_str(t).unwrap_or_default()).unwrap_err();
        assert!(no(200, r#"{"status":"ERROR","message":"AUTH_FAILED"}"#).contains("AUTH_FAILED"));
        assert_eq!(no(500, "oups"), "QRZCQ a répondu 500");
        assert_eq!(no(200, "<html>"), "réponse inattendue de QRZCQ");
    }

    #[test]
    fn reponse_qrz_logbook() {
        let m = qrz_parse("RESULT=FAIL&REASON=Unable+to+add%3A+duplicate&EXTENDED=\n");
        assert_eq!(m["RESULT"], "FAIL");
        assert_eq!(m["REASON"], "Unable to add: duplicate");
        assert_eq!(m["EXTENDED"], "");
        let m = qrz_parse("RESULT=OK&LOGID=123&COUNT=1");
        assert_eq!(m["LOGID"], "123");
        assert_eq!(qrz_parse("A=50%")["A"], "50%");
    }

    #[test]
    fn reponses_et_rapprochement() {
        assert_eq!(
            eqsl_result("<html><body>Result: 3 out of 3 records added<BR>Warning: ...</body></html>").unwrap(),
            "Result: 3 out of 3 records added"
        );
        assert!(eqsl_result("<b>Error: No match on eQSL_User/eQSL_Pswd</b>").is_err());
        assert_eq!(
            eqsl_link(r#"<A HREF="..\downloadedfiles\f4jcf123.adi">.ADI file</A>"#).unwrap(),
            "https://www.eqsl.cc/downloadedfiles/f4jcf123.adi"
        );
        let qsos = vec![
            Qso { uuid: "a".into(), call: "DL1ABC".into(), start: "2026-05-01 10:00:00".into(), band: "20m".into(), mode: "SSB".into(), ..Default::default() },
            Qso { uuid: "b".into(), call: "DL1ABC".into(), start: "2026-05-01 10:10:00".into(), band: "20m".into(), mode: "FT8".into(), ..Default::default() },
        ];
        let rec = |t: &str, m: &str| -> BTreeMap<String, String> {
            [("CALL", "dl1abc"), ("BAND", "20M"), ("QSO_DATE", "20260501"), ("TIME_ON", t), ("MODE", m)]
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect()
        };
        assert_eq!(find_match(&qsos, &rec("1001", "SSB")).unwrap().uuid, "a");
        assert_eq!(find_match(&qsos, &rec("1002", "FT8")).unwrap().uuid, "b");
        assert_eq!(find_match(&qsos, &rec("1003", "USB")).unwrap().uuid, "a");
        assert!(find_match(&qsos, &rec("1200", "SSB")).is_none());
        let (ct, b) = multipart(&[("a", "1")], "file", "x.adi", b"<eoh>");
        assert!(ct.starts_with("multipart/form-data; boundary="));
        assert!(String::from_utf8(b).unwrap().contains("name=\"file\"; filename=\"x.adi\""));
    }
}

// ---------------------------------------------------------------------------------------------
// Interface : menu QSL, application des résultats, onglet des Paramètres
// ---------------------------------------------------------------------------------------------
use crate::theme;
use eframe::egui::{self, RichText};

fn ex<'a>(q: &'a Qso, k: &str) -> &'a str {
    q.extra.get(k).map(|s| s.as_str()).unwrap_or("")
}

/// Envoi automatique des QSO notés
pub struct Auto {
    pub(crate) next: std::time::Instant,
    /// service et indicatif dont l'envoi en cours a été lancé par l'envoi automatique
    pub(crate) pending: Option<(Service, String)>,
    pub(crate) backoff: std::collections::HashMap<(Service, String), std::time::Instant>,
    rr: usize,
    /// services et indicatifs sans compte déjà signalés
    told: std::collections::HashSet<(Service, String)>,
    /// dernière erreur par service et indicatif (pour ne pas répéter le même message)
    pub(crate) errors: std::collections::HashMap<(Service, String), String>,
    /// retours du réseau déjà pris en compte (netstate::reconnections)
    back: i64,
    /// HRDLog.net « On Air » : dernier envoi (kHz, mode, moment) et envoi en cours
    onair: Option<(u64, String, std::time::Instant)>,
    onair_busy: Arc<std::sync::atomic::AtomicBool>,
}

impl Default for Auto {
    fn default() -> Self {
        Auto { next: std::time::Instant::now(), pending: None, backoff: Default::default(), rr: 0, told: Default::default(), errors: Default::default(), back: 0, onair: None, onair_busy: Default::default() }
    }
}

/// QSO faits sous cet indicatif que l'envoi automatique doit envoyer à ce service
pub fn auto_todo(svc: Service, call: &str, cfg: &Settings, qsos: &[Qso], now_ms: i64) -> Vec<Qso> {
    let Some(since) = cfg.auto_since.get(svc.key()) else { return vec![] };
    let (sf, _) = svc.sent_fields();
    qsos.iter()
        .filter(|q| {
            !q.deleted
                && q.start.as_str() >= since.as_str()
                && ex(q, sf) != "Y"
                && same_call(call, &q.station_callsign)
                // laisse 20 s pour compléter la ligne (nom, locator…) ; le PC qui a noté le QSO envoie le premier
                && now_ms - q.updated_at >= 20_000
                && (q.updated_by == cfg.device_id || now_ms - q.updated_at >= 600_000)
        })
        .take(50)
        .cloned()
        .collect()
}

/// QSO en attente d'envoi automatique vers ce service (tous, sans le délai de 20 s)
pub fn auto_waiting(svc: Service, cfg: &Settings, qsos: &[Qso]) -> usize {
    let Some(since) = cfg.auto_since.get(svc.key()) else { return 0 };
    let (sf, _) = svc.sent_fields();
    let calls = ready_calls(svc, cfg);
    qsos.iter().filter(|q| !q.deleted && q.start.as_str() >= since.as_str() && ex(q, sf) != "Y" && calls.iter().any(|c| same_call(c, &q.station_callsign))).count()
}

/// QSO que l'envoi automatique laisse de côté : ce service n'a pas de compte à leur indicatif (indicatif, nombre)
pub fn auto_blocked(svc: Service, cfg: &Settings, qsos: &[Qso]) -> Vec<(String, usize)> {
    let Some(since) = cfg.auto_since.get(svc.key()) else { return vec![] };
    let (sf, _) = svc.sent_fields();
    let calls = ready_calls(svc, cfg);
    let mut m: BTreeMap<String, usize> = BTreeMap::new();
    for q in qsos.iter().filter(|q| !q.deleted && q.start.as_str() >= since.as_str() && ex(q, sf) != "Y") {
        if !calls.iter().any(|c| same_call(c, &q.station_callsign)) {
            *m.entry(station(q)).or_default() += 1;
        }
    }
    m.into_iter().collect()
}

impl super::App {
    /// Au démarrage : à quel indicatif sont les comptes QSL déjà renseignés (affiché et modifiable dans les Paramètres)
    pub(crate) fn qslnet_init(&mut self) {
        let mut s = self.shared.settings();
        if !s.qsl_call.trim().is_empty() || !ALL.iter().any(|v| v.configured(&s)) {
            return;
        }
        s.qsl_call = main_call(&s);
        if s.qsl_call.is_empty() {
            let op = self.profiles.iter().map(|p| &p.operator).find(|o| !o.trim().is_empty());
            let base = self.profiles.iter().map(|p| &p.station_callsign).find(|c| !c.trim().is_empty() && !c.contains('/'));
            s.qsl_call = op.or(base).map(|c| c.trim().to_uppercase()).unwrap_or_default();
        }
        if !s.qsl_call.is_empty() {
            s.save();
            *self.shared.settings.write().unwrap() = s;
        }
    }

    /// Envoi automatique : appelé à chaque image, agit toutes les 5 s au plus
    pub(crate) fn qslnet_auto(&mut self, ctx: &egui::Context) {
        let now = std::time::Instant::now();
        if now < self.qauto.next || self.qslnet.running.lock().unwrap().is_some() {
            return;
        }
        self.qauto.next = now + std::time::Duration::from_secs(5);
        // hors ligne : les QSO attendent ; au retour du réseau, on réessaie tout de suite
        if !crate::netstate::online() {
            return;
        }
        if crate::netstate::reconnections() != self.qauto.back {
            self.qauto.back = crate::netstate::reconnections();
            self.qauto.backoff.clear();
            self.qauto.errors.clear();
        }
        let cfg = self.shared.settings();
        let now_ms = chrono::Utc::now().timestamp_millis();
        for i in 0..ALL.len() {
            let svc = ALL[(self.qauto.rr + i) % ALL.len()];
            if !svc.auto(&cfg) || (svc == Service::Qrzcq && !qrzcq_wait().is_zero()) {
                continue;
            }
            // un indicatif à la fois, chacun par son compte
            for call in ready_calls(svc, &cfg) {
                let key = (svc, call);
                if self.qauto.backoff.get(&key).is_some_and(|t| now < *t) {
                    continue;
                }
                let todo = auto_todo(svc, &key.1, &cfg, &self.qsos, now_ms);
                if todo.is_empty() {
                    continue;
                }
                self.qauto.rr = (self.qauto.rr + i + 1) % ALL.len();
                self.qauto.pending = Some(key);
                start_upload(&self.qslnet, svc, cfg, todo, ctx.clone());
                return;
            }
        }
        // QSO sans compte à leur indicatif : signalés une fois
        let mut calls: BTreeMap<String, Vec<&str>> = BTreeMap::new();
        for svc in ALL.into_iter().filter(|s| s.auto(&cfg)) {
            for (call, _) in auto_blocked(svc, &cfg, &self.qsos) {
                if self.qauto.told.insert((svc, call.clone())) {
                    calls.entry(call).or_default().push(svc.name());
                }
            }
        }
        if !calls.is_empty() {
            let l: Vec<String> = calls.iter().map(|(c, s)| format!("{} ({})", if c.is_empty() { "?" } else { c }, s.join(", "))).collect();
            self.toast(format!("QSO non envoyés, pas de compte à leur indicatif : {}", l.join(" · ")));
        }
    }

    /// HRDLog.net « On Air » : fréquence et mode du poste, à chaque changement (au plus toutes les 15 s)
    /// et toutes les 10 minutes tant que le poste est relié
    pub(crate) fn hrdlog_onair_tick(&mut self) {
        use std::sync::atomic::Ordering;
        let cfg = self.shared.settings();
        if !cfg.hrdlog_onair || !Service::Hrdlog.configured(&cfg) || !crate::netstate::online() || self.qauto.onair_busy.load(Ordering::Relaxed) {
            return;
        }
        let Some((f, m)) = self.shared.status.lock().unwrap().rig.as_ref().map(|r| (r.freq, r.mode.clone())) else { return };
        if f <= 0.0 {
            return;
        }
        let khz = (f * 1000.0).round() as u64;
        let mode = crate::bands::hamlib_mode(&m).to_string();
        let now = std::time::Instant::now();
        let due = match &self.qauto.onair {
            None => true,
            Some((k, md, t)) if *k != khz || *md != mode => now.duration_since(*t).as_secs() >= 15,
            Some((_, _, t)) => now.duration_since(*t).as_secs() >= 600,
        };
        if !due {
            return;
        }
        self.qauto.onair = Some((khz, mode.clone(), now));
        let busy = self.qauto.onair_busy.clone();
        busy.store(true, Ordering::Relaxed);
        std::thread::spawn(move || {
            if let Err(e) = hrdlog_onair(&cfg, f, &mode) {
                eprintln!("HRDLog On Air : {e}");
            }
            busy.store(false, Ordering::Relaxed);
        });
    }

    /// Entrées du menu QSL
    pub(crate) fn qslnet_menu(&mut self, ui: &mut egui::Ui) {
        let busy = self.qslnet.running.lock().unwrap().clone();
        if let Some(b) = &busy {
            ui.label(RichText::new(crate::i18n::tr(b)).color(theme::CYAN()));
        }
        let targets = self.targets();
        for svc in [Service::Lotw, Service::Eqsl, Service::Clublog, Service::Qrz, Service::Hrdlog, Service::Hamqth, Service::Qrzcq] {
            let (sf, _) = svc.sent_fields();
            let todo: Vec<Qso> = targets.iter().filter(|q| ex(q, sf) != "Y").cloned().collect();
            let label = match svc {
                Service::Lotw => format!("Envoyer à LoTW par TQSL ({} QSO non envoyés)…", todo.len()),
                _ => format!("Envoyer à {} ({} QSO non envoyés)", svc.name(), todo.len()),
            };
            if ui
                .add_enabled(busy.is_none() && !todo.is_empty(), egui::Button::new(crate::i18n::tr(label)))
                .on_hover_text(crate::i18n::tr("QSO de la sélection (ou de la vue) pas encore marqués envoyés à ce service. Chaque indicatif (F4XXX, F4XXX/P…) part par son propre compte. Ils seront marqués envoyés si l'envoi réussit."))
                .clicked()
            {
                ui.close_menu();
                self.qauto.pending = None;
                start_upload(&self.qslnet, svc, self.shared.settings(), todo, ui.ctx().clone());
            }
        }
        for svc in [Service::Lotw, Service::Eqsl] {
            if ui
                .add_enabled(busy.is_none(), egui::Button::new(crate::i18n::tr(format!("Télécharger les confirmations {}", svc.name()))))
                .on_hover_text(crate::i18n::tr("Marque « reçue » les QSO confirmés, depuis le dernier téléchargement"))
                .clicked()
            {
                ui.close_menu();
                self.qauto.pending = None;
                start_download(&self.qslnet, svc, self.shared.settings(), ui.ctx().clone());
            }
        }
    }

    /// Applique les résultats des envois et téléchargements
    pub(crate) fn qslnet_poll(&mut self) {
        let done: Vec<Outcome> = std::mem::take(&mut *self.qslnet.done.lock().unwrap());
        for o in done {
            let auto = self.qauto.pending.take();
            match o {
                Outcome::Error(svc, e) => {
                    if let Some(key) = auto {
                        // nouvel essai dans 10 min ; le message n'est montré qu'une fois
                        self.qauto.backoff.insert(key.clone(), std::time::Instant::now() + std::time::Duration::from_secs(600));
                        if self.qauto.errors.get(&key) != Some(&e) {
                            self.toast(format!("Envoi automatique {} {} : {e} (nouvel essai dans 10 min)", svc.name(), key.1));
                        }
                        self.qauto.errors.insert(key, e);
                    } else {
                        self.toast(format!("{} : {e}", svc.name()));
                    }
                }
                Outcome::Sent(svc, uuids, msg) => {
                    if let Some(key) = &auto {
                        self.qauto.errors.remove(key);
                        self.qauto.backoff.remove(key);
                    }
                    let calls: Vec<String> = self.qsos.iter().filter(|q| uuids.contains(&q.uuid)).map(|q| q.call.clone()).take(3).collect();
                    let (sf, sd) = svc.sent_fields();
                    let set: std::collections::HashSet<String> = uuids.into_iter().collect();
                    let today = chrono::Utc::now().format("%Y%m%d").to_string();
                    let list: Vec<Qso> = self.qsos.iter().filter(|q| set.contains(&q.uuid)).cloned().collect();
                    let n = self.save_changes(list, |q| {
                        q.extra.insert(sf.into(), "Y".into());
                        q.extra.insert(sd.into(), today.clone());
                    });
                    if let Some((_, me)) = &auto {
                        let more = if n > calls.len() { "…" } else { "" };
                        self.toast(format!("Envoyé automatiquement à {} ({me}) : {}{more}", svc.name(), calls.join(", ")));
                    } else {
                        self.toast(format!("{} : {msg} · {n} QSO marqués envoyés", svc.name()));
                    }
                }
                Outcome::Confirmations(svc, recs, msg, accounts) => {
                    let (rf, rd) = match svc {
                        Service::Lotw => ("LOTW_QSL_RCVD", "LOTW_QSLRDATE"),
                        _ => ("EQSL_QSL_RCVD", "EQSL_QSLRDATE"),
                    };
                    let today = chrono::Utc::now().format("%Y%m%d").to_string();
                    let mut hits: Vec<(Qso, String)> = vec![];
                    let mut unknown = 0;
                    for r in &recs {
                        match find_match(&self.qsos, r) {
                            Some(q) if ex(q, rf) != "Y" => {
                                let date = r.get("QSLRDATE").or(r.get("RCVD_DATE")).cloned().unwrap_or_else(|| today.clone());
                                hits.push((q.clone(), date));
                            }
                            Some(_) => {}
                            None => unknown += 1,
                        }
                    }
                    let dates: std::collections::HashMap<String, String> = hits.iter().map(|(q, d)| (q.uuid.clone(), d.clone())).collect();
                    let n = self.save_changes(hits.into_iter().map(|x| x.0).collect(), |q| {
                        q.extra.insert(rf.into(), "Y".into());
                        q.extra.insert(rd.into(), dates.get(&q.uuid).cloned().unwrap_or_default());
                    });
                    let mut ns = self.shared.settings();
                    let since = chrono::Utc::now().format("%Y-%m-%d").to_string();
                    match svc {
                        Service::Lotw => ns.lotw_since = since,
                        _ => {
                            if accounts.iter().any(|c| same_call(c, &main_call(&ns))) {
                                ns.eqsl_since = since.clone();
                            }
                            for a in ns.qsl_accounts.iter_mut().filter(|a| accounts.iter().any(|c| same_call(c, &a.call))) {
                                a.eqsl_since = since.clone();
                            }
                        }
                    }
                    ns.save();
                    *self.shared.settings.write().unwrap() = ns;
                    let mut t = format!("{} : {msg}, {n} QSO marqués reçus", svc.name());
                    if unknown > 0 {
                        t.push_str(&format!(", {unknown} introuvables dans le carnet"));
                    }
                    self.toast(t);
                }
            }
        }
    }

    fn save_changes(&mut self, list: Vec<Qso>, f: impl Fn(&mut Qso)) -> usize {
        let dev = self.device_id();
        let _ = self.db.conn.execute_batch("BEGIN");
        let n = list.len();
        for mut q in list {
            f(&mut q);
            let _ = self.db.save_local(&mut q, &dev);
        }
        let _ = self.db.conn.execute_batch("COMMIT");
        if n > 0 {
            self.local_changed();
        }
        n
    }
}

/// Onglet « QSL en ligne » des Paramètres
pub fn settings_tab(ui: &mut egui::Ui, s: &mut Settings, calls: &[(String, usize)]) {
    egui::ScrollArea::vertical().id_salt("qslnet_set").max_height(390.0).show(ui, |ui| settings_inner(ui, s, calls));
}

/// Comptes des autres indicatifs : un cadre par indicatif, et ceux du carnet qui n'en ont pas encore
fn accounts_ui(ui: &mut egui::Ui, s: &mut Settings, calls: &[(String, usize)]) {
    theme::section(ui, "Autres indicatifs (portable, étranger…)");
    ui.label(RichText::new(crate::i18n::tr("Un compte par indicatif exact. Laissez vide un service que vous n'utilisez pas pour cet indicatif : ses QSO n'y sont pas envoyés, et jamais par le compte d'un autre indicatif.")).small().color(theme::MUTED()));
    let main = main_call(s);
    let mut remove = None;
    for (i, a) in s.qsl_accounts.iter_mut().enumerate() {
        ui.group(|ui| {
            egui::Grid::new(("q_acc", i)).num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
                let field = |ui: &mut egui::Ui, v: &mut String, pw: bool, hint: &str| {
                    ui.add_sized([220.0, 22.0], egui::TextEdit::singleline(v).password(pw).hint_text(RichText::new(crate::i18n::tr(hint)).italics().color(egui::Color32::from_gray(110))));
                };
                ui.label(RichText::new(crate::i18n::tr("Indicatif exact")).strong());
                ui.horizontal(|ui| {
                    field(ui, &mut a.call, false, "F4XXX/P, FR/F4XXX/P");
                    if ui.button("🗑").on_hover_text(crate::i18n::tr("Retirer les comptes de cet indicatif")).clicked() {
                        remove = Some(i);
                    }
                    if !a.call.trim().is_empty() && same_call(&a.call, &main) {
                        ui.colored_label(theme::ORANGE(), crate::i18n::tr("déjà l'indicatif des comptes ci-dessus"));
                    }
                });
                ui.end_row();
                ui.label(crate::i18n::tr("Lieu de station TQSL"));
                ui.horizontal(|ui| {
                    field(ui, &mut a.tqsl_location, false, "nom exact du lieu dans TQSL");
                    if ui.add_enabled(!a.call.trim().is_empty(), egui::Button::new(crate::i18n::tr("Chercher"))).on_hover_text(crate::i18n::tr("Reprend le lieu de station créé dans TQSL pour cet indicatif")).clicked() {
                        if let Some(l) = read_tqsl_locations().unwrap_or_default().into_iter().find(|l| same_call(&l.1, &a.call)) {
                            a.tqsl_location = l.0;
                        }
                    }
                });
                ui.end_row();
                ui.label(crate::i18n::tr("Mot de passe eQSL"));
                field(ui, &mut a.eqsl_password, true, "");
                ui.end_row();
                ui.label(crate::i18n::tr("Surnom du QTH (eQSL)"));
                field(ui, &mut a.eqsl_nick, false, "facultatif, si plusieurs QTH");
                ui.end_row();
                ui.label(crate::i18n::tr("Clé API du carnet QRZ"));
                field(ui, &mut a.qrz_key, true, "");
                ui.end_row();
                ui.label(crate::i18n::tr("Code d'envoi HRDLog.net"));
                field(ui, &mut a.hrdlog_code, true, "");
                ui.end_row();
                ui.label(crate::i18n::tr("Clé API QRZCQ"));
                field(ui, &mut a.qrzcq_key, true, "");
                ui.end_row();
                ui.label("Club Log");
                ui.checkbox(&mut a.clublog, crate::i18n::tr("cet indicatif est dans mon compte Club Log (même jeton)"));
                ui.end_row();
                ui.label("HamQTH");
                ui.checkbox(&mut a.hamqth, crate::i18n::tr("mon compte HamQTH gère aussi cet indicatif"));
                ui.end_row();
            });
        });
        ui.add_space(4.0);
    }
    if let Some(i) = remove {
        s.qsl_accounts.remove(i);
    }
    ui.horizontal_wrapped(|ui| {
        for (c, n) in calls.iter().filter(|(c, _)| !same_call(c, &main)) {
            if !s.qsl_accounts.iter().any(|a| same_call(&a.call, c)) && ui.button(crate::i18n::tr(format!("+ {c} ({n} QSO au carnet)"))).clicked() {
                s.qsl_accounts.push(Account { call: c.clone(), ..Default::default() });
            }
        }
        if ui.button(crate::i18n::tr("+ Autre indicatif")).clicked() {
            s.qsl_accounts.push(Account::default());
        }
    });
}

fn settings_inner(ui: &mut egui::Ui, s: &mut Settings, calls: &[(String, usize)]) {
    let pw = |ui: &mut egui::Ui, v: &mut String| {
        ui.add_sized([220.0, 22.0], egui::TextEdit::singleline(v).password(true));
    };
    let tx = |ui: &mut egui::Ui, v: &mut String, hint: &str| {
        ui.add_sized([220.0, 22.0], egui::TextEdit::singleline(v).hint_text(RichText::new(crate::i18n::tr(hint)).italics().color(egui::Color32::from_gray(110))));
    };
    theme::section(ui, "Indicatif de ces comptes");
    ui.horizontal(|ui| {
        ui.label(crate::i18n::tr("Indicatif exact"));
        let hint = { let m = main_call(s); if m.is_empty() { "F4XXX".to_string() } else { m } };
        tx(ui, &mut s.qsl_call, &hint);
        if main_call(s).is_empty() {
            ui.colored_label(theme::ORANGE(), crate::i18n::tr("à renseigner : rien n'est envoyé sans lui"));
        }
    });
    ui.label(RichText::new(crate::i18n::tr("F4XXX, F4XXX/P et FR/F4XXX/P sont trois indicatifs différents. Les comptes ci-dessous n'envoient que les QSO faits exactement sous cet indicatif ; les autres se règlent plus bas, dans « Autres indicatifs ».")).small().color(theme::MUTED()));
    for svc in [Service::Eqsl, Service::Clublog, Service::Hrdlog] {
        if let Some(o) = other_owner(svc, s) {
            ui.colored_label(theme::ORANGE(), crate::i18n::tr(format!("Compte {} à l'indicatif {o}, pas {} : aucun envoi. Déplacez-le dans « Autres indicatifs ».", svc.name(), main_call(s))));
        }
    }
    ui.add_space(6.0);
    theme::section(ui, "LoTW (ARRL)");
    egui::Grid::new("q_lotw").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
        ui.label(crate::i18n::tr("Identifiant LoTW"));
        tx(ui, &mut s.lotw_user, "F4XXX");
        ui.end_row();
        ui.label(crate::i18n::tr("Mot de passe LoTW"));
        pw(ui, &mut s.lotw_password);
        ui.end_row();
        ui.label(crate::i18n::tr("TQSL"));
        ui.horizontal(|ui| {
            tx(ui, &mut s.tqsl_path, &default_tqsl());
            if ui.button("…").clicked() {
                if let Some(p) = rfd::FileDialog::new().pick_file() {
                    s.tqsl_path = p.display().to_string();
                }
            }
        });
        ui.end_row();
        ui.label(crate::i18n::tr("Lieu de station TQSL"));
        tx(ui, &mut s.tqsl_location, "nom exact du lieu dans TQSL");
        ui.end_row();
    });
    ui.label(RichText::new(crate::i18n::tr("L'envoi passe par TQSL (gratuit, ARRL) avec votre certificat : créez d'abord dans TQSL un « lieu de station » (Station › Add Station Location) et recopiez son nom exact ici : sans lui, l'envoi est refusé. Le mot de passe LoTW (site web) sert à télécharger les confirmations.")).small().color(theme::MUTED()));
    ui.add_space(6.0);
    theme::section(ui, "eQSL");
    egui::Grid::new("q_eqsl").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
        ui.label(crate::i18n::tr("Identifiant eQSL"));
        tx(ui, &mut s.eqsl_user, "F4XXX");
        ui.end_row();
        ui.label(crate::i18n::tr("Mot de passe eQSL"));
        pw(ui, &mut s.eqsl_password);
        ui.end_row();
        ui.label(crate::i18n::tr("Surnom du QTH"));
        tx(ui, &mut s.eqsl_nick, "facultatif, si plusieurs QTH");
        ui.end_row();
    });
    ui.add_space(6.0);
    theme::section(ui, "Club Log");
    egui::Grid::new("q_cl").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
        ui.label(crate::i18n::tr("Indicatif du log"));
        tx(ui, &mut s.clublog_call, "F4XXX");
        ui.end_row();
        ui.label(crate::i18n::tr("Jeton (token)"));
        pw(ui, &mut s.clublog_token);
        ui.end_row();
    });
    ui.label(RichText::new(crate::i18n::tr("Sur clublog.org : Settings › API › Tokens, tapez « OndeLog » dans Label puis Create token, et collez ici le jeton (il commence par cl_). Ni e-mail ni mot de passe ne sont nécessaires.")).small().color(theme::MUTED()));
    ui.add_space(6.0);
    theme::section(ui, "QRZ Logbook");
    egui::Grid::new("q_qrzlog").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
        ui.label(crate::i18n::tr("Clé API du carnet"));
        ui.horizontal(|ui| {
            pw(ui, &mut s.qrz_logbook_key);
            let running = matches!(*KEY_TEST.lock().unwrap(), Some(None));
            if ui.add_enabled(!running && !s.qrz_logbook_key.trim().is_empty(), egui::Button::new(crate::i18n::tr("Tester la clé"))).clicked() {
                *KEY_TEST.lock().unwrap() = Some(None);
                let (key, ctx) = (s.qrz_logbook_key.clone(), ui.ctx().clone());
                std::thread::spawn(move || {
                    let r = qrz_status(&key);
                    *KEY_TEST.lock().unwrap() = Some(Some(r));
                    ctx.request_repaint();
                });
            }
            if running {
                ui.spinner();
            }
        });
        ui.end_row();
    });
    if let Some(Some(r)) = &*KEY_TEST.lock().unwrap() {
        match r {
            Ok(m) => ui.colored_label(theme::GREEN(), crate::i18n::tr(m)),
            Err(e) => ui.colored_label(theme::RED(), crate::i18n::tr(e)),
        };
    }
    ui.label(RichText::new(crate::i18n::tr("Sur qrz.com : Logbook, puis Settings (en bas à gauche du carnet) : la clé est sous « API Access Key ». Ce n'est pas le mot de passe de recherche. QRZ n'accepte l'envoi par logiciel qu'avec un abonnement XML ou plus.")).small().color(theme::MUTED()));
    ui.add_space(6.0);
    theme::section(ui, "HRDLog.net");
    egui::Grid::new("q_hrdlog").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
        ui.label(crate::i18n::tr("Indicatif du carnet"));
        tx(ui, &mut s.hrdlog_call, "F4XXX");
        ui.end_row();
        ui.label(crate::i18n::tr("Code d'envoi (Upload code)"));
        pw(ui, &mut s.hrdlog_code);
        ui.end_row();
    });
    ui.checkbox(&mut s.hrdlog_onair, crate::i18n::tr("Afficher « On Air » sur HRDLog.net (fréquence et mode du poste)"));
    ui.label(RichText::new(crate::i18n::tr("Sur hrdlog.net : le « Upload code » est envoyé par e-mail à l'inscription et visible dans le profil. Ce n'est pas le mot de passe du site.")).small().color(theme::MUTED()));
    ui.add_space(6.0);
    theme::section(ui, "HamQTH");
    egui::Grid::new("q_hamqth").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
        ui.label(crate::i18n::tr("Identifiant HamQTH"));
        tx(ui, &mut s.hamqth_user, "F4XXX");
        ui.end_row();
        ui.label(crate::i18n::tr("Mot de passe HamQTH"));
        pw(ui, &mut s.hamqth_password);
        ui.end_row();
    });
    ui.label(RichText::new(crate::i18n::tr("C'est le même compte que pour la recherche du nom (Paramètres › Recherche) : s'il y est déjà renseigné, il n'y a rien à ajouter.")).small().color(theme::MUTED()));
    ui.add_space(6.0);
    theme::section(ui, "QRZCQ");
    egui::Grid::new("q_qrzcq").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
        ui.label(crate::i18n::tr("Clé API QRZCQ"));
        pw(ui, &mut s.qrzcq_key);
        ui.end_row();
    });
    ui.label(RichText::new(crate::i18n::tr("La clé API (API-Key) de votre compte qrzcq.com, pas le mot de passe de recherche. QRZCQ accepte un envoi par minute : les QSO partent groupés, puis le site les importe.")).small().color(theme::MUTED()));
    ui.add_space(6.0);
    accounts_ui(ui, s, calls);
    ui.add_space(6.0);
    theme::section(ui, "Envoi automatique des QSO notés");
    ui.label(RichText::new(crate::i18n::tr("Chaque QSO noté sur ce PC part tout seul, environ 20 secondes après avoir été noté (le temps de compléter la ligne), puis est marqué envoyé. Seuls les QSO notés après la mise en route sont concernés : pour l'ancien carnet, utilisez le menu QSL. Sans Internet, l'envoi attend et repart dès que possible.")).small().color(theme::MUTED()));
    for svc in ALL {
        ui.horizontal(|ui| {
            let was = svc.auto(s);
            let mut on = was;
            ui.checkbox(&mut on, crate::i18n::tr(format!("Envoyer automatiquement à {}", svc.name())));
            if on != was {
                *svc.auto_mut(s) = on;
                if on {
                    s.auto_since.insert(svc.key().into(), chrono::Utc::now().format("%Y-%m-%d %H:%M:%S").to_string());
                }
            }
            if on {
                if ready_calls(svc, s).is_empty() {
                    ui.colored_label(theme::ORANGE(), crate::i18n::tr("réglages ci-dessus à compléter"));
                } else if let Some(d) = s.auto_since.get(svc.key()) {
                    ui.label(RichText::new(crate::i18n::tr(format!("QSO notés depuis le {} UTC", d.get(..16).unwrap_or(d)))).small().color(theme::MUTED()));
                }
            }
        });
    }
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.label(RichText::new(crate::i18n::tr(format!(
            "Derniers téléchargements : LoTW {}, eQSL {}",
            if s.lotw_since.is_empty() { "jamais" } else { &s.lotw_since },
            if s.eqsl_since.is_empty() { "jamais" } else { &s.eqsl_since }
        ))).small().color(theme::MUTED()));
        if ui.small_button(crate::i18n::tr("Tout retélécharger")).on_hover_text(crate::i18n::tr("Le prochain téléchargement reprendra toutes les confirmations")).clicked() {
            s.lotw_since.clear();
            s.eqsl_since.clear();
            s.qsl_accounts.iter_mut().for_each(|a| a.eqsl_since.clear());
        }
    });
}

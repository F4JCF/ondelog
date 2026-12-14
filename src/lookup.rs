//! Recherche du nom, prénom, QTH et locator d'un indicatif sur QRZ.com, HamQTH.com et QRZCQ.com.
use crate::settings::Settings;
use crate::shared::Shared;
use std::collections::HashMap;
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Info {
    pub call: String,
    pub first_name: String,
    pub last_name: String,
    pub qth: String,
    pub grid: String,
    pub country: String,
    pub dxcc: String,
    pub source: &'static str,
    /// adresse de la photo de la station (QRZ.com, HamQTH) et l'image téléchargée
    pub image: String,
    pub photo: Option<Arc<Vec<u8>>>,
    /// service qui a fourni la photo, s'il diffère de la source
    pub photo_source: &'static str,
    /// État (USA), code postal et île IOTA, pour le suivi des diplômes
    pub state: String,
    pub zip: String,
    pub iota: String,
}

const PROVIDERS: [(&str, &str); 3] = [("qrz", "QRZ.com"), ("hamqth", "HamQTH"), ("qrzcq", "QRZCQ")];

impl Info {
    pub fn full_name(&self) -> String {
        format!("{} {}", self.first_name.trim(), self.last_name.trim())
            .trim()
            .to_string()
    }
}

/// Valeur du premier élément <tag>…</tag> (sans tenir compte des espaces de noms)
pub fn tag(xml: &str, name: &str) -> Option<String> {
    let open = format!("<{name}>");
    let close = format!("</{name}>");
    let s = xml.find(&open)? + open.len();
    let e = xml[s..].find(&close)? + s;
    let v = xml[s..e]
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&#39;", "'");
    let v = v.trim();
    (!v.is_empty()).then(|| v.to_string())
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

pub fn parse_qrz(xml: &str, call: &str) -> Result<Info, String> {
    if xml.contains("<Callsign>") {
        let mut first = tag(xml, "fname").unwrap_or_default();
        if let Some(nick) = tag(xml, "nickname") {
            if first.is_empty() {
                first = nick;
            }
        }
        return Ok(Info {
            call: call.into(),
            first_name: first,
            last_name: tag(xml, "name").unwrap_or_default(),
            qth: tag(xml, "addr2").unwrap_or_default(),
            grid: tag(xml, "grid").unwrap_or_default().to_uppercase(),
            country: tag(xml, "country").unwrap_or_default(),
            dxcc: tag(xml, "dxcc").unwrap_or_default(),
            source: "QRZ.com",
            image: tag(xml, "image").unwrap_or_default(),
            photo: None,
            photo_source: "",
            state: tag(xml, "state").unwrap_or_default(),
            zip: tag(xml, "zip").unwrap_or_default(),
            iota: tag(xml, "iota").unwrap_or_default(),
        });
    }
    Err(tag(xml, "Error").unwrap_or_else(|| "réponse inattendue".into()))
}

pub fn parse_hamqth(xml: &str, call: &str) -> Result<Info, String> {
    if xml.contains("<search>") {
        let adr_name = tag(xml, "adr_name").unwrap_or_default();
        let nick = tag(xml, "nick").unwrap_or_default();
        let (first, last) = if !adr_name.is_empty() {
            match adr_name.split_once(' ') {
                Some((f, l)) => (f.to_string(), l.to_string()),
                None => (adr_name.clone(), String::new()),
            }
        } else {
            (nick, String::new())
        };
        return Ok(Info {
            call: call.into(),
            first_name: first,
            last_name: last,
            qth: tag(xml, "qth")
                .or_else(|| tag(xml, "adr_city"))
                .unwrap_or_default(),
            grid: tag(xml, "grid").unwrap_or_default().to_uppercase(),
            country: tag(xml, "country").unwrap_or_default(),
            dxcc: tag(xml, "adif").unwrap_or_default(),
            source: "HamQTH",
            image: tag(xml, "picture").unwrap_or_default(),
            photo: None,
            photo_source: "",
            state: tag(xml, "us_state").unwrap_or_default(),
            zip: tag(xml, "adr_zip").unwrap_or_default(),
            iota: tag(xml, "iota").unwrap_or_default(),
        });
    }
    Err(tag(xml, "error").unwrap_or_else(|| "réponse inattendue".into()))
}

pub fn parse_qrzcq(xml: &str, call: &str) -> Result<Info, String> {
    if xml.contains("<Callsign>") {
        let name = tag(xml, "name").unwrap_or_default();
        let first = tag(xml, "first_name").or_else(|| tag(xml, "fname"));
        let (first, last) = match first {
            Some(f) => (f, name),
            None => match name.split_once(' ') {
                Some((f, l)) => (f.to_string(), l.to_string()),
                None => (name, String::new()),
            },
        };
        return Ok(Info {
            call: call.into(),
            first_name: first,
            last_name: last,
            qth: tag(xml, "qth")
                .or_else(|| tag(xml, "city"))
                .unwrap_or_default(),
            grid: tag(xml, "locator").unwrap_or_default().to_uppercase(),
            country: tag(xml, "country").unwrap_or_default(),
            dxcc: tag(xml, "dxcc").unwrap_or_default(),
            source: "QRZCQ",
            image: tag(xml, "image").or_else(|| tag(xml, "picture")).unwrap_or_default(),
            photo: None,
            photo_source: "",
            state: tag(xml, "state").unwrap_or_default(),
            zip: tag(xml, "zip").or_else(|| tag(xml, "postcode")).unwrap_or_default(),
            iota: tag(xml, "iota").unwrap_or_default(),
        });
    }
    Err(tag(xml, "Error").unwrap_or_else(|| "réponse inattendue".into()))
}

#[derive(Default)]
struct Sessions {
    qrz: Option<String>,
    hamqth: Option<String>,
    qrzcq: Option<String>,
}

pub const AGENT: &str = concat!("OndeLog-", env!("CARGO_PKG_VERSION"));

fn get(agent: &ureq::Agent, url: &str) -> Result<String, String> {
    agent
        .get(url)
        .call()
        .map_err(|e| format!("{}", e.kind()))?
        .into_string()
        .map_err(|e| e.to_string())
}

fn is_session_error(e: &str) -> bool {
    let l = e.to_lowercase();
    l.contains("session") || l.contains("timeout") || l.contains("expired")
}

fn one(
    agent: &ureq::Agent,
    s: &mut Sessions,
    cfg: &Settings,
    provider: &str,
    call: &str,
) -> Result<Info, String> {
    let c = enc(call);
    for attempt in 0..2 {
        let res = match provider {
            "qrz" => {
                if cfg.qrz_user.is_empty() {
                    return Err("non configuré".into());
                }
                if s.qrz.is_none() {
                    let x = get(agent, &format!("https://xmldata.qrz.com/xml/current/?username={};password={};agent={AGENT}", enc(&cfg.qrz_user), enc(&cfg.qrz_password)))?;
                    s.qrz = Some(tag(&x, "Key").ok_or_else(|| {
                        tag(&x, "Error").unwrap_or_else(|| "connexion refusée".into())
                    })?);
                }
                let x = get(
                    agent,
                    &format!(
                        "https://xmldata.qrz.com/xml/current/?s={};callsign={c}",
                        s.qrz.as_ref().unwrap()
                    ),
                )?;
                if tag(&x, "Key").is_none() {
                    s.qrz = None;
                }
                parse_qrz(&x, call)
            }
            "hamqth" => {
                if cfg.hamqth_user.is_empty() {
                    return Err("non configuré".into());
                }
                if s.hamqth.is_none() {
                    let x = get(
                        agent,
                        &format!(
                            "https://www.hamqth.com/xml.php?u={}&p={}",
                            enc(&cfg.hamqth_user),
                            enc(&cfg.hamqth_password)
                        ),
                    )?;
                    s.hamqth = Some(tag(&x, "session_id").ok_or_else(|| {
                        tag(&x, "error").unwrap_or_else(|| "connexion refusée".into())
                    })?);
                }
                let x = get(
                    agent,
                    &format!(
                        "https://www.hamqth.com/xml.php?id={}&callsign={c}&prg=OndeLog",
                        s.hamqth.as_ref().unwrap()
                    ),
                )?;
                parse_hamqth(&x, call)
            }
            "qrzcq" => {
                if cfg.qrzcq_user.is_empty() {
                    return Err("non configuré".into());
                }
                if s.qrzcq.is_none() {
                    let x = get(
                        agent,
                        &format!(
                            "https://ssl.qrzcq.com/xml?username={}&password={}&agent={AGENT}",
                            enc(&cfg.qrzcq_user),
                            enc(&cfg.qrzcq_password)
                        ),
                    )?;
                    s.qrzcq = Some(tag(&x, "Key").ok_or_else(|| {
                        tag(&x, "Error").unwrap_or_else(|| "connexion refusée".into())
                    })?);
                }
                let x = get(
                    agent,
                    &format!(
                        "https://ssl.qrzcq.com/xml?s={}&callsign={c}&agent={AGENT}",
                        s.qrzcq.as_ref().unwrap()
                    ),
                )?;
                parse_qrzcq(&x, call)
            }
            _ => return Err("inconnu".into()),
        };
        match res {
            Err(e) if attempt == 0 && is_session_error(&e) => {
                match provider {
                    "qrz" => s.qrz = None,
                    "hamqth" => s.hamqth = None,
                    _ => s.qrzcq = None,
                }
                continue;
            }
            r => return r,
        }
    }
    Err("session refusée".into())
}

/// Photo de la station (3 Mo au plus)
fn photo(agent: &ureq::Agent, url: &str) -> Option<Vec<u8>> {
    use std::io::Read;
    let r = agent.get(url).call().ok()?;
    let mut b = vec![];
    r.into_reader().take(3_000_000).read_to_end(&mut b).ok()?;
    (b.len() > 100).then_some(b)
}

/// Recherche groupée (QSO saisis sans internet) : avancement et résultats
#[derive(Clone, Default)]
pub struct Batch {
    /// (faits, total) pendant la recherche
    pub progress: Arc<Mutex<Option<(usize, usize)>>>,
    /// uuid des QSO visés et fiches trouvées par indicatif
    pub result: Arc<Mutex<Option<(Vec<String>, HashMap<String, Info>, usize)>>>,
}

impl Batch {
    pub fn start(&self, cfg: Settings, uuids: Vec<String>, calls: Vec<String>, ctx: eframe::egui::Context) {
        let me = self.clone();
        *me.progress.lock().unwrap() = Some((0, calls.len()));
        std::thread::spawn(move || {
            let agent = ureq::AgentBuilder::new()
                .timeout(Duration::from_secs(8))
                .user_agent(AGENT)
                .build();
            let mut sessions = Sessions::default();
            let mut found = HashMap::new();
            let mut errors = 0;
            for (n, call) in calls.iter().enumerate() {
                for p in &cfg.lookup_order {
                    match one(&agent, &mut sessions, &cfg, p, call) {
                        Ok(i) => {
                            found.insert(call.clone(), i);
                            break;
                        }
                        Err(e) if e == "non configuré" => {}
                        Err(_) => {}
                    }
                }
                if !found.contains_key(call) {
                    errors += 1;
                }
                *me.progress.lock().unwrap() = Some((n + 1, calls.len()));
                ctx.request_repaint();
            }
            *me.result.lock().unwrap() = Some((uuids, found, errors));
            *me.progress.lock().unwrap() = None;
            ctx.request_repaint();
        });
    }
}

pub struct Lookup {
    tx: Sender<String>,
    pub results: Arc<Mutex<HashMap<String, Result<Info, String>>>>,
}

impl Lookup {
    pub fn start(sh: Arc<Shared>) -> Lookup {
        let (tx, rx): (Sender<String>, Receiver<String>) = std::sync::mpsc::channel();
        let results: Arc<Mutex<HashMap<String, Result<Info, String>>>> = Default::default();
        let res = results.clone();
        std::thread::spawn(move || {
            let agent = ureq::AgentBuilder::new()
                .timeout(Duration::from_secs(8))
                .user_agent(AGENT)
                .build();
            let mut sessions = Sessions::default();
            while let Ok(mut call) = rx.recv() {
                // ne garder que la dernière demande en attente (frappe rapide)
                while let Ok(c) = rx.try_recv() {
                    call = c;
                }
                if res.lock().unwrap().contains_key(&call) {
                    continue;
                }
                let cfg = sh.settings();
                let mut errors = vec![];
                let mut found: Option<Info> = None;
                for p in &cfg.lookup_order {
                    match one(&agent, &mut sessions, &cfg, p, &call) {
                        Ok(i) => {
                            found = Some(i);
                            break;
                        }
                        Err(e) if e == "non configuré" => {}
                        Err(e) => errors.push(format!("{p} : {e}")),
                    }
                }
                // photo : le premier service qui en fournit une (QRZ.com sans abonnement XML n'en donne pas)
                if let Some(i) = found.as_mut().filter(|_| cfg.lookup_photo) {
                    if i.image.starts_with("http") {
                        i.photo = photo(&agent, &i.image).map(Arc::new);
                    }
                    for p in &cfg.lookup_order {
                        if i.photo.is_some() {
                            break;
                        }
                        if PROVIDERS.iter().any(|(k, n)| k == p && *n == i.source) {
                            continue;
                        }
                        if let Ok(o) = one(&agent, &mut sessions, &cfg, p, &call) {
                            if o.image.starts_with("http") {
                                i.photo = photo(&agent, &o.image).map(Arc::new);
                                if i.photo.is_some() {
                                    i.image = o.image.clone();
                                    i.photo_source = o.source;
                                }
                            }
                        }
                    }
                }
                let r = found.ok_or_else(|| {
                    if errors.is_empty() {
                        "aucun service configuré".to_string()
                    } else {
                        errors.join(" ; ")
                    }
                });
                res.lock().unwrap().insert(call, r);
                sh.ctx.request_repaint();
            }
        });
        Lookup { tx, results }
    }

    pub fn request(&self, call: &str) {
        let _ = self.tx.send(call.to_string());
    }

    pub fn get(&self, call: &str) -> Option<Result<Info, String>> {
        self.results.lock().unwrap().get(call).cloned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parsers() {
        let qrz = r#"<?xml version="1.0" ?><QRZDatabase version="1.34" xmlns="http://xmldata.qrz.com"><Callsign><call>F5ABC</call><fname>Jean</fname><name>DUPONT</name><addr2>Lyon</addr2><grid>JN25DS</grid><country>France</country><dxcc>227</dxcc><image>https://cdn-xml.qrz.com/c/f5abc/photo.jpg</image></Callsign><Session><Key>abc</Key></Session></QRZDatabase>"#;
        let i = parse_qrz(qrz, "F5ABC").unwrap();
        assert_eq!(i.full_name(), "Jean DUPONT");
        assert_eq!(i.qth, "Lyon");
        assert_eq!(i.grid, "JN25DS");
        assert_eq!(i.image, "https://cdn-xml.qrz.com/c/f5abc/photo.jpg");
        let err =
            r#"<QRZDatabase><Session><Error>Not found: XX1XX</Error></Session></QRZDatabase>"#;
        assert_eq!(parse_qrz(err, "XX1XX").unwrap_err(), "Not found: XX1XX");

        let hq = r#"<?xml version="1.0"?><HamQTH version="2.8" xmlns="https://www.hamqth.com"><search><callsign>ok2cqr</callsign><nick>Petr</nick><qth>Neratovice</qth><country>Czech Republic</country><adif>503</adif><grid>jo70gg</grid><adr_name>Petr Hlozek</adr_name></search></HamQTH>"#;
        let i = parse_hamqth(hq, "OK2CQR").unwrap();
        assert_eq!(
            (i.first_name.as_str(), i.last_name.as_str(), i.grid.as_str()),
            ("Petr", "Hlozek", "JO70GG")
        );

        let cq = r#"<?xml version="1.0" encoding="utf-8" ?><QRZCQDatabase version="1.00" xmlns="http://qrzcq.com"><Callsign><call>DL1ABC</call><name>Hans Muller</name><qth>Berlin</qth><locator>JO62QM</locator><country>Germany</country><dxcc>230</dxcc></Callsign><Session><Key>k</Key></Session></QRZCQDatabase>"#;
        let i = parse_qrzcq(cq, "DL1ABC").unwrap();
        assert_eq!(
            (i.first_name.as_str(), i.last_name.as_str(), i.qth.as_str()),
            ("Hans", "Muller", "Berlin")
        );
    }
}

//! Synchronisation par Nextcloud (WebDAV), pour les appareils qui ne se voient pas sur le réseau local
//! (téléphone sur le terrain, PC éteint…).
//!
//! Chaque appareil dépose ses modifications dans `<dossier>/synchro/<identifiant>/` sous forme de
//! fichiers `TTTTTTTTTTTT-FFFFFFFFFFFF.json` (numéros de séquence local : du n° F exclu au n° T inclus),
//! et lit ceux des autres appareils qu'il n'a pas encore lus. Le contenu est signé (HMAC-SHA256) avec la
//! clé de synchro : seuls les appareils de la même clé se comprennent. Mêmes règles que la synchro
//! locale : la modification la plus récente gagne, les suppressions se propagent.
//! Format partagé avec l'appli Android (android/…/CloudSync.kt) : le garder identique des deux côtés.

use crate::backup::Dav;
use crate::db::{Db, Profile, Qso};
use crate::settings::Settings;
use crate::shared::Shared;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Au-delà de ce nombre de fichiers, l'appareil regroupe tout dans un seul fichier
const COMPACT_AT: usize = 40;

/// Nom d'un fichier de modifications -> (jusqu'à, depuis)
pub fn parse_name(n: &str) -> Option<(i64, i64)> {
    let b = n.strip_suffix(".json")?;
    let (t, f) = b.split_once('-')?;
    if t.len() != 12 || f.len() != 12 {
        return None;
    }
    Some((t.parse().ok()?, f.parse().ok()?))
}

fn file_name(to: i64, from: i64) -> String {
    format!("{to:012}-{from:012}.json")
}

/// Contenu signé d'un fichier
pub fn seal(key: &str, payload: &Value) -> String {
    let p = payload.to_string();
    json!({"app":"ondelog","v":1,"group":crate::sync::group_id(key),
        "mac":crate::sync::mac(key, &p),"payload":p})
    .to_string()
}

/// Vérifie et ouvre un fichier ; None si autre clé ou abîmé
pub fn open_sealed(key: &str, data: &[u8]) -> Option<Value> {
    let v: Value = serde_json::from_slice(data).ok()?;
    if v.get("group")?.as_str()? != crate::sync::group_id(key) {
        return None;
    }
    let p = v.get("payload")?.as_str()?;
    if !crate::sync::verify(key, p, v.get("mac")?.as_str()?) {
        return None;
    }
    serde_json::from_str(p).ok()
}

fn is_device_dir(n: &str) -> bool {
    n.len() >= 8 && n.len() <= 64 && n.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

/// Hachage des profils, opérations et matériel (pour savoir s'ils ont changé depuis le dernier envoi)
fn meta_hash(db: &Db) -> String {
    use sha2::Digest;
    let mut p = db.profiles(true);
    p.sort_by(|a, b| a.name.cmp(&b.name));
    let mut o = db.operations(true);
    o.sort_by(|a, b| a.uuid.cmp(&b.uuid));
    let mut g = db.gear(true);
    g.sort_by(|a, b| a.uuid.cmp(&b.uuid));
    let t = json!([p.iter().map(|x| (&x.name, x.updated_at)).collect::<Vec<_>>(),
        o.iter().map(|x| (&x.uuid, x.updated_at)).collect::<Vec<_>>(),
        g.iter().map(|x| (&x.uuid, x.updated_at)).collect::<Vec<_>>()]);
    hex::encode(&sha2::Sha256::digest(t.to_string().as_bytes())[..8])
}

/// Bilan d'un passage
#[derive(Debug, Default, PartialEq)]
pub struct Report {
    pub received: usize,
    pub sent: usize,
    pub devices: usize,
}

/// Un passage complet : lecture des autres appareils puis envoi de nos modifications.
pub fn run_once(db: &mut Db, cfg: &Settings) -> Result<Report, String> {
    let key = cfg.sync_key.clone();
    if key.is_empty() {
        return Err("clé de synchro vide".into());
    }
    let root = Dav::with_sub(cfg, "synchro");
    root.check()?;
    let me = Dav::with_sub(cfg, &format!("synchro/{}", cfg.device_id));
    me.ensure_folder()?;
    let mut rep = Report::default();
    // 1) Lecture
    let mut pulled: HashSet<(String, i64)> = HashSet::new();
    let mut devices: Vec<String> = root
        .list()
        .into_iter()
        .filter(|n| is_device_dir(n) && *n != cfg.device_id)
        .collect();
    devices.sort();
    devices.dedup();
    for dev in devices {
        let d = Dav::with_sub(cfg, &format!("synchro/{dev}"));
        let seen_key = format!("cloud_seen:{dev}");
        let seen: i64 = db.meta_get(&seen_key).and_then(|s| s.parse().ok()).unwrap_or(0);
        let mut files: Vec<(i64, i64, String)> = d
            .list()
            .into_iter()
            .filter_map(|n| parse_name(&n).map(|(t, f)| (t, f, n)))
            .collect();
        files.sort();
        files.dedup();
        if !files.is_empty() {
            rep.devices += 1;
        }
        // si un fichier complet couvre tout ce qui nous manque, lui seul suffit
        let full = files.iter().filter(|(t, f, _)| *f == 0 && *t > seen).last().cloned();
        let todo: Vec<&(i64, i64, String)> = files
            .iter()
            .filter(|(t, f, _)| *t > seen && full.as_ref().map_or(true, |(ft, _, _)| *f >= *ft || (*t, *f) == (*ft, 0)))
            .collect();
        let mut upto = seen;
        for (t, _, n) in todo {
            let data = d.get(n)?;
            let Some(v) = open_sealed(&key, &data) else {
                // autre clé : on l'ignore pour de bon
                upto = upto.max(*t);
                continue;
            };
            let rows: Vec<Qso> = serde_json::from_value(v.get("rows").cloned().unwrap_or(json!([]))).unwrap_or_default();
            let profiles: Vec<Profile> = serde_json::from_value(v.get("profiles").cloned().unwrap_or(json!([]))).unwrap_or_default();
            let ops: Vec<crate::db::Operation> = serde_json::from_value(v.get("operations").cloned().unwrap_or(json!([]))).unwrap_or_default();
            let gear: Vec<crate::gear::Gear> = serde_json::from_value(v.get("gear").cloned().unwrap_or(json!([]))).unwrap_or_default();
            for q in &rows {
                pulled.insert((q.uuid.clone(), q.updated_at));
            }
            rep.received += db.merge_many(&rows).map_err(|e| e.to_string())?;
            db.merge_profiles(&profiles);
            db.merge_operations(&ops);
            db.merge_gear(&gear);
            upto = upto.max(*t);
        }
        if upto > seen {
            db.meta_set(&seen_key, &upto.to_string());
        }
    }
    // 2) Envoi de nos modifications (sans renvoyer ce qu'on vient de lire)
    let up: i64 = db.meta_get("cloud_up_seq").and_then(|s| s.parse().ok()).unwrap_or(0);
    let changed = db.changed_since(up);
    let to = db.max_seq().max(up);
    let mine: Vec<Qso> = changed
        .into_iter()
        .filter(|q| !pulled.contains(&(q.uuid.clone(), q.updated_at)))
        .collect();
    let mh = meta_hash(db);
    let meta_changed = db.meta_get("cloud_up_meta").as_deref() != Some(mh.as_str());
    let mut existing: Vec<(i64, i64, String)> = me
        .list()
        .into_iter()
        .filter_map(|n| parse_name(&n).map(|(t, f)| (t, f, n)))
        .collect();
    existing.sort();
    existing.dedup();
    if !mine.is_empty() || meta_changed || existing.is_empty() && to > 0 {
        let compact = existing.len() + 1 >= COMPACT_AT || existing.is_empty();
        let (rows, from) = if compact { (db.changed_since(0), 0) } else { (mine, up) };
        let payload = json!({"device":cfg.device_id,"name":cfg.device_name,"from":from,"to":to,
            "rows":rows,"profiles":db.profiles(true),"operations":db.operations(true),"gear":db.gear(true)});
        let name = file_name(to, from);
        me.put(&name, seal(&key, &payload).as_bytes())?;
        rep.sent = rows.len();
        if compact {
            for (_, _, n) in existing.iter().filter(|(_, _, n)| *n != name) {
                me.delete(n);
            }
        }
        db.meta_set("cloud_up_meta", &mh);
    }
    db.meta_set("cloud_up_seq", &to.to_string());
    db.meta_set("cloud_last_time", &chrono::Local::now().format("%d/%m/%Y %H:%M").to_string());
    Ok(rep)
}

pub fn start(sh: Arc<Shared>) {
    std::thread::spawn(move || {
        let mut last: Option<Instant> = None;
        let mut last_seq = -1i64;
        loop {
            // toutes les 5 s, ou dès qu'une synchro est demandée
            let mut asked = false;
            for _ in 0..5 {
                std::thread::sleep(Duration::from_secs(1));
                asked = sh.cloud_now.swap(false, Ordering::SeqCst);
                if asked {
                    break;
                }
            }
            let cfg = sh.settings();
            if !cfg.nc_sync || cfg.nc_url.trim().is_empty() || cfg.sync_key.is_empty() {
                continue;
            }
            let Ok(mut db) = Db::open(&sh.db_path) else { continue };
            let seq = db.max_seq();
            // tout de suite après une saisie (30 s mini entre deux), sinon toutes les N minutes
            let due = match last {
                None => true,
                Some(t) => {
                    (seq != last_seq && t.elapsed() > Duration::from_secs(30))
                        || t.elapsed() > Duration::from_secs(cfg.nc_sync_min.max(1) * 60)
                }
            };
            if !due && !asked {
                continue;
            }
            last = Some(Instant::now());
            let now = chrono::Local::now().format("%H:%M");
            let msg = match run_once(&mut db, &cfg) {
                Ok(r) => {
                    if r.received > 0 {
                        sh.notify_data();
                    }
                    format!("Synchro Nextcloud à {now} : {} reçu(s), {} envoyé(s), {} autre(s) appareil(s)", r.received, r.sent, r.devices)
                }
                Err(e) => format!("Synchro Nextcloud échouée à {now} : {e}"),
            };
            last_seq = db.max_seq();
            sh.status(|st| st.cloud_msg = msg);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noms_et_sceau() {
        assert_eq!(parse_name("000000000012-000000000003.json"), Some((12, 3)));
        assert_eq!(parse_name("12-3.json"), None);
        assert_eq!(file_name(12, 0), "000000000012-000000000000.json");
        let s = seal("k", &json!({"a":1}));
        assert_eq!(open_sealed("k", s.as_bytes()).unwrap()["a"], 1);
        assert!(open_sealed("autre", s.as_bytes()).is_none());
        let bad = s.replace("\\\"a\\\":1", "\\\"a\\\":2");
        assert_ne!(bad, s);
        assert!(open_sealed("k", bad.as_bytes()).is_none());
    }

    /// Deux appareils qui ne se voient pas, avec un serveur WebDAV (ONDELOG_TEST_DAV, ex. rclone serve webdav)
    #[test]
    fn deux_appareils_par_nextcloud() {
        let Ok(url) = std::env::var("ONDELOG_TEST_DAV") else {
            return;
        };
        let dir = std::env::temp_dir().join(format!("ondelog-cs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mk = |name: &str| {
            let mut c = Settings::default();
            c.nc_url = url.clone();
            c.nc_user = "jm".into();
            c.nc_password = "app-pass".into();
            c.nc_folder = format!("Radio/cs{}", std::process::id());
            c.sync_key = "secret".into();
            c.device_name = name.into();
            c
        };
        let (ca, cb) = (mk("PC"), mk("Téléphone"));
        let mut da = Db::open(&dir.join("a.sqlite")).unwrap();
        let mut db = Db::open(&dir.join("b.sqlite")).unwrap();
        let mut q = Qso { call: "F5AAA".into(), start: "2026-12-20 10:00:00".into(), ..Default::default() };
        da.save_local(&mut q, &ca.device_id).unwrap();
        let mut p = Profile { name: "Portable".into(), station_callsign: "F4JCF/P".into(), ..Default::default() };
        da.save_profile(&mut p);
        assert_eq!(run_once(&mut da, &ca).unwrap().sent, 1);
        let r = run_once(&mut db, &cb).unwrap();
        assert_eq!((r.received, r.devices), (1, 1));
        assert_eq!(db.profiles(false).len(), 1);
        // le téléphone modifie et ajoute ; le PC reçoit ; rien n'est renvoyé en écho
        let mut e = db.get(&q.uuid).unwrap();
        e.name = "Jean".into();
        db.save_local(&mut e, &cb.device_id).unwrap();
        let mut q2 = Qso { call: "DL1BBB".into(), start: "2026-12-20 10:05:00".into(), ..Default::default() };
        db.save_local(&mut q2, &cb.device_id).unwrap();
        assert_eq!(run_once(&mut db, &cb).unwrap().sent, 2);
        let r = run_once(&mut da, &ca).unwrap();
        assert_eq!((r.received, r.sent), (2, 0));
        assert_eq!(da.get(&q.uuid).unwrap().name, "Jean");
        assert_eq!(run_once(&mut db, &cb).unwrap(), Report { received: 0, sent: 0, devices: 1 });
        // regroupement : beaucoup de passages, un nouvel appareil lit tout d'un coup
        for i in 0..COMPACT_AT + 2 {
            let mut x = Qso { call: format!("F4X{i}"), start: "2026-12-20 11:00:00".into(), ..Default::default() };
            da.save_local(&mut x, &ca.device_id).unwrap();
            run_once(&mut da, &ca).unwrap();
        }
        let files = Dav::with_sub(&ca, &format!("synchro/{}", ca.device_id)).list();
        assert!(files.iter().filter(|n| parse_name(n).is_some()).count() < COMPACT_AT, "{files:?}");
        run_once(&mut db, &cb).unwrap();
        assert_eq!(db.all_active().len(), da.all_active().len());
        let cc = mk("Tablette");
        let mut dc = Db::open(&dir.join("c.sqlite")).unwrap();
        run_once(&mut dc, &cc).unwrap();
        assert_eq!(dc.all_active().len(), da.all_active().len());
        // mauvaise clé : rien lu
        let mut cd = mk("Intrus");
        cd.sync_key = "autre".into();
        let mut dd = Db::open(&dir.join("d.sqlite")).unwrap();
        assert_eq!(run_once(&mut dd, &cd).unwrap().received, 0);
    }

    /// Banc croisé avec l'appli Android (CoreTest.cloudInterop) : même serveur, même dossier
    #[test]
    #[ignore]
    fn banc_cloud_pc() {
        let url = std::env::var("ONDELOG_TEST_DAV").expect("ONDELOG_TEST_DAV");
        let dir = std::path::PathBuf::from(std::env::var("ONDELOG_BANC").unwrap_or("/tmp/banc".into()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut c = Settings::default();
        c.device_id = "pc-cloud-0001".into();
        c.nc_url = url;
        c.nc_user = "jm".into();
        c.nc_password = "app-pass".into();
        c.nc_folder = std::env::var("ONDELOG_BANC_FOLDER").unwrap_or("Radio/interop".into());
        c.sync_key = "cle-banc".into();
        let mut db = Db::open(&dir.join("pc-cloud.sqlite")).unwrap();
        if !db.all_active().iter().any(|q| q.call == "F5CLOUD") {
            let mut q = Qso { call: "F5CLOUD".into(), start: "2026-12-20 13:05:00".into(), ..Default::default() };
            db.save_local(&mut q, &c.device_id).unwrap();
        }
        let r = run_once(&mut db, &c).unwrap();
        let mut calls: Vec<String> = db.all_active().into_iter().map(|q| q.call).collect();
        calls.sort();
        eprintln!("PC : {r:?} {calls:?}");
        std::fs::write(dir.join("pc-cloud.txt"), calls.join(",")).unwrap();
    }

}

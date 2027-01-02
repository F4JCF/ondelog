//! Synchronisation automatique entre PC du même réseau local.
//!
//! * Découverte : chaque instance annonce sa présence en diffusion UDP (broadcast).
//!   Seules les instances partageant la même clé de synchro se reconnaissent.
//! * Échange : connexion TCP, authentification mutuelle HMAC-SHA256 avec la clé partagée,
//!   puis échange incrémental des QSO modifiés depuis la dernière synchro (numéros de séquence).
//! * Synchro demandée (« Synchroniser maintenant ») : chaque PC copie d'abord son carnet sur son disque, puis tous
//!   les PC visibles sont mis à jour en même temps, en deux passages pour que chacun ait aussi les QSO des autres.
//! * Conflits : chaque QSO porte la date de sa dernière modification ; la plus récente gagne.
//!   Les suppressions sont conservées sous forme de "pierres tombales" pour se propager.

use crate::db::{Db, Profile, Qso};
use crate::shared::{PeerInfo, Shared};
use hmac::{Hmac, Mac};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

type HmacSha256 = Hmac<Sha256>;
const MAX_MSG: u64 = 512 * 1024 * 1024;
/// Messages courts (présentation, authentification) : tant que l'autre n'a pas prouvé qu'il a la clé, rien de plus gros
const MAX_HELLO: u64 = 64 * 1024;

pub fn group_id(key: &str) -> String {
    let h = Sha256::digest(format!("ondelog-group:{key}").as_bytes());
    hex::encode(&h[..8])
}

fn flag(v: &Value, k: &str) -> bool {
    v.get(k).and_then(|x| x.as_bool()).unwrap_or(false)
}

pub(crate) fn mac(key: &str, data: &str) -> String {
    let mut m = HmacSha256::new_from_slice(key.as_bytes()).unwrap();
    m.update(data.as_bytes());
    hex::encode(m.finalize().into_bytes())
}

pub(crate) fn verify(key: &str, data: &str, given: &str) -> bool {
    let Ok(bytes) = hex::decode(given) else {
        return false;
    };
    let mut m = HmacSha256::new_from_slice(key.as_bytes()).unwrap();
    m.update(data.as_bytes());
    m.verify_slice(&bytes).is_ok()
}

fn nonce() -> String {
    hex::encode(rand::random::<[u8; 16]>())
}

#[derive(Serialize, Deserialize)]
struct Announce {
    app: String,
    device: String,
    name: String,
    port: u16,
    group: String,
}

struct Conn {
    reader: BufReader<TcpStream>,
    writer: TcpStream,
}

impl Conn {
    fn new(s: TcpStream) -> std::io::Result<Conn> {
        s.set_read_timeout(Some(Duration::from_secs(60)))?;
        s.set_write_timeout(Some(Duration::from_secs(60)))?;
        s.set_nodelay(true)?;
        Ok(Conn {
            reader: BufReader::new(s.try_clone()?),
            writer: s,
        })
    }
    fn send(&mut self, v: &Value) -> std::io::Result<()> {
        let mut t = serde_json::to_vec(v)?;
        t.push(b'\n');
        self.writer.write_all(&t)?;
        self.writer.flush()
    }
    fn recv(&mut self) -> Result<Value, String> {
        self.recv_max(MAX_MSG)
    }
    fn recv_max(&mut self, max: u64) -> Result<Value, String> {
        let mut line = String::new();
        (&mut self.reader)
            .take(max)
            .read_line(&mut line)
            .map_err(|e| e.to_string())?;
        if line.is_empty() {
            return Err("connexion fermée".into());
        }
        serde_json::from_str(&line).map_err(|e| e.to_string())
    }
}

fn s(v: &Value, k: &str) -> String {
    v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string()
}

/// Ce qu'on demande à l'autre PC en plus de l'échange (ignoré par les versions plus anciennes et le téléphone)
#[derive(Clone, Copy, Default)]
struct Ask {
    /// copier son carnet avant d'y écrire
    save: bool,
    /// dernier passage : lancer aussi Nextcloud
    finish: bool,
}

struct Done {
    rx: usize,
    tx: usize,
    /// l'autre PC a copié son carnet
    saved: bool,
}

type Target = (String, SocketAddr, String);

pub fn start(shared: Arc<Shared>) {
    let port = shared.settings().sync_port;
    // Serveur TCP
    {
        let sh = shared.clone();
        std::thread::spawn(move || match TcpListener::bind(("0.0.0.0", port)) {
            Ok(l) => {
                for stream in l.incoming().flatten() {
                    let sh = sh.clone();
                    std::thread::spawn(move || {
                        let peer = stream.peer_addr().ok();
                        if let Err(e) = serve(&sh, stream) {
                            sh.status(|st| {
                                st.sync_msg = format!("Synchro refusée/échouée ({peer:?}) : {e}")
                            });
                        }
                    });
                }
            }
            Err(e) => sh.status(|st| st.sync_msg = format!("Port TCP {port} indisponible : {e}")),
        });
    }
    // Découverte UDP
    {
        let sh = shared.clone();
        std::thread::spawn(move || discovery(sh, port));
    }
    // Planificateur
    std::thread::spawn(move || scheduler(shared));
}

fn broadcast_addrs(port: u16) -> Vec<SocketAddr> {
    let mut v = vec![SocketAddr::new(IpAddr::V4(Ipv4Addr::BROADCAST), port)];
    if let Ok(ifs) = if_addrs::get_if_addrs() {
        for i in ifs {
            if let if_addrs::IfAddr::V4(a) = i.addr {
                if a.ip.is_loopback() {
                    continue;
                }
                if let Some(b) = a.broadcast {
                    v.push(SocketAddr::new(IpAddr::V4(b), port));
                } else {
                    let ip = u32::from(a.ip);
                    let mask = u32::from(a.netmask);
                    v.push(SocketAddr::new(
                        IpAddr::V4(Ipv4Addr::from(ip | !mask)),
                        port,
                    ));
                }
            }
        }
    }
    v.dedup();
    v
}

fn discovery(sh: Arc<Shared>, port: u16) {
    let sock = match UdpSocket::bind(("0.0.0.0", port)) {
        Ok(s) => s,
        Err(e) => {
            sh.status(|st| st.sync_msg = format!("Port UDP {port} indisponible : {e}"));
            return;
        }
    };
    let _ = sock.set_broadcast(true);
    let _ = sock.set_read_timeout(Some(Duration::from_millis(1000)));
    let mut last_announce = Instant::now() - Duration::from_secs(60);
    let mut buf = [0u8; 2048];
    loop {
        let cfg = sh.settings();
        let active = cfg.sync_enabled && !cfg.sync_key.is_empty();
        if active && last_announce.elapsed() > Duration::from_secs(5) {
            last_announce = Instant::now();
            let a = Announce {
                app: "ondelog".into(),
                device: cfg.device_id.clone(),
                name: cfg.device_name.clone(),
                port,
                group: group_id(&cfg.sync_key),
            };
            let data = serde_json::to_vec(&a).unwrap();
            for addr in broadcast_addrs(port) {
                let _ = sock.send_to(&data, addr);
            }
        }
        if let Ok((n, from)) = sock.recv_from(&mut buf) {
            if !active {
                continue;
            }
            let Ok(a) = serde_json::from_slice::<Announce>(&buf[..n]) else {
                continue;
            };
            if a.app != "ondelog" || a.device == cfg.device_id || a.group != group_id(&cfg.sync_key)
            {
                continue;
            }
            let addr = SocketAddr::new(from.ip(), a.port);
            sh.status(|st| {
                let p = st.peers.entry(a.device.clone()).or_insert(PeerInfo {
                    name: a.name.clone(),
                    addr,
                    last_seen: Instant::now(),
                    last_sync: None,
                    last_result: String::new(),
                });
                p.name = a.name;
                p.addr = addr;
                p.last_seen = Instant::now();
            });
        }
    }
}

fn scheduler(sh: Arc<Shared>) {
    loop {
        std::thread::sleep(Duration::from_millis(1000));
        let cfg = sh.settings();
        let asked = sh.sync_now.swap(false, Ordering::SeqCst);
        if !cfg.sync_enabled || cfg.sync_key.is_empty() {
            sh.status.lock().unwrap().peers.clear();
            if asked {
                full_sync(&sh, &[]);
            }
            continue;
        }
        let force = asked | sh.local_change.swap(false, Ordering::SeqCst);
        let due: Vec<Target> = {
            let mut st = sh.status.lock().unwrap();
            st.peers
                .retain(|_, p| p.last_seen.elapsed() < Duration::from_secs(30));
            st.peers
                .iter()
                .filter(|(_, p)| {
                    force
                        || p.last_sync.map_or(true, |t| {
                            t.elapsed() > Duration::from_secs(cfg.sync_interval_s.max(10))
                        })
                })
                .map(|(id, p)| (id.clone(), p.addr, p.name.clone()))
                .collect()
        };
        if asked {
            full_sync(&sh, &due);
        } else {
            sync_all(&sh, &due, Ask::default());
        }
    }
}

/// Échange avec tous ces PC en même temps (un PC lent ou éteint ne retarde pas les autres)
fn sync_all(sh: &Shared, targets: &[Target], ask: Ask) -> Vec<Result<Done, String>> {
    std::thread::scope(|sc| {
        let jobs: Vec<_> = targets
            .iter()
            .map(|(id, addr, name)| {
                sc.spawn(move || {
                    let res = sync_ask(sh, *addr, ask);
                    let now = chrono::Local::now().format("%H:%M:%S");
                    let msg = match &res {
                        Ok(d) => format!("Synchro avec {name} à {now} : {} reçu(s), {} envoyé(s)", d.rx, d.tx),
                        Err(e) => format!("Synchro avec {name} échouée à {now} : {e}"),
                    };
                    sh.status(|st| {
                        if let Some(p) = st.peers.get_mut(id) {
                            p.last_sync = Some(Instant::now());
                            p.last_result = msg.clone();
                        }
                        st.sync_msg = msg;
                    });
                    res
                })
            })
            .collect();
        jobs.into_iter()
            .map(|j| j.join().unwrap_or_else(|_| Err("erreur interne".into())))
            .collect()
    })
}

/// Synchro demandée par l'utilisateur : copie du carnet, puis tous les PC à jour
fn full_sync(sh: &Shared, targets: &[Target]) {
    use crate::i18n::tr;
    let cfg = sh.settings();
    let mut parts = vec![match crate::backup::local_copy(&sh.db_path) {
        Ok(_) => tr("Carnet sauvegardé"),
        Err(e) => tr(format!("⚠ Carnet non sauvegardé : {e}")),
    }];
    let several = targets.len() > 1;
    let mut res = sync_all(sh, targets, Ask { save: true, finish: !several });
    let unsaved: Vec<&str> = targets
        .iter()
        .zip(&res)
        .filter(|(_, r)| r.as_ref().is_ok_and(|d| !d.saved))
        .map(|(t, _)| t.2.as_str())
        .collect();
    if several {
        // second passage : ce que le premier a rapporté d'un PC part vers les autres
        let ok: Vec<usize> = (0..res.len()).filter(|i| res[*i].is_ok()).collect();
        let again: Vec<Target> = ok.iter().map(|i| targets[*i].clone()).collect();
        for (i, r) in ok.into_iter().zip(sync_all(sh, &again, Ask { save: false, finish: true })) {
            res[i] = r;
        }
    }
    let good: Vec<&str> = targets.iter().zip(&res).filter(|(_, r)| r.is_ok()).map(|(t, _)| t.2.as_str()).collect();
    if !good.is_empty() {
        parts.push(tr(format!("{} appareil(s) à jour : {}", good.len(), good.join(", "))));
    }
    if !unsaved.is_empty() {
        parts.push(tr(format!("sans copie sur {} (téléphone ou version plus ancienne)", unsaved.join(", "))));
    }
    for (t, r) in targets.iter().zip(&res) {
        if let Err(e) = r {
            parts.push(tr(format!("⚠ échec avec {} : {e}", t.2)));
        }
    }
    if !cfg.sync_enabled || cfg.sync_key.is_empty() {
        parts.push(tr("Synchro désactivée ou sans clé (Paramètres › Synchro)"));
    } else if targets.is_empty() {
        parts.push(tr("Synchro : aucun autre PC détecté"));
    }
    if let Ok(db) = open_db(sh) {
        crate::backup::after_sync(sh, &cfg, &db);
    }
    let report = parts.join(" · ");
    sh.status(|st| {
        st.sync_msg = report.clone();
        st.sync_report = Some(report);
    });
}

fn open_db(sh: &Shared) -> Result<Db, String> {
    Db::open(&sh.db_path).map_err(|e| e.to_string())
}

fn apply_incoming(sh: &Shared, db: &mut Db, v: &Value) -> Result<usize, String> {
    // un seul PC à la fois écrit ici : la version la plus récente d'un profil gagne même si deux arrivent ensemble
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let rows: Vec<Qso> = serde_json::from_value(v.get("rows").cloned().unwrap_or(json!([])))
        .map_err(|e| e.to_string())?;
    let profiles: Vec<Profile> =
        serde_json::from_value(v.get("profiles").cloned().unwrap_or(json!([]))).unwrap_or_default();
    let n = db.merge_many(&rows).map_err(|e| e.to_string())?;
    let ops: Vec<crate::db::Operation> =
        serde_json::from_value(v.get("operations").cloned().unwrap_or(json!([])))
            .unwrap_or_default();
    let gear: Vec<crate::gear::Gear> = serde_json::from_value(v.get("gear").cloned().unwrap_or(json!([]))).unwrap_or_default();
    let p = db.merge_profiles(&profiles) + db.merge_operations(&ops) + db.merge_gear(&gear);
    if n > 0 || p > 0 {
        sh.notify_data();
    }
    Ok(n)
}

/// Côté client : on se connecte à un pair découvert
#[cfg(test)]
fn sync_with(sh: &Shared, addr: SocketAddr) -> Result<(usize, usize), String> {
    sync_ask(sh, addr, Ask::default()).map(|d| (d.rx, d.tx))
}

fn sync_ask(sh: &Shared, addr: SocketAddr, ask: Ask) -> Result<Done, String> {
    let cfg = sh.settings();
    let key = cfg.sync_key.clone();
    let stream =
        TcpStream::connect_timeout(&addr, Duration::from_secs(4)).map_err(|e| e.to_string())?;
    let mut c = Conn::new(stream).map_err(|e| e.to_string())?;
    let n1 = nonce();
    c.send(&json!({"t":"hello","device":cfg.device_id,"name":cfg.device_name,"nonce":n1}))
        .map_err(|e| e.to_string())?;
    let h = c.recv_max(MAX_HELLO)?;
    let (sdev, sname, n2) = (s(&h, "device"), s(&h, "name"), s(&h, "nonce"));
    if !verify(&key, &format!("S|{n1}|{n2}|{sdev}"), &s(&h, "mac")) {
        return Err("clé de synchro différente sur l'autre PC".into());
    }
    c.send(&json!({"t":"auth","mac":mac(&key, &format!("C|{n1}|{n2}|{}", cfg.device_id))}))
        .map_err(|e| e.to_string())?;
    let mut db = open_db(sh)?;
    c.send(&json!({"t":"req","since":db.peer_last_seq(&sdev),"save":ask.save,"finish":ask.finish}))
        .map_err(|e| e.to_string())?;
    let r = c.recv()?;
    if s(&r, "t") != "rows" {
        return Err(s(&r, "error"));
    }
    let rx = apply_incoming(sh, &mut db, &r)?;
    let their_max = r.get("max_seq").and_then(|x| x.as_i64()).unwrap_or(0);
    let they_have = r.get("since").and_then(|x| x.as_i64()).unwrap_or(0);
    db.set_peer(&sdev, &sname, their_max);
    let my_max = db.max_seq();
    // on ne renvoie pas à l'autre PC les versions qu'il vient lui-même de nous transmettre
    let received: std::collections::HashSet<(String, i64)> = r
        .get("rows")
        .and_then(|x| x.as_array())
        .map(|a| {
            a.iter()
                .map(|q| {
                    (
                        s(q, "uuid"),
                        q.get("updated_at").and_then(|v| v.as_i64()).unwrap_or(0),
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    let mine: Vec<Qso> = db
        .changed_since(they_have)
        .into_iter()
        .filter(|q| !received.contains(&(q.uuid.clone(), q.updated_at)))
        .collect();
    let tx = mine.len();
    c.send(&json!({"t":"rows","rows":mine,"max_seq":my_max,"profiles":db.profiles(true),"operations":db.operations(true),"gear":db.gear(true)})).map_err(|e| e.to_string())?;
    let ok = c.recv()?;
    if s(&ok, "t") != "ok" {
        return Err("réponse inattendue".into());
    }
    Ok(Done { rx, tx, saved: flag(&ok, "saved") })
}

/// Côté serveur : un pair se connecte à nous
fn serve(sh: &Shared, stream: TcpStream) -> Result<(), String> {
    let cfg = sh.settings();
    if !cfg.sync_enabled || cfg.sync_key.is_empty() {
        return Err("synchro désactivée".into());
    }
    let key = cfg.sync_key.clone();
    let mut c = Conn::new(stream).map_err(|e| e.to_string())?;
    let h = c.recv_max(MAX_HELLO)?;
    let (cdev, cname, n1) = (s(&h, "device"), s(&h, "name"), s(&h, "nonce"));
    let n2 = nonce();
    c.send(
        &json!({"t":"hello","device":cfg.device_id,"name":cfg.device_name,"nonce":n2,
        "mac":mac(&key, &format!("S|{n1}|{n2}|{}", cfg.device_id))}),
    )
    .map_err(|e| e.to_string())?;
    let a = c.recv_max(MAX_HELLO)?;
    if !verify(&key, &format!("C|{n1}|{n2}|{cdev}"), &s(&a, "mac")) {
        return Err("authentification refusée".into());
    }
    let req = c.recv()?;
    let since = req.get("since").and_then(|x| x.as_i64()).unwrap_or(0);
    // synchro demandée : copie du carnet avant d'y écrire ; un échec est signalé à l'autre PC sans bloquer l'échange
    let saved = flag(&req, "save") && crate::backup::local_copy(&sh.db_path).is_ok();
    let mut db = open_db(sh)?;
    let my_max = db.max_seq();
    let rows = db.changed_since(since);
    c.send(&json!({"t":"rows","rows":rows,"max_seq":my_max,"since":db.peer_last_seq(&cdev),"profiles":db.profiles(true),"operations":db.operations(true),"gear":db.gear(true)}))
        .map_err(|e| e.to_string())?;
    let r = c.recv()?;
    let rx = apply_incoming(sh, &mut db, &r)?;
    db.set_peer(
        &cdev,
        &cname,
        r.get("max_seq").and_then(|x| x.as_i64()).unwrap_or(0),
    );
    if flag(&req, "finish") {
        crate::backup::after_sync(sh, &cfg, &db);
    }
    c.send(&json!({"t":"ok","saved":saved})).map_err(|e| e.to_string())?;
    let now = chrono::Local::now().format("%H:%M:%S");
    sh.status(|st| {
        st.sync_msg = format!(
            "Synchro demandée par {cname} à {now} : {rx} reçu(s), {} envoyé(s)",
            rows.len()
        )
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Settings;

    fn mk(name: &str, dir: &std::path::Path) -> Arc<Shared> {
        let mut s = Settings::default();
        s.device_name = name.into();
        s.sync_key = "secret".into();
        Arc::new(Shared {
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
            db_path: dir.join(format!("{name}.sqlite")),
        })
    }

    fn qso(call: &str) -> Qso {
        Qso {
            call: call.into(),
            start: "2026-12-12 20:00:00".into(),
            band: "20m".into(),
            mode: "SSB".into(),
            ..Default::default()
        }
    }

    #[test]
    fn message_trop_gros_avant_la_cle() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let a = l.local_addr().unwrap();
        let dir = std::env::temp_dir();
        let sh = mk("gros", &dir);
        let h = std::thread::spawn(move || serve(&sh, l.accept().unwrap().0));
        let mut c = TcpStream::connect(a).unwrap();
        let bloc = vec![b'a'; 1 << 20];
        // le serveur coupe avant d'avoir tout pris
        let mut n = 0;
        while n < 64 && c.write_all(&bloc).is_ok() {
            n += 1;
        }
        assert!(n < 64, "{n} Mo acceptés");
        assert!(h.join().unwrap().is_err());
    }

    #[test]
    fn two_pcs_sync_and_conflicts() {
        let dir = std::env::temp_dir().join(format!("ondelog-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let a = mk("portable", &dir);
        let b = mk("fixe", &dir);
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let bs = b.clone();
        std::thread::spawn(move || {
            for st in listener.incoming().flatten() {
                serve(&bs, st).unwrap();
            }
        });
        let da = Db::open(&a.db_path).unwrap();
        let db = Db::open(&b.db_path).unwrap();
        let ida = a.settings().device_id;
        let idb = b.settings().device_id;
        let mut q1 = qso("F5AAA");
        da.save_local(&mut q1, &ida).unwrap();
        let mut q2 = qso("DL1BBB");
        db.save_local(&mut q2, &idb).unwrap();
        let mut p = Profile {
            name: "Portable".into(),
            station_callsign: "F4JCF/P".into(),
            ..Default::default()
        };
        da.save_profile(&mut p);

        // 1re synchro : chacun reçoit le QSO de l'autre + le profil
        let (rx, tx) = sync_with(&a, addr).unwrap();
        assert_eq!((rx, tx), (1, 1));
        assert_eq!(da.all_active().len(), 2);
        assert_eq!(db.all_active().len(), 2);
        assert_eq!(db.profiles(false).len(), 1);

        // Conflit : les deux PC modifient le même QSO, la modif la plus récente gagne
        let mut on_a = db.get(&q1.uuid).unwrap();
        on_a.name = "ancien".into();
        da.save_local(&mut on_a, &ida).unwrap();
        std::thread::sleep(Duration::from_millis(5));
        let mut on_b = db.get(&q1.uuid).unwrap();
        on_b.name = "recent".into();
        db.save_local(&mut on_b, &idb).unwrap();
        // Suppression sur A
        let mut del = da.get(&q2.uuid).unwrap();
        del.deleted = true;
        da.save_local(&mut del, &ida).unwrap();

        sync_with(&a, addr).unwrap();
        assert_eq!(da.get(&q1.uuid).unwrap().name, "recent");
        assert_eq!(db.get(&q1.uuid).unwrap().name, "recent");
        assert_eq!(da.all_active().len(), 1);
        assert_eq!(db.all_active().len(), 1);

        // Synchro suivante sans changement : rien de nouveau appliqué
        let (rx, _) = sync_with(&a, addr).unwrap();
        let (rx2, _) = sync_with(&a, addr).unwrap();
        assert!(rx <= 2 && rx2 == 0, "rx={rx} rx2={rx2}");

        // Mauvaise clé : refus
        b.settings.write().unwrap().sync_key = "autre".into();
        assert!(sync_with(&a, addr).is_err());
    }

    /// « Synchroniser maintenant » sur un PC : les trois carnets copiés puis identiques, même avec un quatrième PC muet
    #[test]
    fn synchro_demandee_tous_les_pc() {
        let root = std::env::temp_dir().join(format!("ondelog-tous-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let pcs: Vec<Arc<Shared>> = ["Fixe", "Portable", "Mint"]
            .iter()
            .map(|n| {
                let d = root.join(n);
                std::fs::create_dir_all(&d).unwrap();
                mk(n, &d)
            })
            .collect();
        pcs[1].settings.write().unwrap().nc_sync = true;
        let mut targets: Vec<Target> = vec![];
        for (i, pc) in pcs.iter().enumerate() {
            let db = Db::open(&pc.db_path).unwrap();
            for k in 0..200 {
                db.save_local(&mut qso(&format!("F{i}AA{k}")), &pc.settings().device_id).unwrap();
            }
            if i > 0 {
                let l = TcpListener::bind("127.0.0.1:0").unwrap();
                targets.push((pc.settings().device_id, l.local_addr().unwrap(), pc.settings().device_name));
                let pc = pc.clone();
                std::thread::spawn(move || {
                    for st in l.incoming().flatten() {
                        serve(&pc, st).unwrap();
                    }
                });
            }
        }
        // PC éteint : port fermé
        let dead = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
        targets.push(("x".into(), dead, "Éteint".into()));
        full_sync(&pcs[0], &targets);

        let report = pcs[0].status.lock().unwrap().sync_report.clone().unwrap();
        assert!(report.starts_with("Carnet sauvegardé · 2 appareil(s) à jour : Portable, Mint · ⚠ échec avec Éteint"), "{report}");
        for pc in &pcs {
            assert_eq!(Db::open(&pc.db_path).unwrap().all_active().len(), 600);
            // la copie date d'avant la synchro : les 200 QSO de ce PC seulement
            let dir = pc.db_path.parent().unwrap().join("sauvegardes/avant-synchro");
            let mut f: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.path()).collect();
            f.sort();
            assert_eq!(f.len(), 2, "{f:?}");
            assert_eq!(Db::open(&f[1]).unwrap().all_active().len(), 200);
            assert_eq!(std::fs::read_to_string(&f[0]).unwrap().to_uppercase().matches("<EOR>").count(), 200);
        }
        assert!(pcs[1].cloud_now.load(Ordering::SeqCst));
        assert!(!pcs[2].cloud_now.load(Ordering::SeqCst));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Une saisie pendant que d'autres PC envoient leurs QSO garde son propre numéro : elle partira bien ensuite
    #[test]
    fn saisie_pendant_la_synchro() {
        let p = std::env::temp_dir().join(format!("ondelog-simult-{}.sqlite", std::process::id()));
        let _ = std::fs::remove_file(&p);
        Db::open(&p).unwrap();
        std::thread::scope(|sc| {
            for t in 0..3 {
                let p = &p;
                sc.spawn(move || {
                    let mut db = Db::open(p).unwrap();
                    for k in 0..60 {
                        let mut q = qso(&format!("F{t}X{k}"));
                        if t == 0 {
                            db.save_local(&mut q, "ici").unwrap();
                        } else {
                            q.uuid = format!("{t}-{k}");
                            db.merge_many(&[q]).unwrap();
                        }
                    }
                });
            }
        });
        // 180 écritures, 180 numéros différents
        assert_eq!(Db::open(&p).unwrap().max_seq(), 180);
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn copies_locales_gardees() {
        let dir = std::env::temp_dir().join(format!("ondelog-copies-{}", std::process::id()));
        let d = dir.join("sauvegardes/avant-synchro");
        std::fs::create_dir_all(&d).unwrap();
        for i in 10..25 {
            std::fs::write(d.join(format!("ondelog-202601{i}-000000.adi")), "x").unwrap();
            std::fs::write(d.join(format!("ondelog-202601{i}-000000.sqlite")), "x").unwrap();
        }
        let new = crate::backup::local_copy(&dir.join("log.sqlite")).unwrap();
        assert!(new.exists());
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 20);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Banc d'essai avec l'appli Android (android/app/src/test/.../CoreTest.kt, test interopWithPc) :
    /// ONDELOG_BANC=/tmp/banc cargo test --release -- --ignored banc_android
    /// puis, dans android/ : ONDELOG_BANC=/tmp/banc ./gradlew testDebugUnitTest
    #[test]
    #[ignore]
    fn banc_android() {
        let dir = std::path::PathBuf::from(std::env::var("ONDELOG_BANC").unwrap_or("/tmp/banc".into()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let pc = mk("PC fixe", &dir);
        pc.settings.write().unwrap().sync_key = "cle-banc".into();
        let d = Db::open(&pc.db_path).unwrap();
        let id = pc.settings().device_id;
        let mut p = Profile { name: "Portable".into(), station_callsign: "F4JCF/P".into(), ..Default::default() };
        d.save_profile(&mut p);
        let mut q = qso("F5PC1");
        q.extra.insert("MY_SIG".into(), "POTA".into());
        d.save_local(&mut q, &id).unwrap();
        let l = TcpListener::bind("127.0.0.1:47990").unwrap();
        let s2 = pc.clone();
        std::thread::spawn(move || {
            for st in l.incoming().flatten() {
                if let Err(e) = serve(&s2, st) {
                    eprintln!("serve : {e}");
                }
            }
        });
        // attente du serveur du téléphone (après sa 1re synchro comme client)
        let ready = dir.join("kotlin_ready");
        let t0 = Instant::now();
        while !ready.exists() {
            assert!(t0.elapsed() < Duration::from_secs(300), "pas de téléphone");
            std::thread::sleep(Duration::from_millis(200));
        }
        let got: Vec<String> = d.all_active().iter().map(|q| q.call.clone()).collect();
        assert!(got.contains(&"K1PHONE".to_string()), "{got:?}");
        assert_eq!(d.operations(false).len(), 1);
        assert_eq!(d.operations(false)[0].refs, "FR-0099");
        let mut e = d.get(&q.uuid).unwrap();
        e.name = "modifié sur le PC".into();
        std::thread::sleep(Duration::from_millis(5));
        d.save_local(&mut e, &id).unwrap();
        let port: u16 = std::fs::read_to_string(&ready).unwrap().trim().parse().unwrap();
        let (rx, tx) = sync_with(&pc, SocketAddr::from(([127, 0, 0, 1], port))).unwrap();
        eprintln!("PC client : {rx} reçu(s), {tx} envoyé(s)");
        // tx : la modif + au plus K1PHONE renvoyé une fois (déjà connu du téléphone, ignoré)
        assert!(rx == 1 && (1..=2).contains(&tx), "{rx} {tx}");
        let mut calls: Vec<String> = d.all_active().iter().map(|q| q.call.clone()).collect();
        calls.sort();
        assert_eq!(calls, ["F5PC1", "K1PHONE", "K2PHONE"]);
        let k2 = d.all_active().into_iter().find(|q| q.call == "K2PHONE").unwrap();
        assert_eq!(k2.mode, "CW");
        let t0 = Instant::now();
        while !dir.join("kotlin_done").exists() {
            assert!(t0.elapsed() < Duration::from_secs(60), "le téléphone n'a pas fini");
            std::thread::sleep(Duration::from_millis(200));
        }
    }

}

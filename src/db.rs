use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Qso {
    pub uuid: String,
    pub call: String,
    /// Début du QSO, UTC, format "YYYY-MM-DD HH:MM:SS"
    pub start: String,
    pub freq: f64,
    pub band: String,
    pub mode: String,
    pub rst_sent: String,
    pub rst_rcvd: String,
    pub name: String,
    pub qth: String,
    pub gridsquare: String,
    pub comment: String,
    pub station_callsign: String,
    pub my_gridsquare: String,
    pub tx_pwr: String,
    /// Autres champs ADIF conservés tels quels (nom en majuscules -> valeur)
    pub extra: BTreeMap<String, String>,
    /// Horodatage de la dernière modification (ms depuis epoch) : sert à résoudre les conflits
    pub updated_at: i64,
    pub updated_by: String,
    pub deleted: bool,
}

/// Profil de station : fixe, portable, opération depuis l'étranger...
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Profile {
    pub name: String,
    pub station_callsign: String,
    pub operator: String,
    pub my_gridsquare: String,
    pub my_city: String,
    pub my_country: String,
    pub my_dxcc: String,
    pub my_sota_ref: String,
    pub my_pota_ref: String,
    pub my_rig: String,
    pub my_antenna: String,
    pub tx_pwr: String,
    /// Région IARU (1, 2 ou 3) ; 0 = pas encore choisie (déduite de l'indicatif et du locator)
    pub region: u8,
    pub updated_at: i64,
    pub deleted: bool,
}

impl Profile {
    /// Région IARU effective du profil
    pub fn iaru_region(&self) -> u8 {
        if (1..=3).contains(&self.region) {
            self.region
        } else {
            crate::bandplan::guess_region(&self.station_callsign, &self.my_gridsquare)
        }
    }

    /// Recopie les informations du profil dans un QSO
    pub fn apply(&self, q: &mut Qso) {
        q.station_callsign = self.station_callsign.trim().to_uppercase();
        q.my_gridsquare = self.my_gridsquare.to_uppercase();
        if q.tx_pwr.is_empty() {
            q.tx_pwr = self.tx_pwr.clone();
        }
        let mut set = |k: &str, v: &str| {
            if v.is_empty() {
                q.extra.remove(k);
            } else {
                q.extra.insert(k.to_string(), v.to_string());
            }
        };
        set("OPERATOR", &self.operator.to_uppercase());
        set("MY_CITY", &self.my_city);
        set("MY_COUNTRY", &self.my_country);
        set("MY_DXCC", &self.my_dxcc);
        set("MY_SOTA_REF", &self.my_sota_ref.to_uppercase());
        set("MY_POTA_REF", &self.my_pota_ref.to_uppercase());
        set("MY_RIG", &self.my_rig);
        set("MY_ANTENNA", &self.my_antenna);
        set("APP_ONDELOG_PROFILE", &self.name);
    }

    /// Change le profil d'un QSO déjà enregistré. old : son ancien profil, s'il existe encore.
    /// Les références d'une activation restent ; une valeur que le nouveau profil ne donne pas n'est
    /// effacée que si elle venait de l'ancien profil (sinon elle a été notée pour ce QSO).
    pub fn reassign(&self, old: Option<&Profile>, q: &mut Qso) {
        let before = q.clone();
        if old.map(|o| !o.tx_pwr.is_empty() && o.tx_pwr == q.tx_pwr).unwrap_or(false) && !self.tx_pwr.is_empty() {
            q.tx_pwr.clear();
        }
        self.apply(q);
        if q.station_callsign.is_empty() {
            q.station_callsign = before.station_callsign.clone();
        }
        let from_old = |v: &str, get: fn(&Profile) -> &String| {
            old.map(|o| get(o).trim().eq_ignore_ascii_case(v.trim())).unwrap_or(false)
        };
        if q.my_gridsquare.is_empty() && !from_old(&before.my_gridsquare, |p| &p.my_gridsquare) {
            q.my_gridsquare = before.my_gridsquare.clone();
        }
        let in_op = before.extra.get("APP_ONDELOG_OP").map(|o| !o.is_empty()).unwrap_or(false);
        let keys: [(&str, bool, fn(&Profile) -> &String); 5] = [
            ("OPERATOR", false, |p| &p.operator),
            ("MY_RIG", false, |p| &p.my_rig),
            ("MY_ANTENNA", false, |p| &p.my_antenna),
            ("MY_SOTA_REF", true, |p| &p.my_sota_ref),
            ("MY_POTA_REF", true, |p| &p.my_pota_ref),
        ];
        for (k, is_ref, get) in keys {
            if is_ref && in_op {
                // la référence est celle de l'opération, pas du profil
                match before.extra.get(k) {
                    Some(v) => q.extra.insert(k.into(), v.clone()),
                    None => q.extra.remove(k),
                };
            } else if let (None, Some(v)) = (q.extra.get(k), before.extra.get(k)) {
                if !from_old(v, get) {
                    q.extra.insert(k.into(), v.clone());
                }
            }
        }
    }
}

/// Opération (activation) : programme, références, indicatif, date ; les QSO y sont rattachés
/// par le champ APP_ONDELOG_OP.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Operation {
    pub uuid: String,
    pub title: String,
    pub program: String,
    /// références de l'activation, séparées par des virgules (activation multiple « n-fer »)
    pub refs: String,
    pub station_callsign: String,
    pub operator: String,
    pub my_gridsquare: String,
    pub tx_pwr: String,
    /// date de création AAAA-MM-JJ
    pub date: String,
    pub notes: String,
    pub updated_at: i64,
    pub deleted: bool,
    /// réglages du concours (programme « CONTEST »)
    pub contest: crate::contest::Contest,
}

impl Operation {
    pub fn apply(&self, q: &mut Qso) {
        if !self.station_callsign.is_empty() {
            q.station_callsign = self.station_callsign.trim().to_uppercase();
        }
        if !self.my_gridsquare.is_empty() {
            q.my_gridsquare = self.my_gridsquare.to_uppercase();
        }
        if !self.operator.is_empty() {
            q.extra
                .insert("OPERATOR".into(), self.operator.to_uppercase());
        }
        for k in crate::refs::MY_KEYS {
            q.extra.remove(*k);
        }
        for (k, v) in crate::refs::my_fields(&self.program, &self.refs) {
            q.extra.insert(k.to_string(), v);
        }
        q.extra.insert("APP_ONDELOG_OP".into(), self.uuid.clone());
    }
}

pub fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

pub fn db_path() -> PathBuf {
    crate::settings::data_dir().join("log.sqlite")
}

pub struct Db {
    pub conn: Connection,
}

const COLS: &str =
    "uuid, call, start, freq, band, mode, rst_sent, rst_rcvd, name, qth, gridsquare, comment, \
     station_callsign, my_gridsquare, tx_pwr, extra, updated_at, updated_by, deleted";

fn row_to_qso(r: &rusqlite::Row) -> rusqlite::Result<Qso> {
    let extra: String = r.get(15)?;
    Ok(Qso {
        uuid: r.get(0)?,
        call: r.get(1)?,
        start: r.get(2)?,
        freq: r.get(3)?,
        band: r.get(4)?,
        mode: r.get(5)?,
        rst_sent: r.get(6)?,
        rst_rcvd: r.get(7)?,
        name: r.get(8)?,
        qth: r.get(9)?,
        gridsquare: r.get(10)?,
        comment: r.get(11)?,
        station_callsign: r.get(12)?,
        my_gridsquare: r.get(13)?,
        tx_pwr: r.get(14)?,
        extra: serde_json::from_str(&extra).unwrap_or_default(),
        updated_at: r.get(16)?,
        updated_by: r.get(17)?,
        deleted: r.get::<_, i64>(18)? != 0,
    })
}

impl Db {
    pub fn open(path: &Path) -> rusqlite::Result<Db> {
        let conn = Connection::open(path)?;
        conn.busy_timeout(std::time::Duration::from_secs(10))?;
        conn.execute_batch(
            "PRAGMA journal_mode=WAL;
             PRAGMA synchronous=NORMAL;
             CREATE TABLE IF NOT EXISTS qso (
                uuid TEXT PRIMARY KEY,
                call TEXT NOT NULL,
                start TEXT NOT NULL,
                freq REAL NOT NULL DEFAULT 0,
                band TEXT NOT NULL DEFAULT '',
                mode TEXT NOT NULL DEFAULT '',
                rst_sent TEXT NOT NULL DEFAULT '',
                rst_rcvd TEXT NOT NULL DEFAULT '',
                name TEXT NOT NULL DEFAULT '',
                qth TEXT NOT NULL DEFAULT '',
                gridsquare TEXT NOT NULL DEFAULT '',
                comment TEXT NOT NULL DEFAULT '',
                station_callsign TEXT NOT NULL DEFAULT '',
                my_gridsquare TEXT NOT NULL DEFAULT '',
                tx_pwr TEXT NOT NULL DEFAULT '',
                extra TEXT NOT NULL DEFAULT '{}',
                updated_at INTEGER NOT NULL,
                updated_by TEXT NOT NULL,
                deleted INTEGER NOT NULL DEFAULT 0,
                seq INTEGER NOT NULL DEFAULT 0
             );
             CREATE INDEX IF NOT EXISTS qso_start ON qso(start);
             CREATE INDEX IF NOT EXISTS qso_call ON qso(call);
             CREATE INDEX IF NOT EXISTS qso_seq ON qso(seq);
             CREATE TABLE IF NOT EXISTS meta (k TEXT PRIMARY KEY, v TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS profiles (
                name TEXT PRIMARY KEY,
                data TEXT NOT NULL,
                updated_at INTEGER NOT NULL
             );
             CREATE TABLE IF NOT EXISTS operations (
                uuid TEXT PRIMARY KEY,
                data TEXT NOT NULL,
                updated_at INTEGER NOT NULL
             );
             CREATE TABLE IF NOT EXISTS gear (
                uuid TEXT PRIMARY KEY,
                data TEXT NOT NULL,
                updated_at INTEGER NOT NULL
             );
             CREATE TABLE IF NOT EXISTS peers (
                device_id TEXT PRIMARY KEY,
                name TEXT NOT NULL DEFAULT '',
                last_seq INTEGER NOT NULL DEFAULT 0,
                last_sync INTEGER NOT NULL DEFAULT 0
             );",
        )?;
        Ok(Db { conn })
    }

    pub fn meta_get(&self, k: &str) -> Option<String> {
        self.conn
            .query_row("SELECT v FROM meta WHERE k=?1", [k], |r| r.get(0))
            .optional()
            .ok()
            .flatten()
    }
    pub fn meta_set(&self, k: &str, v: &str) {
        let _ = self.conn.execute(
            "INSERT INTO meta(k,v) VALUES(?1,?2) ON CONFLICT(k) DO UPDATE SET v=excluded.v",
            params![k, v],
        );
    }

    pub fn max_seq(&self) -> i64 {
        self.conn
            .query_row("SELECT COALESCE(MAX(seq),0) FROM qso", [], |r| r.get(0))
            .unwrap_or(0)
    }

    /// Le numéro de séquence local (synchro incrémentale) est calculé dans la même instruction : une saisie et une
    /// synchro simultanées ne peuvent pas prendre le même, sinon un QSO ne partirait jamais vers les autres PC.
    fn write(&self, q: &Qso) -> rusqlite::Result<()> {
        self.conn.execute(
            &format!("INSERT OR REPLACE INTO qso ({COLS}, seq) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,(SELECT COALESCE(MAX(seq),0)+1 FROM qso))"),
            params![
                q.uuid, q.call, q.start, q.freq, q.band, q.mode, q.rst_sent, q.rst_rcvd, q.name, q.qth,
                q.gridsquare, q.comment, q.station_callsign, q.my_gridsquare, q.tx_pwr,
                serde_json::to_string(&q.extra).unwrap_or_else(|_| "{}".into()),
                q.updated_at, q.updated_by, q.deleted as i64
            ],
        )?;
        Ok(())
    }

    /// Enregistre une modification locale (création, édition ou suppression)
    pub fn save_local(&self, q: &mut Qso, device_id: &str) -> rusqlite::Result<()> {
        if q.uuid.is_empty() {
            q.uuid = uuid::Uuid::new_v4().to_string();
        }
        q.updated_at = now_ms();
        q.updated_by = device_id.to_string();
        self.write(q)
    }

    pub fn get(&self, uuid: &str) -> Option<Qso> {
        self.conn
            .query_row(
                &format!("SELECT {COLS} FROM qso WHERE uuid=?1"),
                [uuid],
                row_to_qso,
            )
            .optional()
            .ok()
            .flatten()
    }

    /// Fusionne une version reçue (synchro ou import). Règle : la modification la plus récente gagne.
    /// Retourne true si la base a changé.
    pub fn merge(&self, q: &Qso) -> rusqlite::Result<bool> {
        if let Some(cur) = self.get(&q.uuid) {
            if (q.updated_at, &q.updated_by) <= (cur.updated_at, &cur.updated_by) {
                return Ok(false);
            }
        }
        self.write(q)?;
        Ok(true)
    }

    pub fn merge_many(&mut self, qs: &[Qso]) -> rusqlite::Result<usize> {
        // verrou d'écriture pris dès le début : plusieurs PC peuvent envoyer leurs QSO en même temps
        let tx = self.conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let db = Db {
            conn: unsafe_borrow(&tx),
        };
        let mut n = 0;
        for q in qs {
            if db.merge(q)? {
                n += 1;
            }
        }
        std::mem::forget(db);
        tx.commit()?;
        Ok(n)
    }

    pub fn all_active(&self) -> Vec<Qso> {
        let mut st = match self.conn.prepare(&format!(
            "SELECT {COLS} FROM qso WHERE deleted=0 ORDER BY start DESC"
        )) {
            Ok(s) => s,
            Err(_) => return vec![],
        };
        st.query_map([], row_to_qso)
            .map(|it| it.filter_map(|r| r.ok()).collect())
            .unwrap_or_default()
    }

    pub fn changed_since(&self, seq: i64) -> Vec<Qso> {
        let mut st = match self
            .conn
            .prepare(&format!("SELECT {COLS} FROM qso WHERE seq>?1 ORDER BY seq"))
        {
            Ok(s) => s,
            Err(_) => return vec![],
        };
        st.query_map([seq], row_to_qso)
            .map(|it| it.filter_map(|r| r.ok()).collect())
            .unwrap_or_default()
    }

    pub fn peer_last_seq(&self, device: &str) -> i64 {
        self.conn
            .query_row(
                "SELECT last_seq FROM peers WHERE device_id=?1",
                [device],
                |r| r.get(0),
            )
            .unwrap_or(0)
    }
    pub fn set_peer(&self, device: &str, name: &str, last_seq: i64) {
        let _ = self.conn.execute(
            "INSERT INTO peers(device_id,name,last_seq,last_sync) VALUES(?1,?2,?3,?4)
             ON CONFLICT(device_id) DO UPDATE SET name=excluded.name, last_seq=excluded.last_seq, last_sync=excluded.last_sync",
            params![device, name, last_seq, now_ms()],
        );
    }

    pub fn profiles(&self, include_deleted: bool) -> Vec<Profile> {
        let mut st = match self.conn.prepare("SELECT data FROM profiles ORDER BY name") {
            Ok(s) => s,
            Err(_) => return vec![],
        };
        st.query_map([], |r| r.get::<_, String>(0))
            .map(|it| {
                it.filter_map(|r| r.ok())
                    .filter_map(|t| serde_json::from_str::<Profile>(&t).ok())
                    .filter(|p| include_deleted || !p.deleted)
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn save_profile(&self, p: &mut Profile) {
        p.updated_at = now_ms();
        self.write_profile(p);
    }

    fn write_profile(&self, p: &Profile) {
        let _ = self.conn.execute(
            "INSERT OR REPLACE INTO profiles(name,data,updated_at) VALUES(?1,?2,?3)",
            params![
                p.name,
                serde_json::to_string(p).unwrap_or_default(),
                p.updated_at
            ],
        );
    }

    /// Fusion des profils reçus d'un autre PC (le plus récent gagne)
    pub fn merge_profiles(&self, ps: &[Profile]) -> usize {
        let local = self.profiles(true);
        let mut n = 0;
        for p in ps {
            let cur = local.iter().find(|l| l.name == p.name);
            if cur.map_or(true, |c| p.updated_at > c.updated_at) {
                self.write_profile(p);
                n += 1;
            }
        }
        n
    }

    pub fn operations(&self, include_deleted: bool) -> Vec<Operation> {
        let mut st = match self.conn.prepare("SELECT data FROM operations") {
            Ok(s) => s,
            Err(_) => return vec![],
        };
        let mut v: Vec<Operation> = st
            .query_map([], |r| r.get::<_, String>(0))
            .map(|it| {
                it.filter_map(|r| r.ok())
                    .filter_map(|t| serde_json::from_str::<Operation>(&t).ok())
                    .filter(|o| include_deleted || !o.deleted)
                    .collect()
            })
            .unwrap_or_default();
        v.sort_by(|a, b| (&b.date, b.updated_at).cmp(&(&a.date, a.updated_at)));
        v
    }

    pub fn save_operation(&self, o: &mut Operation) {
        if o.uuid.is_empty() {
            o.uuid = uuid::Uuid::new_v4().to_string();
        }
        o.updated_at = now_ms();
        self.write_operation(o);
    }

    fn write_operation(&self, o: &Operation) {
        let _ = self.conn.execute(
            "INSERT OR REPLACE INTO operations(uuid,data,updated_at) VALUES(?1,?2,?3)",
            params![
                o.uuid,
                serde_json::to_string(o).unwrap_or_default(),
                o.updated_at
            ],
        );
    }

    pub fn merge_operations(&self, os: &[Operation]) -> usize {
        let local = self.operations(true);
        let mut n = 0;
        for o in os {
            let cur = local.iter().find(|l| l.uuid == o.uuid);
            if cur.map_or(true, |c| o.updated_at > c.updated_at) {
                self.write_operation(o);
                n += 1;
            }
        }
        n
    }

    /// Carnet du matériel (postes, antennes…)
    pub fn gear(&self, include_deleted: bool) -> Vec<crate::gear::Gear> {
        let mut st = match self.conn.prepare("SELECT data FROM gear") {
            Ok(s) => s,
            Err(_) => return vec![],
        };
        let mut v: Vec<crate::gear::Gear> = st
            .query_map([], |r| r.get::<_, String>(0))
            .map(|it| {
                it.filter_map(|r| r.ok())
                    .filter_map(|t| serde_json::from_str::<crate::gear::Gear>(&t).ok())
                    .filter(|g| include_deleted || !g.deleted)
                    .collect()
            })
            .unwrap_or_default();
        v.sort_by(|a, b| (a.kind.order(), a.name.to_lowercase()).cmp(&(b.kind.order(), b.name.to_lowercase())));
        v
    }

    pub fn save_gear(&self, g: &mut crate::gear::Gear) {
        if g.uuid.is_empty() {
            g.uuid = uuid::Uuid::new_v4().to_string();
        }
        g.updated_at = now_ms();
        self.write_gear(g);
    }

    fn write_gear(&self, g: &crate::gear::Gear) {
        let _ = self.conn.execute(
            "INSERT OR REPLACE INTO gear(uuid,data,updated_at) VALUES(?1,?2,?3)",
            params![g.uuid, serde_json::to_string(g).unwrap_or_default(), g.updated_at],
        );
    }

    pub fn merge_gear(&self, gs: &[crate::gear::Gear]) -> usize {
        let local = self.gear(true);
        let mut n = 0;
        for g in gs {
            let cur = local.iter().find(|l| l.uuid == g.uuid);
            if cur.map_or(true, |c| g.updated_at > c.updated_at) {
                self.write_gear(g);
                n += 1;
            }
        }
        n
    }

    /// Copie cohérente de la base (pour la sauvegarde)
    pub fn snapshot_to(&self, dest: &Path) -> rusqlite::Result<()> {
        let _ = std::fs::remove_file(dest);
        self.conn
            .execute("VACUUM INTO ?1", [dest.to_string_lossy().to_string()])?;
        Ok(())
    }
}

/// Permet d'utiliser les méthodes de Db à l'intérieur d'une transaction.
fn unsafe_borrow(tx: &rusqlite::Transaction) -> Connection {
    // SAFETY: la Connection créée partage le handle SQLite de la transaction ; elle est
    // oubliée (mem::forget) avant la fin de la transaction et n'est jamais fermée.
    unsafe { Connection::from_handle(tx.handle()).expect("handle") }
}

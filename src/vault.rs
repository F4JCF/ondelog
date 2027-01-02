//! Mots de passe et clés des réglages, chiffrés dans `settings.json`.
//!
//! Une clé de 32 octets, tirée au hasard sur chaque PC, chiffre les champs secrets (ChaCha20-Poly1305). Elle est gardée
//! par le système : sous Windows, chiffrée pour la session de l'utilisateur (DPAPI) ; sous Linux, dans le trousseau de
//! clés (Secret Service : GNOME Keyring, KWallet, KeePassXC).
//!
//! `settings.json` contient un bloc par PC (« coffre ») : en mode portable, la clé USB passe d'un PC à l'autre et chacun
//! ne relit que son bloc. Si le coffre du système ne répond pas, les blocs sont gardés tels quels et les mots de passe
//! saisis restent en clair, comme avant, avec un avertissement ; ils sont protégés au lancement suivant.
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, CHACHA20_POLY1305, NONCE_LEN};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use std::sync::Mutex;

/// Champs de `Settings` à protéger
pub const SECRETS: &[&str] = &[
    "sync_key",
    "nc_password",
    "sota_pass",
    "parc_key",
    "eqsl_password",
    "lotw_password",
    "clublog_password",
    "clublog_api",
    "clublog_token",
    "remote_srv_pass",
    "remote_pass",
    "qrz_password",
    "hamqth_password",
    "qrzcq_password",
    "qrz_logbook_key",
    "hrdlog_code",
    "qrzcq_key",
    "qsl_accounts",
];
/// Nom du bloc dans settings.json
const FIELD: &str = "coffre";
/// Blocs gardés au plus (un par PC en mode portable)
const MAX_BLOCKS: usize = 20;

type Key = [u8; 32];

#[derive(Clone, Default, Serialize, Deserialize, PartialEq, Debug)]
#[serde(default)]
struct Block {
    /// empreinte de la clé : dit quel PC peut relire ce bloc
    id: String,
    /// Windows : clé du bloc, chiffrée par Windows pour cet utilisateur
    #[serde(skip_serializing_if = "String::is_empty")]
    cle: String,
    data: String,
}

#[derive(Clone, PartialEq, Debug)]
pub enum State {
    /// mots de passe chiffrés
    Ok,
    /// des mots de passe existent, mais protégés sur un autre PC (ou le trousseau a été remis à zéro) : à ressaisir ici
    Elsewhere,
    /// coffre du système absent ou verrouillé : mots de passe en clair
    Unavailable(String),
}

struct Vault {
    /// clé de ce PC et son empreinte
    key: Option<(Key, String)>,
    /// Windows : la même clé, chiffrée par Windows (voir `Block::cle`)
    cle: String,
    blocks: Vec<Block>,
    state: State,
    /// au moins un mot de passe est enregistré
    used: bool,
}

/// None : coffre pas encore ouvert (tests) ; les réglages sont alors écrits tels quels
static VAULT: Mutex<Option<Vault>> = Mutex::new(None);

/// État à montrer ; None s'il n'y a aucun mot de passe à protéger
pub fn state() -> Option<State> {
    VAULT.lock().unwrap().as_ref().filter(|v| v.used).map(|v| v.state.clone())
}

/// Texte pour l'utilisateur : (message, avertissement)
pub fn notice() -> Option<(String, bool)> {
    Some(match state()? {
        State::Ok if cfg!(windows) => ("🔒 Mots de passe chiffrés, protégés par votre session Windows".into(), false),
        State::Ok => ("🔒 Mots de passe chiffrés, protégés par le trousseau de clés de Linux".into(), false),
        State::Elsewhere => ("Mots de passe protégés sur un autre PC : à saisir une fois sur celui-ci".into(), true),
        State::Unavailable(e) => (format!("Mots de passe non chiffrés, coffre du système indisponible : {e}"), true),
    })
}

fn key_id(k: &Key) -> String {
    let mut h = Sha256::new();
    h.update(b"ondelog-coffre-id:");
    h.update(k);
    hex::encode(&h.finalize()[..8])
}

fn cipher(k: &Key) -> LessSafeKey {
    LessSafeKey::new(UnboundKey::new(&CHACHA20_POLY1305, k).expect("clé de 32 octets"))
}

fn seal(k: &Key, id: &str, plain: &[u8]) -> Option<String> {
    let nonce: [u8; NONCE_LEN] = rand::random();
    let mut b = plain.to_vec();
    cipher(k).seal_in_place_append_tag(Nonce::assume_unique_for_key(nonce), Aad::from(id.as_bytes()), &mut b).ok()?;
    let mut out = nonce.to_vec();
    out.extend(b);
    Some(B64.encode(out))
}

fn open(k: &Key, id: &str, data: &str) -> Option<Map<String, Value>> {
    let mut b = B64.decode(data).ok()?;
    if b.len() < NONCE_LEN {
        return None;
    }
    let mut body = b.split_off(NONCE_LEN);
    let nonce = Nonce::try_assume_unique_for_key(&b).ok()?;
    let p = cipher(k).open_in_place(nonce, Aad::from(id.as_bytes()), &mut body).ok()?;
    serde_json::from_slice(p).ok()
}

fn filled(v: &Map<String, Value>, f: &str) -> bool {
    v.get(f).and_then(|x| x.as_str()).is_some_and(|s| !s.is_empty())
}

impl Vault {
    /// Remet les mots de passe dans les réglages lus. Une valeur en clair (ancienne version, ou coffre indisponible la
    /// fois d'avant) est plus récente que le bloc : elle l'emporte.
    fn restore(&mut self, v: &mut Map<String, Value>) {
        let Some((k, id)) = &self.key else { return };
        let mine = self.blocks.iter().find(|b| &b.id == id).and_then(|b| open(k, id, &b.data));
        if mine.is_none() && !self.blocks.is_empty() && !SECRETS.iter().any(|f| filled(v, f)) {
            self.state = State::Elsewhere;
        }
        for (f, x) in mine.unwrap_or_default() {
            if SECRETS.contains(&f.as_str()) && !filled(v, &f) {
                v.insert(f, x);
            }
        }
    }

    /// Retire les mots de passe des réglages à écrire et ajoute les blocs chiffrés
    fn protect(&mut self, v: &mut Map<String, Value>) {
        self.used = !self.blocks.is_empty() || SECRETS.iter().any(|f| filled(v, f));
        if let Some((k, id)) = &self.key {
            let secrets: Map<String, Value> = SECRETS
                .iter()
                .filter(|f| filled(v, f))
                .map(|f| (f.to_string(), v[*f].clone()))
                .collect();
            let sealed = serde_json::to_vec(&secrets).ok().and_then(|p| seal(k, id, &p));
            // rien n'est retiré du fichier avant d'avoir relu le bloc chiffré
            if let Some(data) = sealed.filter(|d| open(k, id, d).as_ref() == Some(&secrets)) {
                self.blocks.retain(|b| &b.id != id);
                if !secrets.is_empty() {
                    self.blocks.push(Block { id: id.clone(), cle: self.cle.clone(), data });
                }
                let n = self.blocks.len().saturating_sub(MAX_BLOCKS);
                self.blocks.drain(..n);
                for f in secrets.keys() {
                    v.insert(f.clone(), Value::String(String::new()));
                }
                if !secrets.is_empty() {
                    self.state = State::Ok;
                }
            }
        }
        if !self.blocks.is_empty() {
            v.insert(FIELD.into(), serde_json::to_value(&self.blocks).unwrap_or_default());
        }
    }
}

fn blocks_of(v: &Map<String, Value>) -> Vec<Block> {
    v.get(FIELD).cloned().and_then(|x| serde_json::from_value(x).ok()).unwrap_or_default()
}

/// Au démarrage : ouvre le coffre du système et complète les réglages lus dans settings.json
pub fn load(v: &mut Map<String, Value>) {
    let blocks = blocks_of(v);
    let mut vault = match system::key(&blocks) {
        Ok((k, cle)) => Vault { key: Some((k, key_id(&k))), cle, blocks, state: State::Ok, used: false },
        Err(e) => Vault { key: None, cle: String::new(), blocks, state: State::Unavailable(e), used: false },
    };
    vault.restore(v);
    *VAULT.lock().unwrap() = Some(vault);
}

/// Avant l'écriture de settings.json
pub fn save(v: &mut Map<String, Value>) {
    if let Some(vault) = VAULT.lock().unwrap().as_mut() {
        vault.protect(v);
    }
}

/// Windows : la clé de chaque bloc est chiffrée par DPAPI, lisible seulement dans la session de cet utilisateur
#[cfg(windows)]
mod system {
    use super::{Block, Key, B64};
    use base64::Engine;

    #[repr(C)]
    struct Blob {
        len: u32,
        data: *mut u8,
    }
    const UI_FORBIDDEN: u32 = 1;

    #[link(name = "crypt32")]
    extern "system" {
        fn CryptProtectData(input: *const Blob, descr: *const u16, entropy: *const Blob, reserved: *mut core::ffi::c_void, prompt: *mut core::ffi::c_void, flags: u32, out: *mut Blob) -> i32;
        fn CryptUnprotectData(input: *const Blob, descr: *mut *mut u16, entropy: *const Blob, reserved: *mut core::ffi::c_void, prompt: *mut core::ffi::c_void, flags: u32, out: *mut Blob) -> i32;
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn LocalFree(p: *mut core::ffi::c_void) -> *mut core::ffi::c_void;
    }

    fn dpapi(protect: bool, x: &[u8]) -> Option<Vec<u8>> {
        use std::ptr::{null, null_mut};
        let mut x = x.to_vec();
        let input = Blob { len: x.len() as u32, data: x.as_mut_ptr() };
        let mut out = Blob { len: 0, data: null_mut() };
        // SAFETY : « input » pointe sur x, vivant pendant l'appel ; « out » est alloué par Windows, copié puis libéré
        unsafe {
            let ok = if protect {
                CryptProtectData(&input, null(), null(), null_mut(), null_mut(), UI_FORBIDDEN, &mut out)
            } else {
                CryptUnprotectData(&input, null_mut(), null(), null_mut(), null_mut(), UI_FORBIDDEN, &mut out)
            };
            if ok == 0 || out.data.is_null() {
                return None;
            }
            let r = std::slice::from_raw_parts(out.data, out.len as usize).to_vec();
            LocalFree(out.data.cast());
            Some(r)
        }
    }

    /// Clé de ce PC et sa forme à garder dans settings.json
    pub(super) fn key(blocks: &[Block]) -> Result<(Key, String), String> {
        for b in blocks.iter().filter(|b| !b.cle.is_empty()) {
            let k = B64.decode(&b.cle).ok().and_then(|x| dpapi(false, &x)).and_then(|x| Key::try_from(x).ok());
            if let Some(k) = k.filter(|k| super::key_id(k) == b.id) {
                return Ok((k, b.cle.clone()));
            }
        }
        let k: Key = rand::random();
        let c = dpapi(true, &k).ok_or("la protection de Windows a échoué")?;
        if dpapi(false, &c).as_deref() != Some(&k[..]) {
            return Err("la protection de Windows a échoué".into());
        }
        Ok((k, B64.encode(c)))
    }
}

/// Linux : la clé est un élément du trousseau, par le service D-Bus org.freedesktop.secrets
#[cfg(not(windows))]
mod system {
    use super::{Block, Key};
    use std::collections::HashMap;
    use std::time::Duration;
    use zbus::blocking::{Connection, Proxy};
    use zbus::zvariant::{ObjectPath, OwnedObjectPath, OwnedValue, Value};

    const DEST: &str = "org.freedesktop.secrets";
    const ROOT: &str = "/org/freedesktop/secrets";
    /// le temps de taper le mot de passe du trousseau s'il est verrouillé
    const WAIT: Duration = Duration::from_secs(90);

    type Secret = (OwnedObjectPath, Vec<u8>, Vec<u8>, String);

    pub(super) fn key(_: &[Block]) -> Result<(Key, String), String> {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(fetch().map_err(|e| e.to_string()));
        });
        match rx.recv_timeout(WAIT) {
            Ok(r) => r.map(|k| (k, String::new())),
            Err(_) => Err("le trousseau de clés est resté verrouillé".into()),
        }
    }

    fn proxy<'a>(c: &Connection, path: ObjectPath<'a>, iface: &'static str) -> zbus::Result<Proxy<'a>> {
        Proxy::new(c, DEST, path, iface)
    }

    /// Attend la réponse de l'utilisateur à une demande du trousseau (« / » : rien à demander)
    fn prompt(c: &Connection, p: &OwnedObjectPath) -> zbus::Result<Option<OwnedValue>> {
        if p.as_str() == "/" {
            return Ok(None);
        }
        let px = proxy(c, p.as_ref(), "org.freedesktop.Secret.Prompt")?;
        let mut done = px.receive_signal("Completed")?;
        px.call::<_, _, ()>("Prompt", &(""))?;
        let m = done.next().ok_or_else(|| zbus::Error::Failure("trousseau fermé".into()))?;
        let (dismissed, v): (bool, OwnedValue) = m.body().deserialize()?;
        if dismissed {
            return Err(zbus::Error::Failure("ouverture du trousseau refusée".into()));
        }
        Ok(Some(v))
    }

    fn unlock(c: &Connection, svc: &Proxy, path: &ObjectPath) -> zbus::Result<()> {
        let (_, p): (Vec<OwnedObjectPath>, OwnedObjectPath) = svc.call("Unlock", &(vec![path]))?;
        prompt(c, &p).map(|_| ())
    }

    fn read(c: &Connection, svc: &Proxy, session: &OwnedObjectPath, attrs: &HashMap<&str, &str>) -> zbus::Result<Option<Key>> {
        let (open, locked): (Vec<OwnedObjectPath>, Vec<OwnedObjectPath>) = svc.call("SearchItems", &(attrs))?;
        if let (true, Some(l)) = (open.is_empty(), locked.first()) {
            unlock(c, svc, l)?;
        }
        for i in open.iter().chain(&locked) {
            let it = proxy(c, i.as_ref(), "org.freedesktop.Secret.Item")?;
            let (s,): (Secret,) = it.call_method("GetSecret", &(session))?.body().deserialize()?;
            if let Some(k) = hex::decode(&s.2).ok().and_then(|b| Key::try_from(b).ok()) {
                return Ok(Some(k));
            }
        }
        Ok(None)
    }

    fn fetch() -> zbus::Result<Key> {
        let c = Connection::session()?;
        let svc = proxy(&c, ObjectPath::try_from(ROOT)?, "org.freedesktop.Secret.Service")?;
        let (_, session): (OwnedValue, OwnedObjectPath) = svc.call("OpenSession", &("plain", Value::from("")))?;
        let attrs = HashMap::from([("application", "ondelog"), ("usage", "reglages")]);
        if let Some(k) = read(&c, &svc, &session, &attrs)? {
            return Ok(k);
        }
        let k: Key = rand::random();
        let mut coll: OwnedObjectPath = svc.call("ReadAlias", &("default"))?;
        if coll.as_str() == "/" {
            // aucun trousseau par défaut : le service en crée un (l'utilisateur choisit son mot de passe)
            let props = HashMap::from([("org.freedesktop.Secret.Collection.Label", Value::from("Login"))]);
            let (made, p): (OwnedObjectPath, OwnedObjectPath) = svc.call("CreateCollection", &(props, "default"))?;
            coll = match prompt(&c, &p)? {
                Some(v) => OwnedObjectPath::try_from(v)?,
                None => made,
            };
        }
        unlock(&c, &svc, &coll)?;
        let props = HashMap::from([
            ("org.freedesktop.Secret.Item.Label", Value::from("OndeLog : clé des mots de passe")),
            ("org.freedesktop.Secret.Item.Attributes", Value::from(attrs.clone())),
        ]);
        let secret = (&session, Vec::<u8>::new(), hex::encode(k).into_bytes(), "text/plain");
        let px = proxy(&c, coll.as_ref(), "org.freedesktop.Secret.Collection")?;
        let (_, p): (OwnedObjectPath, OwnedObjectPath) = px.call("CreateItem", &(props, secret, false))?;
        prompt(&c, &p)?;
        // on ne s'en sert que si le trousseau la rend bien
        match read(&c, &svc, &session, &attrs)? {
            Some(r) => Ok(r),
            None => Err(zbus::Error::Failure("le trousseau n'a pas gardé la clé".into())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vault(k: u8, blocks: Vec<Block>) -> Vault {
        let k = [k; 32];
        Vault { key: Some((k, key_id(&k))), cle: String::new(), blocks, state: State::Ok, used: false }
    }
    fn map(pairs: &[(&str, &str)]) -> Map<String, Value> {
        pairs.iter().map(|(k, v)| (k.to_string(), Value::from(*v))).collect()
    }

    #[test]
    fn champs_connus() {
        // un champ renommé dans Settings ne doit pas sortir de la protection sans qu'on le voie
        let v = serde_json::to_value(crate::settings::Settings::default()).unwrap();
        for f in SECRETS {
            assert!(v.get(*f).is_some_and(|x| x.is_string()), "{f}");
        }
        for f in v.as_object().unwrap().keys() {
            let l = f.to_lowercase();
            let sensible = ["password", "_pass", "_key", "token", "_api", "_code"].iter().any(|x| l.ends_with(x));
            assert!(!sensible || SECRETS.contains(&f.as_str()), "{f} n'est pas protégé");
        }
    }

    #[test]
    fn aller_retour() {
        let mut a = vault(1, vec![]);
        let mut v = map(&[("qrz_user", "F4ABC"), ("qrz_password", "secret-qrz"), ("nc_password", "")]);
        a.protect(&mut v);
        let txt = serde_json::to_string(&v).unwrap();
        assert!(!txt.contains("secret-qrz") && txt.contains("F4ABC"));
        let mut b = vault(1, blocks_of(&v));
        b.restore(&mut v);
        assert_eq!((v["qrz_password"].as_str(), &b.state), (Some("secret-qrz"), &State::Ok));
        // bloc modifié : rien n'est rendu
        let mut bad = blocks_of(&v);
        let mut raw = B64.decode(&bad[0].data).unwrap();
        *raw.last_mut().unwrap() ^= 1;
        bad[0].data = B64.encode(raw);
        assert!(open(&[1; 32], &bad[0].id, &bad[0].data).is_none());
    }

    #[test]
    fn cle_usb_entre_deux_pc() {
        let mut v = map(&[("qrz_password", "mdp")]);
        vault(1, vec![]).protect(&mut v);
        // autre PC : illisible, à ressaisir ; le bloc du premier reste
        let mut b = vault(2, blocks_of(&v));
        let mut w = v.clone();
        b.restore(&mut w);
        assert_eq!((w["qrz_password"].as_str(), &b.state), (Some(""), &State::Elsewhere));
        w.insert("qrz_password".into(), "mdp".into());
        b.protect(&mut w);
        assert_eq!((b.blocks.len(), &b.state), (2, &State::Ok));
        let mut a = vault(1, blocks_of(&w));
        a.restore(&mut w);
        assert_eq!(w["qrz_password"], "mdp");
    }

    #[test]
    fn coffre_indisponible() {
        let mut v = map(&[("qrz_password", "un"), ("lotw_password", "deux")]);
        vault(1, vec![]).protect(&mut v);
        // trousseau verrouillé : le bloc reste, le mot de passe tapé est gardé en clair
        let mut n = Vault { key: None, cle: String::new(), blocks: blocks_of(&v), state: State::Unavailable("x".into()), used: false };
        n.restore(&mut v);
        assert_eq!(v["qrz_password"], "");
        v.insert("qrz_password".into(), "nouveau".into());
        n.protect(&mut v);
        assert_eq!((v["qrz_password"].as_str(), blocks_of(&v).len()), (Some("nouveau"), 1));
        // fois suivante : tout est repris puis chiffré
        let mut a = vault(1, blocks_of(&v));
        a.restore(&mut v);
        assert_eq!((v["qrz_password"].as_str(), v["lotw_password"].as_str()), (Some("nouveau"), Some("deux")));
        a.protect(&mut v);
        assert_eq!(v["qrz_password"], "");
    }

    /// Le vrai coffre du système ; sous Linux, demande un trousseau (dbus-run-session + gnome-keyring), donc à la main :
    /// cargo test -- --ignored coffre_du_systeme
    #[test]
    #[cfg_attr(not(windows), ignore)]
    fn coffre_du_systeme() {
        let (k, cle) = system::key(&[]).unwrap();
        let b = Block { id: key_id(&k), cle, data: String::new() };
        assert_eq!(system::key(&[b]).unwrap().0, k);
    }
}

//! Signature des versions publiées (Ed25519).
//!
//! Chaque version est accompagnée du fichier `OndeLog-signature.json` : numéro de version, empreinte SHA-256 de chaque
//! exécutable et signature. OndeLog n'accepte une mise à jour que si la signature correspond à `PUBLIC_KEY` : un fichier
//! remplacé, ou une version d'un autre numéro présentée comme nouvelle, est refusé.
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, CHACHA20_POLY1305, NONCE_LEN};
use ring::pbkdf2;
use ring::rand::{SecureRandom, SystemRandom};
use ring::signature::{Ed25519KeyPair, KeyPair, UnparsedPublicKey, ED25519};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::num::NonZeroU32;

/// Clé publique des versions (32 octets en hexadécimal). None : signature pas encore exigée.
pub const PUBLIC_KEY: Option<&str> = None;
/// Fichier de signature joint à chaque version
pub const FILE: &str = "OndeLog-signature.json";

#[derive(Serialize, Deserialize, Debug, PartialEq)]
pub struct Manifest {
    pub version: String,
    /// nom du fichier -> empreinte SHA-256 en hexadécimal
    pub files: BTreeMap<String, String>,
    #[serde(default)]
    pub sig: String,
}

/// Texte signé : tout ce qui est utilisé ensuite y figure
fn message(m: &Manifest) -> Vec<u8> {
    serde_json::to_vec(&("ondelog-version-1", &m.version, &m.files)).unwrap_or_default()
}

/// Signe une version ; `seed` est la clé secrète
pub fn sign(seed: &[u8; 32], version: &str, files: BTreeMap<String, String>) -> Option<Manifest> {
    let mut m = Manifest { version: version.into(), files, sig: String::new() };
    m.sig = B64.encode(Ed25519KeyPair::from_seed_unchecked(seed).ok()?.sign(&message(&m)));
    Some(m)
}

/// Vérifie le fichier de signature et rend l'empreinte attendue de `asset`
pub fn expected_sha(public: &str, text: &str, version: &str, asset: &str) -> Result<String, String> {
    let bad = || "signature de la version non valable : mise à jour refusée".to_string();
    let m: Manifest = serde_json::from_str(text).map_err(|_| bad())?;
    let key = hex::decode(public).map_err(|_| bad())?;
    let sig = B64.decode(&m.sig).map_err(|_| bad())?;
    UnparsedPublicKey::new(&ED25519, key).verify(&message(&m), &sig).map_err(|_| bad())?;
    if m.version != version {
        return Err(bad());
    }
    m.files.get(asset).filter(|h| h.len() == 64).map(|h| h.to_lowercase()).ok_or_else(bad)
}

/// Longueur minimale du mot de passe de la clé
pub const MIN_PASS: usize = 12;
const ROUNDS: u32 = 600_000;

/// Fichier de la clé secrète, chiffrée par un mot de passe : une copie du fichier seul ne permet pas de signer
#[derive(Serialize, Deserialize)]
pub struct KeyFile {
    /// clé publique (hexadécimal)
    pub public: String,
    salt: String,
    data: String,
}

/// Clé de chiffrement tirée du mot de passe ; le sel n'est utilisé qu'une fois, le nonce peut donc être fixe
fn cipher(pass: &str, salt: &[u8]) -> Option<LessSafeKey> {
    let mut k = [0u8; 32];
    pbkdf2::derive(pbkdf2::PBKDF2_HMAC_SHA256, NonZeroU32::new(ROUNDS)?, salt, pass.as_bytes(), &mut k);
    Some(LessSafeKey::new(UnboundKey::new(&CHACHA20_POLY1305, &k).ok()?))
}

fn public_of(seed: &[u8; 32]) -> Option<String> {
    Some(hex::encode(Ed25519KeyPair::from_seed_unchecked(seed).ok()?.public_key()))
}

impl KeyFile {
    pub fn create(pass: &str) -> Option<KeyFile> {
        let mut seed = [0u8; 32];
        let mut salt = [0u8; 16];
        let rng = SystemRandom::new();
        rng.fill(&mut seed).ok()?;
        rng.fill(&mut salt).ok()?;
        let public = public_of(&seed)?;
        let mut b = seed.to_vec();
        cipher(pass, &salt)?.seal_in_place_append_tag(Nonce::assume_unique_for_key([0; NONCE_LEN]), Aad::from(public.as_bytes()), &mut b).ok()?;
        Some(KeyFile { public, salt: B64.encode(salt), data: B64.encode(b) })
    }
    /// Rend la clé secrète ; None si le mot de passe est faux
    pub fn open(&self, pass: &str) -> Option<[u8; 32]> {
        let mut b = B64.decode(&self.data).ok()?;
        let p = cipher(pass, &B64.decode(&self.salt).ok()?)?
            .open_in_place(Nonce::assume_unique_for_key([0; NONCE_LEN]), Aad::from(self.public.as_bytes()), &mut b)
            .ok()?;
        let seed = <[u8; 32]>::try_from(&*p).ok()?;
        (public_of(&seed)? == self.public).then_some(seed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signature() {
        let seed = [7u8; 32];
        let public = hex::encode(Ed25519KeyPair::from_seed_unchecked(&seed).unwrap().public_key());
        let sha = "ab".repeat(32);
        let m = sign(&seed, "0.70.0", BTreeMap::from([("OndeLog.exe".into(), sha.clone())])).unwrap();
        let ok = serde_json::to_string(&m).unwrap();
        assert_eq!(expected_sha(&public, &ok, "0.70.0", "OndeLog.exe"), Ok(sha));
        // empreinte changée, version changée, ancienne version présentée comme nouvelle, fichier absent, autre clé
        assert!(expected_sha(&public, &ok.replace("abab", "cdcd"), "0.70.0", "OndeLog.exe").is_err());
        assert!(expected_sha(&public, &ok.replace("0.70.0", "0.71.0"), "0.71.0", "OndeLog.exe").is_err());
        assert!(expected_sha(&public, &ok, "0.71.0", "OndeLog.exe").is_err());
        assert!(expected_sha(&public, &ok, "0.70.0", "ondelog-linux-x86_64").is_err());
        let other = hex::encode(Ed25519KeyPair::from_seed_unchecked(&[8; 32]).unwrap().public_key());
        assert!(expected_sha(&other, &ok, "0.70.0", "OndeLog.exe").is_err());
        assert!(expected_sha(&public, "", "0.70.0", "OndeLog.exe").is_err());
    }

    #[test]
    fn cle_protegee_par_mot_de_passe() {
        let k = KeyFile::create("un mot de passe long").unwrap();
        let k: KeyFile = serde_json::from_str(&serde_json::to_string(&k).unwrap()).unwrap();
        assert!(k.open("un autre mot de passe").is_none());
        let seed = k.open("un mot de passe long").unwrap();
        let m = sign(&seed, "1.0.0", [("a".to_string(), "ab".repeat(32))].into()).unwrap();
        assert!(expected_sha(&k.public, &serde_json::to_string(&m).unwrap(), "1.0.0", "a").is_ok());
    }

    #[test]
    fn cle_publique_valable() {
        assert!(PUBLIC_KEY.is_none_or(|k| hex::decode(k).is_ok_and(|b| b.len() == 32)));
    }
}

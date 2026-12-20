//! Contrôle du poste (CAT) : lecture fréquence, mode, S-mètre, ROS (SWR) et émission.
//!
//! Protocoles natifs par port série : Icom CI-V, Kenwood / Elecraft, Yaesu (CAT texte récent)
//! et Yaesu FT-817/818/857/897 (CAT binaire 5 octets). Hamlib rigctld reste disponible en option.

use crate::cw::CwDialect;
use crate::shared::Shared;
use crate::rigctl::{Ctl, ISpec};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Clone, Debug, PartialEq, Default)]
pub struct RigState {
    pub freq: f64,
    /// Mode dans la notation Hamlib : USB, LSB, CW, CWR, FM, AM, RTTY, PKTUSB…
    pub mode: String,
    /// Niveau du signal en dB par rapport à S9 (S0 = -54, S9 = 0, S9+60 = 60)
    pub smeter: Option<f32>,
    pub swr: Option<f32>,
    pub tx: bool,
    /// Puissance de sortie en émission (W, approchée d'après le galvanomètre PO du poste)
    pub po: Option<f32>,
    /// Courant consommé en émission (A, approché d'après le galvanomètre ID du poste)
    pub id: Option<f32>,
    /// Fréquence du VFO B (MHz), si le poste la donne
    pub vfo_b: Option<f64>,
}

/// Interpolation linéaire dans une table d'étalonnage (brut, valeur)
pub fn cal(raw: f32, t: &[(f32, f32)]) -> f32 {
    if raw <= t[0].0 {
        return t[0].1;
    }
    for w in t.windows(2) {
        if raw <= w[1].0 {
            let k = (raw - w[0].0) / (w[1].0 - w[0].0).max(1e-6);
            return w[0].1 + k * (w[1].1 - w[0].1);
        }
    }
    t[t.len() - 1].1
}

/// Étalonnages repris de Hamlib (IC-7300, FT-991) ; valeurs approchées pour les autres modèles
const ICOM_PO_W: &[(f32, f32)] = &[(0.0, 0.0), (21.0, 5.0), (43.0, 10.0), (65.0, 15.0), (83.0, 20.0), (95.0, 25.0), (105.0, 30.0), (124.0, 40.0), (143.0, 50.0), (183.0, 75.0), (213.0, 100.0), (255.0, 120.0)];
const ICOM_ID_A: &[(f32, f32)] = &[(0.0, 0.0), (97.0, 10.0), (146.0, 15.0), (241.0, 25.0)];
const YAESU_PO_W: &[(f32, f32)] = &[(0.0, 0.0), (10.0, 0.8), (50.0, 8.0), (100.0, 26.0), (150.0, 54.0), (200.0, 92.0), (250.0, 140.0)];
const YAESU_ID_A: &[(f32, f32)] = &[(0.0, 0.0), (255.0, 25.0)];

/// Ordre de l'interface vers le poste
#[derive(Clone, PartialEq, Debug)]
pub enum RigCmd {
    /// fréquence en MHz
    Freq(f64),
    /// mode Hamlib : USB, LSB, CW, AM, FM, RTTY, PKTUSB, PKTLSB, PKTFM
    Mode(String),
    /// texte CW à émettre par le keyer du poste
    Cw(String),
    /// arrêt de l'émission CW en cours
    CwStop,
    /// lecture d'une mémoire du keyer du poste (1 à 5)
    CwMem(u8),
    /// break-in (BK-IN) : le poste passe tout seul en émission quand on manipule
    BreakIn(bool),
    /// émission (true) ou réception (false)
    Ptt(bool),
    /// lecture des mémoires du poste (groupe ou bande pour les Icom qui en ont)
    MemRead { group: u32 },
    /// rappel d'un canal mémoire : le poste passe en mode mémoire sur ce canal (nom affiché)
    MemSelect { model: String, group: u32, ch: u32 },
    /// émission d'une mémoire vocale enregistrée dans le poste (0 : arrêt)
    VoiceMem(u8),
    /// écriture de canaux mémoire ; template : un canal lu qui sert de modèle (Icom)
    MemWrite {
        group: u32,
        mems: Vec<crate::mem::Mem>,
        template: String,
    },
    /// split : réception VFO A, émission VFO B (satellites)
    Split(bool),
    /// fréquence d'émission (VFO B) en MHz
    TxFreq(f64),
    /// mode d'émission (VFO B), notation Hamlib
    TxMode(String),
    /// tonalité CTCSS à l'émission (Hz), None : arrêt
    Tone(Option<f64>),
    /// lecture des réglages d'émission (résultat dans Status.tx_audio)
    TxGet,
    /// réglage d'émission : niveaux 0-100 (puissance en W sauf Icom et rigctld : en %), marche/arrêt 0/1
    TxSet(TxParam, i32),
    /// lecture des commandes de façade (résultat dans Status.ctl_vals)
    CtlGet,
    /// réglage d'une commande de façade (bouton : valeur ignorée)
    CtlSet(crate::rigctl::Ctl, i32),
    /// lecture des menus EX (Yaesu) de from à to (résultat dans Status.menu_read)
    MenuRead { from: u16, to: u16 },
    /// écriture d'un menu EX (valeur brute), puis relecture (résultat dans Status.menu_set)
    MenuSet(u16, String),
}

/// Réglages d'émission du poste
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Hash)]
pub enum TxParam {
    Power,
    Mic,
    Proc,
    ProcLvl,
    MicEq,
    Mon,
    MonLvl,
    Vox,
    VoxGain,
}

impl TxParam {
    pub const ALL: [TxParam; 9] = [TxParam::Power, TxParam::Mic, TxParam::Proc, TxParam::ProcLvl, TxParam::MicEq, TxParam::Mon, TxParam::MonLvl, TxParam::Vox, TxParam::VoxGain];
    pub fn is_switch(self) -> bool {
        matches!(self, TxParam::Proc | TxParam::MicEq | TxParam::Mon | TxParam::Vox)
    }
    pub fn key(self) -> &'static str {
        match self {
            TxParam::Power => "power",
            TxParam::Mic => "mic",
            TxParam::Proc => "proc",
            TxParam::ProcLvl => "proc_lvl",
            TxParam::MicEq => "mic_eq",
            TxParam::Mon => "mon",
            TxParam::MonLvl => "mon_lvl",
            TxParam::Vox => "vox",
            TxParam::VoxGain => "vox_gain",
        }
    }
    pub fn from_key(k: &str) -> Option<TxParam> {
        TxParam::ALL.iter().copied().find(|p| p.key() == k)
    }
    /// Yaesu récents (FT-991A…) : (lecture, écriture avec {})
    fn yaesu(self) -> (&'static str, &'static str) {
        match self {
            TxParam::Power => ("PC;", "PC{:03};"),
            TxParam::Mic => ("MG;", "MG{:03};"),
            TxParam::Proc => ("PR0;", "PR0{};"),
            TxParam::MicEq => ("PR1;", "PR1{};"),
            TxParam::ProcLvl => ("PL;", "PL{:03};"),
            TxParam::Mon => ("ML0;", "ML0{:03};"),
            TxParam::MonLvl => ("ML1;", "ML1{:03};"),
            TxParam::Vox => ("VX;", "VX{};"),
            TxParam::VoxGain => ("VG;", "VG{:03};"),
        }
    }
    /// Kenwood / Elecraft : réglages communs
    fn kenwood(self, elecraft: bool) -> Option<(&'static str, &'static str)> {
        match self {
            TxParam::Power => Some(("PC;", "PC{:03};")),
            TxParam::Mic => Some(("MG;", "MG{:03};")),
            TxParam::Proc if !elecraft => Some(("PR;", "PR{};")),
            TxParam::Vox if !elecraft => Some(("VX;", "VX{};")),
            _ => None,
        }
    }
    /// Icom : (commande 14 = niveau 0-255 ou 16 = fonction, sous-commande)
    fn icom(self) -> Option<(u8, u8)> {
        match self {
            TxParam::Power => Some((0x14, 0x0A)),
            TxParam::Mic => Some((0x14, 0x0B)),
            TxParam::ProcLvl => Some((0x14, 0x0E)),
            TxParam::MonLvl => Some((0x14, 0x15)),
            TxParam::VoxGain => Some((0x14, 0x16)),
            TxParam::Proc => Some((0x16, 0x44)),
            TxParam::Mon => Some((0x16, 0x45)),
            TxParam::Vox => Some((0x16, 0x46)),
            TxParam::MicEq => None,
        }
    }
    /// rigctld : (niveau ou fonction Hamlib, est une fonction)
    fn hamlib(self) -> Option<(&'static str, bool)> {
        match self {
            TxParam::Power => Some(("RFPOWER", false)),
            TxParam::Mic => Some(("MICGAIN", false)),
            TxParam::ProcLvl => Some(("COMP", false)),
            TxParam::MonLvl => Some(("MONITOR_GAIN", false)),
            TxParam::VoxGain => Some(("VOXGAIN", false)),
            TxParam::Proc => Some(("COMP", true)),
            TxParam::Mon => Some(("MON", true)),
            TxParam::Vox => Some(("VOX", true)),
            TxParam::MicEq => None,
        }
    }
}

fn fmt_n(f: &str, v: i32) -> String {
    if f.contains("{:03}") {
        f.replace("{:03}", &format!("{:03}", v.clamp(0, 999)))
    } else {
        f.replace("{}", &v.clamp(0, 9).to_string())
    }
}

/// Valeur numérique à la fin d'une réponse texte : « MG050 » après « MG » -> 50
fn tail_num(reply: &str, prefix: &str) -> Option<i32> {
    reply.strip_prefix(prefix)?.trim().parse().ok()
}

fn bcd_val(b: &[u8]) -> i32 {
    b.iter().fold(0, |a, x| a * 100 + ((x >> 4) * 10 + (x & 15)) as i32)
}

fn to_bcd(v: u64) -> u8 {
    (((v / 10) % 10) << 4 | (v % 10)) as u8
}

/// Fréquence en Hz -> 5 octets BCD, poids faible en premier (CI-V)
pub fn icom_freq_bytes(hz: u64) -> [u8; 5] {
    let mut out = [0u8; 5];
    let mut f = hz;
    for b in out.iter_mut() {
        *b = to_bcd(f % 100);
        f /= 100;
    }
    out
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Proto {
    Icom,
    Kenwood,
    Elecraft,
    YaesuNew,
    YaesuOld,
}

pub struct Model {
    pub id: &'static str,
    pub name: &'static str,
    pub proto: Proto,
    pub baud: u32,
    pub civ: u8,
}

macro_rules! m {
    ($id:expr, $n:expr, $p:ident, $b:expr, $c:expr) => {
        Model {
            id: $id,
            name: $n,
            proto: Proto::$p,
            baud: $b,
            civ: $c,
        }
    };
}

pub const MODELS: &[Model] = &[
    m!("ic705", "Icom IC-705", Icom, 19200, 0xA4),
    m!("ic7300", "Icom IC-7300", Icom, 19200, 0x94),
    m!("ic7610", "Icom IC-7610", Icom, 19200, 0x98),
    m!("ic9700", "Icom IC-9700", Icom, 19200, 0xA2),
    m!("ic905", "Icom IC-905", Icom, 19200, 0xAC),
    m!("ic7100", "Icom IC-7100", Icom, 19200, 0x88),
    m!("ic7000", "Icom IC-7000", Icom, 19200, 0x70),
    m!("ic7851", "Icom IC-7851", Icom, 19200, 0x8E),
    m!("ic7600", "Icom IC-7600", Icom, 19200, 0x7A),
    m!("ic746", "Icom IC-746 / 746PRO", Icom, 9600, 0x66),
    m!("ic706", "Icom IC-706MkIIG", Icom, 9600, 0x58),
    m!("ic718", "Icom IC-718", Icom, 9600, 0x5E),
    m!(
        "xiegu",
        "Xiegu G90 / X6100 / X5105 (CI-V)",
        Icom,
        19200,
        0x70
    ),
    m!(
        "icom",
        "Autre Icom (adresse CI-V à régler)",
        Icom,
        19200,
        0x94
    ),
    m!("ftdx101", "Yaesu FTDX101D / MP", YaesuNew, 38400, 0),
    m!("ftdx10", "Yaesu FTDX10", YaesuNew, 38400, 0),
    m!("ft710", "Yaesu FT-710", YaesuNew, 38400, 0),
    m!("ft991", "Yaesu FT-991 / 991A", YaesuNew, 38400, 0),
    m!("ft891", "Yaesu FT-891", YaesuNew, 38400, 0),
    m!(
        "ftdx3000",
        "Yaesu FTDX3000 / 1200 / 5000",
        YaesuNew,
        38400,
        0
    ),
    m!("ft950", "Yaesu FT-950 / FT-2000", YaesuNew, 38400, 0),
    m!("ft817", "Yaesu FT-817 / 818", YaesuOld, 9600, 0),
    m!("ft857", "Yaesu FT-857 / 897", YaesuOld, 9600, 0),
    m!("ts890", "Kenwood TS-890S", Kenwood, 115200, 0),
    m!("ts990", "Kenwood TS-990S", Kenwood, 115200, 0),
    m!("ts590", "Kenwood TS-590S / SG", Kenwood, 115200, 0),
    m!("ts480", "Kenwood TS-480", Kenwood, 57600, 0),
    m!("ts2000", "Kenwood TS-2000", Kenwood, 57600, 0),
    m!("k3", "Elecraft K3 / K3S / K4", Elecraft, 38400, 0),
    m!("kx3", "Elecraft KX2 / KX3", Elecraft, 38400, 0),
];

pub fn model(id: &str) -> &'static Model {
    MODELS.iter().find(|m| m.id == id).unwrap_or(&MODELS[1])
}

/// Ports série disponibles : (nom, description). Les ports « Enhanced » (CAT des Yaesu) en premier.
pub fn list_ports() -> Vec<(String, String)> {
    let mut v: Vec<(String, String)> = serialport::available_ports()
        .map(|v| {
            v.into_iter()
                .map(|p| {
                    let desc = match &p.port_type {
                        serialport::SerialPortType::UsbPort(u) => {
                            let mut d = u.product.clone().unwrap_or_default();
                            if d.is_empty() {
                                d = u.manufacturer.clone().unwrap_or_default();
                            }
                            d
                        }
                        serialport::SerialPortType::BluetoothPort => "Bluetooth".into(),
                        _ => String::new(),
                    };
                    (p.port_name, desc)
                })
                .collect()
        })
        .unwrap_or_default();
    v.sort_by_key(|(n, d)| (!d.to_lowercase().contains("enhanced"), n.clone()));
    v
}

/// Lignes RTS/DTR : (rts, dtr). En automatique, les Yaesu récents, Kenwood et Elecraft les veulent actives
/// (le menu CAT RTS du poste attend RTS) ; Icom et FT-817/857 les gardent inactives (risque d'émission
/// sur certaines interfaces).
pub fn lines(proto: Proto, auto: bool, rts: bool, dtr: bool) -> (bool, bool) {
    if !auto {
        return (rts, dtr);
    }
    match proto {
        Proto::YaesuNew | Proto::Kenwood | Proto::Elecraft => (true, true),
        Proto::Icom | Proto::YaesuOld => (false, false),
    }
}

// ------------------------------------------------------------------ conversions

fn bcd(b: u8) -> u32 {
    ((b >> 4) * 10 + (b & 0x0F)) as u32
}

/// Fréquence Icom : 5 octets BCD, poids faible en premier, en Hz
pub fn icom_freq(d: &[u8]) -> f64 {
    let mut f = 0u64;
    for (i, b) in d.iter().take(5).enumerate() {
        f += bcd(*b) as u64 * 100u64.pow(i as u32);
    }
    f as f64
}

/// Valeur de mesure Icom : 2 octets BCD "0120" -> 120
pub fn icom_level(d: &[u8]) -> Option<u32> {
    (d.len() >= 2).then(|| bcd(d[0]) * 100 + bcd(d[1]))
}

/// S-mètre sur échelle 0..=255 (S9 = s9) vers dB/S9
pub fn smeter_db(v: f32, s9: f32, max: f32) -> f32 {
    if v <= s9 {
        -54.0 + v * 54.0 / s9
    } else {
        (v - s9) * 60.0 / (max - s9)
    }
}

/// ROS sur échelle Icom 0..=255 : 0 = 1.0, 48 = 1.5, 80 = 2.0, 120 = 3.0
pub fn icom_swr(v: f32) -> f32 {
    let pts = [
        (0.0, 1.0),
        (48.0, 1.5),
        (80.0, 2.0),
        (120.0, 3.0),
        (255.0, 6.0),
    ];
    for w in pts.windows(2) {
        let ((x0, y0), (x1, y1)) = (w[0], w[1]);
        if v <= x1 {
            return y0 + (v - x0) * (y1 - y0) / (x1 - x0);
        }
    }
    6.0
}

fn icom_mode(m: u8, data: bool) -> String {
    let base = match m {
        0x00 => "LSB",
        0x01 => "USB",
        0x02 => "AM",
        0x03 => "CW",
        0x04 => "RTTY",
        0x05 => "FM",
        0x06 => "WFM",
        0x07 => "CWR",
        0x08 => "RTTYR",
        0x17 => "DV",
        _ => "USB",
    };
    if data && matches!(base, "USB" | "LSB" | "FM" | "AM") {
        format!("PKT{base}")
    } else {
        base.into()
    }
}

fn kenwood_mode(c: char) -> &'static str {
    match c {
        '1' => "LSB",
        '2' => "USB",
        '3' => "CW",
        '4' => "FM",
        '5' => "AM",
        '6' => "RTTY",
        '7' => "CWR",
        '9' => "RTTYR",
        _ => "USB",
    }
}

fn yaesu_mode(c: char) -> &'static str {
    match c {
        '1' => "LSB",
        '2' => "USB",
        '3' => "CW",
        '4' | 'B' => "FM",
        '5' | 'D' => "AM",
        '6' => "RTTY",
        '7' => "CWR",
        '8' => "PKTLSB",
        '9' => "RTTYR",
        'A' => "PKTFM",
        'C' => "PKTUSB",
        'E' => "C4FM",
        _ => "USB",
    }
}

/// "PKTUSB" -> ("USB", true)
fn split_mode(m: &str) -> (&str, bool) {
    match m.strip_prefix("PKT") {
        Some(b) => (b, true),
        None => (m, false),
    }
}

fn digits(s: &str) -> Option<f64> {
    let d: String = s.chars().filter(|c| c.is_ascii_digit()).collect();
    d.parse().ok()
}

// ------------------------------------------------------------------ pilotes série

struct Serial {
    port: Box<dyn serialport::SerialPort>,
    proto: Proto,
    civ: u8,
    /// FT-710 : les messages du keyer se jouent par KY1 à KY5 (les autres Yaesu : KY6 à KYA)
    ft710: bool,
    /// le poste sait faire du C4FM (FT-991 / 991A)
    c4fm: bool,
}

impl Serial {
    fn open(sh: &Shared) -> Result<Serial, String> {
        let cfg = sh.settings();
        let mut s = Self::open_with(
            &cfg.cat_port,
            cfg.cat_baud,
            model(&cfg.cat_model).proto,
            cfg.cat_civ,
            cat_lines(&cfg),
        )?;
        s.ft710 = cfg.cat_model == "ft710";
        s.c4fm = cfg.cat_model == "ft991";
        Ok(s)
    }

    fn open_with(
        port_name: &str,
        baud: u32,
        proto: Proto,
        civ: u8,
        (rts, dtr): (bool, bool),
    ) -> Result<Serial, String> {
        let mut port = serialport::new(port_name.trim(), baud)
            .timeout(Duration::from_millis(300))
            .data_bits(serialport::DataBits::Eight)
            .stop_bits(if proto == Proto::YaesuOld {
                serialport::StopBits::Two
            } else {
                serialport::StopBits::One
            })
            .parity(serialport::Parity::None)
            .flow_control(serialport::FlowControl::None)
            .open()
            .map_err(|e| e.to_string())?;
        let _ = port.write_request_to_send(rts);
        let _ = port.write_data_terminal_ready(dtr);
        let _ = port.clear(serialport::ClearBuffer::All);
        let mut s = Serial { port, proto, civ, ft710: false, c4fm: false };
        if matches!(proto, Proto::YaesuNew | Proto::Kenwood | Proto::Elecraft) {
            // réveille la liaison et coupe l'auto-information (messages non demandés)
            let _ = s.port.write_all(b";");
            std::thread::sleep(Duration::from_millis(100));
            let _ = s.port.write_all(b"AI0;");
            std::thread::sleep(Duration::from_millis(50));
        }
        Ok(s)
    }

    /// Allume le poste (sans effet s'il est déjà allumé)
    fn power(&mut self, on: bool, baud: u32) -> std::io::Result<()> {
        match self.proto {
            Proto::YaesuNew | Proto::Kenwood | Proto::Elecraft => {
                let cmd: &[u8] = if on { b"PS1;" } else { b"PS0;" };
                // poste éteint : le premier envoi réveille le processeur CAT, le second (≈1 s après) allume
                self.port.write_all(cmd)?;
                if on {
                    std::thread::sleep(Duration::from_millis(1100));
                    self.port.write_all(cmd)?;
                }
            }
            Proto::Icom => {
                if on {
                    // préambule de FE (assez long pour réveiller le poste selon la vitesse)
                    let n = match baud {
                        b if b >= 115200 => 150,
                        b if b >= 57600 => 75,
                        b if b >= 38400 => 50,
                        b if b >= 19200 => 25,
                        b if b >= 9600 => 13,
                        _ => 7,
                    };
                    let mut f = vec![0xFE; n];
                    f.extend_from_slice(&[0xFE, 0xFE, self.civ, 0xE0, 0x18, 0x01, 0xFD]);
                    self.port.write_all(&f)?;
                } else {
                    self.port
                        .write_all(&[0xFE, 0xFE, self.civ, 0xE0, 0x18, 0x00, 0xFD])?;
                }
            }
            Proto::YaesuOld => {
                if on {
                    self.port.write_all(&[0, 0, 0, 0, 0])?;
                    std::thread::sleep(Duration::from_millis(100));
                    self.port.write_all(&[0, 0, 0, 0, 0x0F])?;
                } else {
                    self.port.write_all(&[0, 0, 0, 0, 0x8F])?;
                }
            }
        }
        self.port.flush()
    }

    /// Lit seulement la fréquence (sert à vérifier que le poste répond)
    fn freq_only(&mut self) -> std::io::Result<f64> {
        Ok(match self.proto {
            Proto::Icom => icom_freq(&self.civ(&[0x03])?) / 1e6,
            Proto::YaesuOld => {
                let d = self.bin(0x03, 5)?;
                (bcd(d[0]) as u64 * 1_000_000
                    + bcd(d[1]) as u64 * 10_000
                    + bcd(d[2]) as u64 * 100
                    + bcd(d[3]) as u64) as f64
                    * 10.0
                    / 1e6
            }
            _ => digits(&self.ask("FA;")?.get(2..).unwrap_or("")).unwrap_or(0.0) / 1e6,
        })
    }

    // ---- Icom CI-V
    fn civ(&mut self, cmd: &[u8]) -> std::io::Result<Vec<u8>> {
        let mut frame = vec![0xFE, 0xFE, self.civ, 0xE0];
        frame.extend_from_slice(cmd);
        frame.push(0xFD);
        let _ = self.port.clear(serialport::ClearBuffer::Input);
        self.port.write_all(&frame)?;
        let deadline = Instant::now() + Duration::from_millis(400);
        let mut buf = vec![];
        let mut b = [0u8; 1];
        while Instant::now() < deadline {
            match self.port.read(&mut b) {
                Ok(1) => {
                    buf.push(b[0]);
                    if b[0] == 0xFD {
                        // trame complète : FE FE dest src cmd ... FD
                        let start = buf.windows(2).position(|w| w == [0xFE, 0xFE]);
                        if let Some(s) = start {
                            let f = &buf[s..];
                            if f.len() >= 6 && f[3] == self.civ && (f[2] == 0xE0 || f[2] == 0x00) {
                                if f[4] == 0xFA {
                                    return Err(std::io::Error::other("NG"));
                                }
                                // FB : ordre accepté (une lecture ne répond jamais FB)
                                if f[4] == 0xFB {
                                    return Ok(vec![]);
                                }
                                if f[4] == cmd[0] {
                                    let skip = 5 + if cmd.len() > 1
                                        && matches!(cmd[0], 0x15 | 0x1A | 0x1C)
                                    {
                                        cmd.len() - 1
                                    } else {
                                        0
                                    };
                                    return Ok(f[skip.min(f.len() - 1)..f.len() - 1].to_vec());
                                }
                            }
                        }
                        buf.clear(); // écho de notre propre trame ou autre trame : on ignore
                    }
                }
                Ok(_) => {}
                Err(e) if e.kind() == std::io::ErrorKind::TimedOut => break,
                Err(e) => return Err(e),
            }
        }
        Err(std::io::Error::new(
            std::io::ErrorKind::TimedOut,
            "pas de réponse du poste",
        ))
    }

    // ---- Kenwood / Yaesu texte
    fn ask(&mut self, cmd: &str) -> std::io::Result<String> {
        let _ = self.port.clear(serialport::ClearBuffer::Input);
        self.port.write_all(cmd.as_bytes())?;
        let prefix = &cmd[..2];
        let deadline = Instant::now() + Duration::from_millis(400);
        let mut s = String::new();
        let mut b = [0u8; 1];
        while Instant::now() < deadline {
            match self.port.read(&mut b) {
                Ok(1) => {
                    if b[0] == b';' {
                        if s.starts_with(prefix) {
                            return Ok(s);
                        }
                        if s == "?" || s == "E" || s == "O" {
                            return Err(std::io::Error::other("commande refusée"));
                        }
                        s.clear();
                    } else {
                        s.push(b[0] as char);
                    }
                }
                Ok(_) => {}
                Err(e) if e.kind() == std::io::ErrorKind::TimedOut => break,
                Err(e) => return Err(e),
            }
        }
        Err(std::io::Error::new(
            std::io::ErrorKind::TimedOut,
            "pas de réponse du poste",
        ))
    }

    // ---- Yaesu binaire 5 octets
    fn bin(&mut self, cmd: u8, n: usize) -> std::io::Result<Vec<u8>> {
        let _ = self.port.clear(serialport::ClearBuffer::Input);
        self.port.write_all(&[0, 0, 0, 0, cmd])?;
        let mut out = vec![0u8; n];
        self.port.read_exact(&mut out)?;
        Ok(out)
    }

    fn send(&mut self, cmd: &str) -> std::io::Result<()> {
        self.port.write_all(cmd.as_bytes())?;
        self.port.flush()?;
        std::thread::sleep(Duration::from_millis(30));
        Ok(())
    }

    /// Lecture des réglages d'émission ; ceux que le poste refuse sont absents
    fn tx_get(&mut self) -> std::collections::BTreeMap<TxParam, i32> {
        let mut m = std::collections::BTreeMap::new();
        for p in TxParam::ALL {
            let q = match self.proto {
                Proto::YaesuNew => Some(p.yaesu().0),
                Proto::Kenwood | Proto::Elecraft => p.kenwood(self.proto == Proto::Elecraft).map(|x| x.0),
                _ => None,
            };
            let v = if let Some(q) = q {
                self.ask(q).ok().and_then(|r| tail_num(&r, &q[..q.len() - 1]))
            } else if let (Proto::Icom, Some((c, sub))) = (self.proto, p.icom()) {
                match self.civ(&[c, sub]) {
                    Ok(d) if d.len() >= 2 && d[0] == sub => {
                        let raw = bcd_val(&d[1..]);
                        Some(if c == 0x14 { (raw * 100 + 127) / 255 } else { raw })
                    }
                    _ => None,
                }
            } else {
                None
            };
            if let Some(v) = v {
                m.insert(p, v);
            }
        }
        m
    }

    /// Lecture des commandes de façade ; celles que le poste refuse sont absentes
    fn ctl_get(&mut self) -> std::collections::BTreeMap<Ctl, i32> {
        let mut m = std::collections::BTreeMap::new();
        for c in Ctl::ALL {
            let v = match self.proto {
                Proto::YaesuNew => c.yaesu().and_then(|sp| {
                    let r = self.ask(sp.read?).ok()?;
                    let v = crate::rigctl::yparse(&r, sp.prefix, sp.digits)?;
                    // AGC : 4, 5, 6 = auto (rapide, moyen, lent)
                    Some(if c == Ctl::Agc { v.min(4) } else if c == Ctl::Tuner { (v != 0) as i32 } else { v })
                }),
                Proto::Icom => match c.icom() {
                    Some(ISpec::Level(sub)) => match self.civ(&[0x14, sub]) {
                        Ok(d) if d.len() >= 3 && d[0] == sub => Some(bcd_val(&d[1..3])),
                        _ => None,
                    },
                    Some(ISpec::Func(sub)) => match self.civ(&[0x16, sub]) {
                        Ok(d) if d.len() >= 2 && d[0] == sub => Some(bcd_val(&d[1..2])),
                        _ => None,
                    },
                    Some(ISpec::Att) => match self.civ(&[0x11]) {
                        Ok(d) if !d.is_empty() => Some((d[0] != 0) as i32),
                        _ => None,
                    },
                    Some(ISpec::Tuner) => match self.civ(&[0x1C, 0x01]) {
                        Ok(d) if !d.is_empty() => Some((d[0] != 0) as i32),
                        _ => None,
                    },
                    _ => None,
                },
                _ => None,
            };
            if let Some(v) = v {
                m.insert(c, v);
            }
        }
        m
    }

    fn ctl_set(&mut self, c: Ctl, v: i32) -> std::io::Result<()> {
        match self.proto {
            Proto::YaesuNew => match c.yaesu() {
                Some(sp) if sp.digits == 0 => self.send(sp.prefix),
                Some(sp) => self.send(&format!("{}{};", sp.prefix, crate::rigctl::yfmt(v, sp.digits, sp.signed))),
                None => Ok(()),
            },
            Proto::Icom => match c.icom() {
                Some(ISpec::Level(sub)) => {
                    let raw = v.clamp(0, 255) as u64;
                    self.civ(&[0x14, sub, to_bcd(raw / 100), to_bcd(raw)]).map(|_| ())
                }
                Some(ISpec::Func(sub)) => self.civ(&[0x16, sub, to_bcd(v.clamp(0, 99) as u64)]).map(|_| ()),
                Some(ISpec::Att) => self.civ(&[0x11, if v != 0 { 0x20 } else { 0x00 }]).map(|_| ()),
                Some(ISpec::Tuner) => self.civ(&[0x1C, 0x01, v.clamp(0, 2) as u8]).map(|_| ()),
                Some(ISpec::Fixed(b)) => self.civ(b).map(|_| ()),
                None => Ok(()),
            },
            _ => Ok(()),
        }
    }

    /// Lecture des menus EX (Yaesu récents) : (numéro, valeur brute)
    fn menu_read(&mut self, from: u16, to: u16, progress: &dyn Fn(String)) -> Result<Vec<(u16, String)>, String> {
        if self.proto != Proto::YaesuNew {
            return Err("menus du poste : Yaesu récents seulement".into());
        }
        let mut out = vec![];
        let mut fails = 0;
        for n in from..=to {
            if n % 10 == 0 {
                progress(format!("Lecture des menus… {n}/{to}"));
            }
            let p = format!("EX{n:03}");
            match self.ask(&format!("{p};")) {
                Ok(r) => {
                    if let Some(v) = r.strip_prefix(&p) {
                        out.push((n, v.to_string()));
                    }
                    fails = 0;
                }
                Err(e) => {
                    fails += 1;
                    if fails >= 5 && out.is_empty() {
                        return Err(format!("le poste ne répond pas aux menus EX : {e}"));
                    }
                }
            }
        }
        Ok(out)
    }

    fn menu_set(&mut self, n: u16, raw: &str) -> Result<String, String> {
        if self.proto != Proto::YaesuNew {
            return Err("menus du poste : Yaesu récents seulement".into());
        }
        let p = format!("EX{n:03}");
        self.send(&format!("{p}{raw};")).map_err(|e| e.to_string())?;
        std::thread::sleep(Duration::from_millis(60));
        let r = self.ask(&format!("{p};")).map_err(|e| e.to_string())?;
        Ok(r.strip_prefix(&p).unwrap_or("").to_string())
    }

    /// Tension d'alimentation du poste (V), si le poste la donne par le CAT
    fn volts(&mut self, model: &str) -> Option<f32> {
        match self.proto {
            Proto::Icom => match self.civ(&[0x15, 0x15]) {
                // civ() retire la sous-commande 15 : il reste les 2 octets BCD
                Ok(d) if d.len() >= 2 => Some(vd_cal(bcd_val(&d[..2]), vd_table(model))),
                _ => None,
            },
            Proto::YaesuNew if YAESU_VD.contains(&model) => {
                let r = self.ask("RM8;").ok()?;
                let digits: String = r.trim_start_matches("RM8").chars().take_while(|c| c.is_ascii_digit()).take(3).collect();
                digits.parse::<i32>().ok().map(|raw| vd_cal(raw, YAESU_VD_CAL))
            }
            _ => None,
        }
    }

    /// Lit les mémoires du poste ; progress reçoit l'avancement
    fn mem_read(
        &mut self,
        model: &str,
        group: u32,
        progress: &dyn Fn(String),
    ) -> Result<Vec<crate::mem::Mem>, String> {
        let (lo, hi) = crate::mem::channel_range(model);
        let mut out = vec![];
        match self.proto {
            Proto::YaesuNew => {
                for ch in lo..=hi {
                    if ch % 10 == 0 {
                        progress(format!("Lecture des mémoires… {ch}/{hi}"));
                    }
                    if let Ok(r) = self.ask(&format!("MT{ch:03};")) {
                        if let Some(mut m) = crate::mem::yaesu_parse(r.get(2..).unwrap_or("")) {
                            // certains postes ne renvoient pas le bon numéro : on garde celui demandé
                            m.ch = ch;
                            out.push(m);
                        }
                    }
                }
            }
            Proto::Icom => {
                if model == "ic705" || model == "ic905" {
                    // choix du groupe de mémoires : 08 A0 + groupe
                    let g = crate::mem::icom_payload(model, group, 0);
                    let _ = self.civ(&[0x08, 0xA0, g[0], g[1]]);
                }
                let mut misses = 0;
                for ch in lo..=hi {
                    if ch % 10 == 0 {
                        progress(format!("Lecture des mémoires… {ch}/{hi}"));
                    }
                    let mut cmd = vec![0x1A, 0x00];
                    cmd.extend(crate::mem::icom_payload(model, group, ch));
                    match self.civ(&cmd) {
                        Ok(body) => {
                            misses = 0;
                            if let Some(m) = crate::mem::icom_parse(ch, &body) {
                                out.push(m);
                            }
                        }
                        Err(_) => {
                            misses += 1;
                            if misses >= 5 && out.is_empty() {
                                return Err(
                                    "le poste ne répond pas à la lecture des mémoires (1A 00)"
                                        .into(),
                                );
                            }
                        }
                    }
                }
            }
            _ => return Err("lecture des mémoires non prise en charge pour ce poste".into()),
        }
        Ok(out)
    }

    /// Écrit des canaux puis les relit pour vérifier : [(canal, réussi)]
    fn mem_write(
        &mut self,
        model: &str,
        group: u32,
        mems: &[crate::mem::Mem],
        template: &str,
        progress: &dyn Fn(String),
    ) -> Result<Vec<(u32, bool)>, String> {
        let mut out = vec![];
        for (i, m) in mems.iter().enumerate() {
            progress(format!("Écriture des mémoires… {}/{}", i + 1, mems.len()));
            let ok = match self.proto {
                Proto::YaesuNew => {
                    let body = crate::mem::yaesu_build(m);
                    self.send(&format!("MT{body};")).is_ok() && {
                        std::thread::sleep(Duration::from_millis(150));
                        self.ask(&format!("MT{:03};", m.ch))
                            .ok()
                            .and_then(|r| crate::mem::yaesu_parse(r.get(2..).unwrap_or("")))
                            .map(|b| {
                                b.hz == m.hz && b.name == crate::mem::clean_tag(&m.name, 12).trim()
                            })
                            .unwrap_or(false)
                    }
                }
                Proto::Icom => {
                    let body = crate::mem::icom_build(m, template)?;
                    let mut cmd = vec![0x1A, 0x00];
                    cmd.extend(crate::mem::icom_payload(model, group, m.ch));
                    let mut w = cmd.clone();
                    w.extend_from_slice(&body);
                    self.civ(&w).is_ok()
                        && self
                            .civ(&cmd)
                            .ok()
                            .and_then(|b| crate::mem::icom_parse(m.ch, &b))
                            .map(|b| b.hz == m.hz)
                            .unwrap_or(false)
                }
                _ => return Err("écriture des mémoires non prise en charge pour ce poste".into()),
            };
            out.push((m.ch, ok));
        }
        Ok(out)
    }

    /// Exécute un ordre de l'interface
    fn exec(&mut self, c: &RigCmd) -> std::io::Result<()> {
        match (self.proto, c) {
            (Proto::Icom, RigCmd::Freq(f)) => {
                let mut cmd = vec![0x05];
                cmd.extend_from_slice(&icom_freq_bytes((f * 1e6).round() as u64));
                self.civ(&cmd).map(|_| ())
            }
            (Proto::Icom, RigCmd::Mode(m)) => {
                let (base, data) = split_mode(m);
                let code = match base {
                    "LSB" => 0x00,
                    "USB" => 0x01,
                    "AM" => 0x02,
                    "CW" => 0x03,
                    "RTTY" => 0x04,
                    "FM" | "C4FM" => 0x05,
                    "CWR" => 0x07,
                    "RTTYR" => 0x08,
                    _ => 0x01,
                };
                self.civ(&[0x06, code, 0x01])?;
                // mode données (USB-D…) : 1A 06 <0|1> <filtre>
                let _ = self.civ(&[0x1A, 0x06, data as u8, if data { 0x01 } else { 0x00 }]);
                Ok(())
            }
            (Proto::Kenwood | Proto::Elecraft, RigCmd::Freq(f)) => {
                self.send(&format!("FA{:011};", (f * 1e6).round() as u64))
            }
            (Proto::Kenwood | Proto::Elecraft, RigCmd::Mode(m)) => {
                let (base, data) = split_mode(m);
                let code = match base {
                    "LSB" => '1',
                    "USB" => '2',
                    "CW" => '3',
                    "FM" | "C4FM" => '4',
                    "AM" => '5',
                    "RTTY" => '6',
                    "CWR" => '7',
                    "RTTYR" => '9',
                    _ => '2',
                };
                if self.proto == Proto::Kenwood {
                    self.send(&format!("MD{code};"))?;
                    self.send(if data { "DA1;" } else { "DA0;" })
                } else if data {
                    // Elecraft : MD6 = DATA, DT0 = DATA A
                    self.send("MD6;")?;
                    self.send("DT0;")
                } else {
                    self.send(&format!("MD{code};"))
                }
            }
            (Proto::YaesuNew, RigCmd::Freq(f)) => {
                self.send(&format!("FA{:09};", (f * 1e6).round() as u64))
            }
            (Proto::YaesuNew, RigCmd::Mode(m)) => {
                let code = match m.as_str() {
                    "LSB" => '1',
                    "USB" => '2',
                    "CW" => '3',
                    "FM" => '4',
                    "AM" => '5',
                    "RTTY" => '6',
                    "CWR" => '7',
                    "PKTLSB" => '8',
                    "RTTYR" => '9',
                    "PKTFM" => 'A',
                    "PKTUSB" => 'C',
                    // C4FM (System Fusion) : FT-991A, FTM… ; les autres Yaesu HF passent en FM
                    "C4FM" if self.c4fm => 'E',
                    "C4FM" => '4',
                    _ => '2',
                };
                self.send(&format!("MD0{code};"))
            }
            (Proto::Icom, RigCmd::Ptt(on)) => self.civ(&[0x1C, 0x00, *on as u8]).map(|_| ()),
            (Proto::Kenwood | Proto::Elecraft, RigCmd::Ptt(on)) => self.send(if *on { "TX;" } else { "RX;" }),
            (Proto::YaesuNew, RigCmd::Ptt(on)) => self.send(if *on { "TX1;" } else { "TX0;" }),
            (Proto::YaesuOld, RigCmd::Ptt(on)) => {
                let _ = self.port.clear(serialport::ClearBuffer::Input);
                self.port.write_all(&[0, 0, 0, 0, if *on { 0x08 } else { 0x88 }])?;
                let mut ack = [0u8; 1];
                let _ = self.port.read_exact(&mut ack);
                Ok(())
            }
            (Proto::Icom, RigCmd::Cw(t)) => {
                let t = crate::cw::for_cat(t, CwDialect::Icom);
                for (i, chunk) in t.as_bytes().chunks(30).enumerate() {
                    if i > 0 {
                        // laisse le keyer du poste vider son tampon (le FB arrive tout de suite)
                        std::thread::sleep(Duration::from_millis(400));
                    }
                    let mut cmd = vec![0x17];
                    cmd.extend_from_slice(chunk);
                    self.civ(&cmd)?;
                }
                Ok(())
            }
            (Proto::Icom, RigCmd::CwStop) => self.civ(&[0x17, 0xFF]).map(|_| ()),
            (Proto::Kenwood | Proto::Elecraft, RigCmd::Cw(t)) => {
                let d = if self.proto == Proto::Elecraft {
                    CwDialect::Elecraft
                } else {
                    CwDialect::Kenwood
                };
                let t = crate::cw::for_cat(t, d);
                let chars: Vec<char> = t.chars().collect();
                for chunk in chars.chunks(24) {
                    let s: String = chunk.iter().collect();
                    if self.proto == Proto::Kenwood {
                        self.send(&format!("KY {s:<24};"))?;
                    } else {
                        self.send(&format!("KY {s};"))?;
                    }
                }
                Ok(())
            }
            (Proto::Kenwood | Proto::Elecraft, RigCmd::CwStop) => self.send("RX;"),
            (Proto::YaesuNew, RigCmd::Cw(t)) => {
                // texte dans la mémoire 5 du keyer (KM5…;), puis lecture : KYA sur FT-991, FT-891, FTdx… (les
                // mémoires texte 1-5 se jouent par KY6 à KYA, comme dans Hamlib), KY5 sur FT-710
                let t = crate::cw::for_cat(t, CwDialect::Yaesu);
                self.send(&format!("KM5{t};"))?;
                std::thread::sleep(Duration::from_millis(80));
                self.send(if self.ft710 { "KY5;" } else { "KYA;" })
            }
            (Proto::YaesuNew, RigCmd::BreakIn(on)) => self.send(if *on { "BI1;" } else { "BI0;" }),
            (Proto::Icom, RigCmd::BreakIn(on)) => self.civ(&[0x16, 0x47, if *on { 0x01 } else { 0x00 }]).map(|_| ()),
            (Proto::YaesuNew, RigCmd::VoiceMem(n)) => self.send(&format!("PB0{};", n.min(&5))),
            (Proto::Icom, RigCmd::VoiceMem(n)) => self.civ(&[0x28, 0x00, *n.min(&8)]).map(|_| ()),
            (Proto::YaesuNew, RigCmd::MemSelect { ch, .. }) => self.send(&format!("MC{ch:03};")),
            (Proto::Icom, RigCmd::MemSelect { model, group, ch }) => {
                if model == "ic705" || model == "ic905" {
                    let g = crate::mem::icom_payload(model, *group, 0);
                    let _ = self.civ(&[0x08, 0xA0, g[0], g[1]]);
                }
                // 08 : passage en mode mémoire, puis 08 + canal (BCD sur 2 octets)
                let _ = self.civ(&[0x08]);
                let c = crate::mem::icom_payload("", 0, *ch);
                self.civ(&[0x08, c[0], c[1]]).map(|_| ())
            }
            (Proto::YaesuNew, RigCmd::CwMem(n)) => {
                let n = *n.clamp(&1, &5);
                let k = if self.ft710 { (b'0' + n) as char } else { ['6', '7', '8', '9', 'A'][n as usize - 1] };
                self.send(&format!("KY{k};"))
            }
            (Proto::YaesuNew, RigCmd::CwStop) => self.send("TX0;"),
            // --- réglages d'émission ---
            (Proto::YaesuNew, RigCmd::TxSet(p, v)) => {
                let v = if *p == TxParam::Power { (*v).clamp(5, 100) } else { *v };
                self.send(&fmt_n(p.yaesu().1, v))
            }
            (Proto::Kenwood | Proto::Elecraft, RigCmd::TxSet(p, v)) => match p.kenwood(self.proto == Proto::Elecraft) {
                Some((_, f)) => self.send(&fmt_n(f, *v)),
                None => Ok(()),
            },
            (Proto::Icom, RigCmd::TxSet(p, v)) => match p.icom() {
                Some((0x14, sub)) => {
                    let raw = ((*v).clamp(0, 100) as u64 * 255 + 50) / 100;
                    self.civ(&[0x14, sub, to_bcd(raw / 100), to_bcd(raw)]).map(|_| ())
                }
                Some((c, sub)) => self.civ(&[c, sub, (*v != 0) as u8]).map(|_| ()),
                None => Ok(()),
            },
            (_, RigCmd::TxSet(..) | RigCmd::TxGet) => Ok(()),
            (_, RigCmd::CtlSet(c, v)) => self.ctl_set(*c, *v),
            (_, RigCmd::CtlGet | RigCmd::MenuRead { .. } | RigCmd::MenuSet(..)) => Ok(()),
            // --- satellites : split, VFO B, tonalité ---
            (Proto::Icom, RigCmd::Split(on)) => self.civ(&[0x0F, *on as u8]).map(|_| ()),
            (Proto::Icom, RigCmd::TxFreq(f)) => {
                // 25 01 : fréquence du VFO non sélectionné (IC-7300, IC-705, IC-9700…)
                let mut cmd = vec![0x25, 0x01];
                cmd.extend_from_slice(&icom_freq_bytes((f * 1e6).round() as u64));
                self.civ(&cmd).map(|_| ())
            }
            (Proto::Icom, RigCmd::TxMode(m)) => {
                let (base, data) = split_mode(m);
                let code = match base {
                    "LSB" => 0x00,
                    "USB" => 0x01,
                    "AM" => 0x02,
                    "CW" => 0x03,
                    "FM" => 0x05,
                    _ => 0x01,
                };
                self.civ(&[0x26, 0x01, code, data as u8, 0x01]).map(|_| ())
            }
            (Proto::Icom, RigCmd::Tone(t)) => match t {
                Some(t) => {
                    let v = (t * 10.0).round() as u64; // 67,0 Hz -> 00 06 70
                    self.civ(&[0x1B, 0x00, to_bcd(v / 10_000), to_bcd(v / 100), to_bcd(v)])?;
                    self.civ(&[0x16, 0x42, 0x01]).map(|_| ())
                }
                None => self.civ(&[0x16, 0x42, 0x00]).map(|_| ()),
            },
            // FT-991A, FTDX10, FTDX101, FT-950… : FT3 = émission sur VFO B, FT2 = sur VFO A (comme Hamlib)
            (Proto::YaesuNew, RigCmd::Split(on)) => self.send(if *on { "FT3;" } else { "FT2;" }),
            (Proto::YaesuNew, RigCmd::TxFreq(f)) => self.send(&format!("FB{:09};", (f * 1e6).round() as u64)),
            (Proto::YaesuNew, RigCmd::Tone(t)) => match t {
                Some(t) => {
                    self.send(&format!("CN00{:03};", crate::sat::ctcss_index(*t)))?;
                    self.send("CT02;")
                }
                None => self.send("CT00;"),
            },
            (Proto::Kenwood | Proto::Elecraft, RigCmd::Split(on)) => {
                if *on {
                    self.send("FR0;")?;
                    self.send("FT1;")
                } else {
                    self.send("FT0;")
                }
            }
            (Proto::Kenwood | Proto::Elecraft, RigCmd::TxFreq(f)) => self.send(&format!("FB{:011};", (f * 1e6).round() as u64)),
            (Proto::YaesuOld, RigCmd::Split(on)) => {
                let _ = self.port.clear(serialport::ClearBuffer::Input);
                self.port.write_all(&[0, 0, 0, 0, if *on { 0x02 } else { 0x82 }])?;
                let mut ack = [0u8; 1];
                let _ = self.port.read_exact(&mut ack);
                Ok(())
            }
            (_, RigCmd::TxFreq(_) | RigCmd::TxMode(_) | RigCmd::Tone(_)) => Ok(()),
            (
                _,
                RigCmd::Cw(_)
                | RigCmd::CwStop
                | RigCmd::CwMem(_)
                | RigCmd::BreakIn(_)
                | RigCmd::MemRead { .. }
                | RigCmd::MemSelect { .. }
                | RigCmd::VoiceMem(_)
                | RigCmd::MemWrite { .. },
            ) => Ok(()),
            (Proto::YaesuOld, RigCmd::Freq(f)) => {
                let v = (f * 1e5).round() as u64; // pas de 10 Hz
                let b = [
                    to_bcd(v / 1_000_000),
                    to_bcd(v / 10_000),
                    to_bcd(v / 100),
                    to_bcd(v),
                    0x01,
                ];
                let _ = self.port.clear(serialport::ClearBuffer::Input);
                self.port.write_all(&b)?;
                let mut ack = [0u8; 1];
                let _ = self.port.read_exact(&mut ack);
                Ok(())
            }
            (Proto::YaesuOld, RigCmd::Mode(m)) => {
                let code = match m.as_str() {
                    "LSB" => 0x00,
                    "USB" => 0x01,
                    "CW" => 0x02,
                    "CWR" => 0x03,
                    "AM" => 0x04,
                    "FM" | "C4FM" => 0x08,
                    "PKTUSB" | "PKTLSB" | "RTTY" => 0x0A,
                    "PKTFM" => 0x0C,
                    _ => 0x01,
                };
                let _ = self.port.clear(serialport::ClearBuffer::Input);
                self.port.write_all(&[code, 0, 0, 0, 0x07])?;
                let mut ack = [0u8; 1];
                let _ = self.port.read_exact(&mut ack);
                Ok(())
            }
        }
    }

    fn poll(&mut self, prev: &RigState, tick: u64) -> std::io::Result<RigState> {
        let mut st = prev.clone();
        match self.proto {
            Proto::Icom => {
                st.freq = icom_freq(&self.civ(&[0x03])?) / 1e6;
                if tick % 4 == 0 {
                    let m = self.civ(&[0x04])?;
                    let data = self
                        .civ(&[0x1A, 0x06])
                        .map(|d| d.first().copied().unwrap_or(0) != 0)
                        .unwrap_or(false);
                    st.mode = icom_mode(m.first().copied().unwrap_or(1), data);
                }
                if tick % 8 == 4 {
                    // 25 01 : fréquence du VFO non sélectionné (IC-7300, IC-705, IC-9700…)
                    st.vfo_b = self.civ(&[0x25, 0x01]).ok().filter(|d| d.len() >= 5).map(|d| icom_freq(&d[d.len() - 5..]) / 1e6).filter(|f| *f > 0.0);
                }
                st.tx = self
                    .civ(&[0x1C, 0x00])
                    .map(|d| d.first().copied().unwrap_or(0) == 1)
                    .unwrap_or(false);
                st.smeter = self
                    .civ(&[0x15, 0x02])
                    .ok()
                    .and_then(|d| icom_level(&d))
                    .map(|v| smeter_db(v as f32, 120.0, 241.0));
                st.swr = if st.tx {
                    self.civ(&[0x15, 0x12])
                        .ok()
                        .and_then(|d| icom_level(&d))
                        .map(|v| icom_swr(v as f32))
                } else {
                    Some(1.0)
                };
                if st.tx {
                    st.po = self.civ(&[0x15, 0x11]).ok().and_then(|d| icom_level(&d)).map(|v| cal(v as f32, ICOM_PO_W));
                    st.id = self.civ(&[0x15, 0x16]).ok().and_then(|d| icom_level(&d)).map(|v| cal(v as f32, ICOM_ID_A));
                } else {
                    st.po = None;
                    st.id = None;
                }
            }
            Proto::Kenwood | Proto::Elecraft => {
                st.freq = digits(&self.ask("FA;")?.get(2..).unwrap_or("")).unwrap_or(0.0) / 1e6;
                if tick % 4 == 0 {
                    let md = self.ask("MD;")?;
                    let mut mode = kenwood_mode(md.chars().nth(2).unwrap_or('2')).to_string();
                    let data = if self.proto == Proto::Kenwood {
                        self.ask("DA;").map(|s| s.ends_with('1')).unwrap_or(false)
                    } else {
                        self.ask("DT;").map(|s| !s.ends_with('0')).unwrap_or(false)
                    };
                    if data && (mode == "USB" || mode == "LSB") {
                        mode = format!("PKT{mode}");
                    }
                    st.mode = mode;
                }
                if tick % 8 == 4 {
                    st.vfo_b = self.ask("FB;").ok().and_then(|r| digits(r.get(2..).unwrap_or(""))).map(|f| f / 1e6).filter(|f| *f > 0.0);
                }
                st.tx = self
                    .ask("IF;")
                    .map(|s| s.chars().nth(28) == Some('1'))
                    .unwrap_or(false);
                let (cmd, max) = if self.proto == Proto::Kenwood {
                    ("SM0;", 30.0)
                } else {
                    ("SM;", 21.0)
                };
                st.smeter = self
                    .ask(cmd)
                    .ok()
                    .and_then(|s| digits(s.get(2..).unwrap_or("")))
                    .map(|v| smeter_db(v as f32, max / 2.0, max));
                st.swr = if st.tx {
                    self.ask("RM;")
                        .ok()
                        .and_then(|s| s.strip_prefix("RM1").and_then(digits))
                        .map(|v| 1.0 + v as f32 / 10.0)
                } else {
                    Some(1.0)
                };
            }
            Proto::YaesuNew => {
                st.freq = digits(&self.ask("FA;")?.get(2..).unwrap_or("")).unwrap_or(0.0) / 1e6;
                if tick % 4 == 0 {
                    let md = self.ask("MD0;")?;
                    st.mode = yaesu_mode(md.chars().nth(3).unwrap_or('2')).to_string();
                }
                if tick % 8 == 4 {
                    st.vfo_b = self.ask("FB;").ok().and_then(|r| digits(r.get(2..).unwrap_or(""))).map(|f| f / 1e6).filter(|f| *f > 0.0);
                }
                st.tx = self.ask("TX;").map(|s| !s.ends_with('0')).unwrap_or(false);
                st.smeter = self
                    .ask("SM0;")
                    .ok()
                    .and_then(|s| digits(s.get(3..).unwrap_or("")))
                    .map(|v| smeter_db(v as f32, 128.0, 255.0));
                st.swr = if st.tx {
                    self.ask("RM6;")
                        .ok()
                        .and_then(|s| digits(s.get(3..).unwrap_or("")))
                        .map(|v| icom_swr(v as f32 * 0.94))
                } else {
                    Some(1.0)
                };
                if st.tx {
                    st.po = self.ask("RM5;").ok().and_then(|s| digits(s.get(3..).unwrap_or(""))).map(|v| cal(v as f32, YAESU_PO_W));
                    st.id = self.ask("RM7;").ok().and_then(|s| digits(s.get(3..).unwrap_or(""))).map(|v| cal(v as f32, YAESU_ID_A));
                } else {
                    st.po = None;
                    st.id = None;
                }
            }
            Proto::YaesuOld => {
                let d = self.bin(0x03, 5)?;
                let f = bcd(d[0]) as u64 * 1_000_000
                    + bcd(d[1]) as u64 * 10_000
                    + bcd(d[2]) as u64 * 100
                    + bcd(d[3]) as u64;
                st.freq = f as f64 * 10.0 / 1e6;
                st.mode = match d[4] {
                    0x00 => "LSB",
                    0x01 => "USB",
                    0x02 => "CW",
                    0x03 => "CWR",
                    0x04 => "AM",
                    0x06 | 0x08 | 0x88 => "FM",
                    0x0A => "PKTUSB",
                    0x0C => "PKTFM",
                    _ => "USB",
                }
                .into();
                if let Ok(t) = self.bin(0xF7, 1) {
                    st.tx = t[0] & 0x80 == 0 && t[0] != 0xFF;
                }
                if !st.tx {
                    if let Ok(r) = self.bin(0xE7, 1) {
                        let s = (r[0] & 0x0F) as f32; // 0..15 : S0..S9 puis +10..+60
                        st.smeter = Some(if s <= 9.0 {
                            -54.0 + s * 6.0
                        } else {
                            (s - 9.0) * 10.0
                        });
                    }
                }
                st.swr = None;
            }
        }
        Ok(st)
    }
}

/// Éteint le poste (appelé à la fermeture du logiciel)
pub fn power_off(sh: &Shared) {
    let cfg = sh.settings();
    if cfg.rig_backend != "cat" || !cfg.cat_power_off {
        return;
    }
    power_off_now(sh);
}

/// Mise à jour du logiciel : éteindre le poste avant la relance (la nouvelle version le rallume)
pub fn power_off_for_update(sh: &Shared) -> bool {
    let cfg = sh.settings();
    if !cfg.rig_enabled || cfg.rig_backend != "cat" || !cfg.cat_power_cycle_update {
        return false;
    }
    power_off_now(sh);
    true
}

/// Variable posée par la mise à jour : la nouvelle version rallume le poste
pub const RELIGHT_ENV: &str = "ONDELOG_RALLUMER_POSTE";

fn power_off_now(sh: &Shared) {
    let cfg = sh.settings();
    sh.cat_pause
        .store(true, std::sync::atomic::Ordering::SeqCst);
    std::thread::sleep(Duration::from_millis(400)); // le temps que la boucle de lecture libère le port
    for _ in 0..5 {
        match Serial::open(sh) {
            Ok(mut s) => {
                let _ = s.power(false, cfg.cat_baud);
                std::thread::sleep(Duration::from_millis(200));
                return;
            }
            Err(_) => std::thread::sleep(Duration::from_millis(200)),
        }
    }
}

pub fn cat_lines(cfg: &crate::settings::Settings) -> (bool, bool) {
    lines(
        model(&cfg.cat_model).proto,
        cfg.cat_lines_auto,
        cfg.cat_rts,
        cfg.cat_dtr,
    )
}

/// Recherche le poste : essaie chaque port (ou seulement `only`) à chaque vitesse courante.
/// Retourne (port, vitesse, fréquence en MHz).
pub fn probe(
    model_id: &str,
    civ: u8,
    auto_lines: bool,
    rts: bool,
    dtr: bool,
    only: Option<String>,
) -> Result<(String, u32, f64), String> {
    let m = model(model_id);
    // le port déjà choisi d'abord, puis tous les ports détectés
    let mut ports: Vec<String> = only.into_iter().filter(|p| !p.trim().is_empty()).collect();
    for (n, _) in list_ports() {
        if !ports.contains(&n) {
            ports.push(n);
        }
    }
    if ports.is_empty() {
        return Err("aucun port série trouvé : vérifiez le câble USB et le pilote (Silicon Labs CP210x pour Yaesu / Icom)".into());
    }
    let mut bauds = vec![m.baud, 38400, 4800, 9600, 19200, 115200, 57600];
    bauds.dedup();
    let mut seen = std::collections::HashSet::new();
    bauds.retain(|b| seen.insert(*b));
    let mut errors = vec![];
    for p in &ports {
        for &b in &bauds {
            match Serial::open_with(p, b, m.proto, civ, lines(m.proto, auto_lines, rts, dtr)) {
                Ok(mut s) => {
                    for _ in 0..2 {
                        if let Ok(f) = s.freq_only() {
                            if f > 0.0 {
                                return Ok((p.clone(), b, f));
                            }
                        }
                    }
                }
                Err(e) => {
                    errors.push(format!("{p} : {e}"));
                    break; // port inutilisable (occupé par un autre logiciel ?) : inutile d'essayer d'autres vitesses
                }
            }
        }
    }
    let mut msg = format!(
        "aucune réponse du {} (ports essayés : {})",
        m.name,
        ports.join(", ")
    );
    if !errors.is_empty() {
        msg.push_str(&format!(". Erreurs : {}", errors.join(" ; ")));
    }
    Err(msg)
}

// ------------------------------------------------------------------ rigctld (Hamlib)

struct Rigctld {
    r: BufReader<TcpStream>,
    w: TcpStream,
}

impl Rigctld {
    fn open(sh: &Shared) -> Result<Rigctld, String> {
        let cfg = sh.settings();
        let addr = format!("{}:{}", cfg.rig_host.trim(), cfg.rig_port);
        let a = std::net::ToSocketAddrs::to_socket_addrs(&addr)
            .map_err(|e| e.to_string())?
            .next()
            .ok_or("adresse invalide")?;
        let s =
            TcpStream::connect_timeout(&a, Duration::from_secs(2)).map_err(|e| e.to_string())?;
        let _ = s.set_read_timeout(Some(Duration::from_secs(2)));
        Ok(Rigctld {
            w: s.try_clone().map_err(|e| e.to_string())?,
            r: BufReader::new(s),
        })
    }
    fn tx_get(&mut self) -> std::collections::BTreeMap<TxParam, i32> {
        let mut m = std::collections::BTreeMap::new();
        for p in TxParam::ALL {
            let Some((n, func)) = p.hamlib() else { continue };
            let r = self.q(&format!("{} {n}", if func { "u" } else { "l" }), 1).ok();
            let v = r.and_then(|l| l[0].parse::<f64>().ok()).map(|x| if func { x as i32 } else { (x * 100.0).round() as i32 });
            if let Some(v) = v {
                m.insert(p, v);
            }
        }
        m
    }
    fn ctl_get(&mut self) -> std::collections::BTreeMap<Ctl, i32> {
        let mut m = std::collections::BTreeMap::new();
        for c in Ctl::ALL {
            let Some((n, func)) = c.hamlib() else { continue };
            let r = self.q(&format!("{} {n}", if func { "u" } else { "l" }), 1).ok();
            let v = r.and_then(|l| l[0].parse::<f64>().ok()).map(|x| if func { x as i32 } else { (x * 255.0).round() as i32 });
            if let Some(v) = v {
                m.insert(c, v);
            }
        }
        m
    }
    fn volts(&mut self) -> Option<f32> {
        let l = self.q("l VD_METER", 1).ok()?;
        l[0].parse::<f32>().ok().filter(|v| *v > 0.5)
    }
    fn q(&mut self, cmd: &str, lines: usize) -> std::io::Result<Vec<String>> {
        self.w.write_all(format!("{cmd}\n").as_bytes())?;
        let mut out = vec![];
        for _ in 0..lines {
            let mut l = String::new();
            self.r.read_line(&mut l)?;
            out.push(l.trim().to_string());
        }
        Ok(out)
    }
    fn exec(&mut self, c: &RigCmd) -> std::io::Result<()> {
        match c {
            RigCmd::Freq(f) => self
                .q(&format!("F {}", (f * 1e6).round() as u64), 1)
                .map(|_| ()),
            RigCmd::Mode(m) => self.q(&format!("M {m} 0"), 1).map(|_| ()),
            RigCmd::Cw(t) => self
                .q(&format!("b {}", crate::cw::for_cat(t, CwDialect::Plain)), 1)
                .map(|_| ()),
            RigCmd::CwStop => self.q("b \\0", 1).map(|_| ()).or(Ok(())),
            RigCmd::Ptt(on) => self.q(&format!("T {}", *on as u8), 1).map(|_| ()),
            RigCmd::MemSelect { ch, .. } => {
                self.q("V MEM", 1)?;
                self.q(&format!("E {ch}"), 1).map(|_| ())
            }
            RigCmd::VoiceMem(n) => self.q(&format!("\\send_voice_mem {n}"), 1).map(|_| ()).or(Ok(())),
            RigCmd::TxSet(p, v) => match p.hamlib() {
                Some((n, true)) => self.q(&format!("U {n} {}", (*v != 0) as u8), 1).map(|_| ()),
                Some((n, false)) => self.q(&format!("L {n} {:.2}", (*v).clamp(0, 100) as f64 / 100.0), 1).map(|_| ()),
                None => Ok(()),
            },
            RigCmd::TxGet | RigCmd::CtlGet | RigCmd::MenuRead { .. } | RigCmd::MenuSet(..) => Ok(()),
            RigCmd::CtlSet(c, v) => match c.hamlib() {
                Some((n, true)) => self.q(&format!("U {n} {}", (*v != 0) as u8), 1).map(|_| ()),
                Some((n, false)) => self.q(&format!("L {n} {:.3}", (*v).clamp(0, 255) as f64 / 255.0), 1).map(|_| ()),
                None => Ok(()),
            },
            RigCmd::Split(on) => self.q(&format!("S {} VFOB", *on as u8), 1).map(|_| ()),
            RigCmd::TxFreq(f) => self.q(&format!("I {}", (f * 1e6).round() as u64), 1).map(|_| ()),
            RigCmd::TxMode(m) => self.q(&format!("X {m} 0"), 1).map(|_| ()),
            RigCmd::Tone(t) => match t {
                Some(t) => {
                    self.q(&format!("C {}", (t * 10.0).round() as u64), 1)?;
                    self.q("U TONE 1", 1).map(|_| ())
                }
                None => self.q("U TONE 0", 1).map(|_| ()),
            },
            RigCmd::BreakIn(on) => self.q(&format!("U SBKIN {}", *on as u8), 1).map(|_| ()).or(Ok(())),
            RigCmd::CwMem(_) | RigCmd::MemRead { .. } | RigCmd::MemWrite { .. } => Ok(()),
        }
    }
    fn poll(&mut self, prev: &RigState) -> std::io::Result<RigState> {
        let mut st = prev.clone();
        st.freq = self.q("f", 1)?[0].parse::<f64>().unwrap_or(0.0) / 1e6;
        st.mode = self.q("m", 2)?[0].clone();
        st.tx = self.q("t", 1).map(|v| v[0] == "1").unwrap_or(false);
        st.smeter = self.q("l STRENGTH", 1).ok().and_then(|v| v[0].parse().ok());
        st.swr = self.q("l SWR", 1).ok().and_then(|v| v[0].parse().ok());
        if st.tx {
            st.po = self.q("l RFPOWER_METER_WATTS", 1).ok().and_then(|v| v[0].parse().ok());
            st.id = self.q("l ID_METER", 1).ok().and_then(|v| v[0].parse().ok());
        } else {
            st.po = None;
            st.id = None;
        }
        Ok(st)
    }
}

fn remote_sig(c: &crate::settings::Settings) -> String {
    format!("{}|{}|{}|{}|{}|{}", c.remote_host, c.remote_pass, c.remote_mic, c.remote_spk, c.remote_mic_off, c.remote_spk_off)
}

/// Yaesu qui donnent la tension (RM8, d'après Hamlib newcat.c)
const YAESU_VD: &[&str] = &["ft991", "ft710", "ftdx10", "ftdx101"];
/// Étalonnages du vumètre Vd (valeur brute 0-255 -> volts), repris de Hamlib
const YAESU_VD_CAL: &[(i32, f32)] = &[(0, 0.0), (196, 13.8), (255, 17.95)];
const ICOM_VD_CAL: &[(i32, f32)] = &[(0, 0.0), (13, 10.0), (241, 16.0)];
const IC705_VD_CAL: &[(i32, f32)] = &[(0, 0.0), (241, 16.0)];
const IC7610_VD_CAL: &[(i32, f32)] = &[(0, 0.0), (151, 10.0), (211, 16.0)];

fn vd_table(model: &str) -> &'static [(i32, f32)] {
    match model {
        "ic705" => IC705_VD_CAL,
        "ic7610" => IC7610_VD_CAL,
        _ => ICOM_VD_CAL,
    }
}

/// Interpolation linéaire dans une table d'étalonnage
fn vd_cal(raw: i32, t: &[(i32, f32)]) -> f32 {
    for w in t.windows(2) {
        let ((r0, v0), (r1, v1)) = (w[0], w[1]);
        if raw <= r1 {
            return v0 + (v1 - v0) * (raw - r0).max(0) as f32 / (r1 - r0) as f32;
        }
    }
    t.last().map(|x| x.1).unwrap_or(0.0)
}

fn c_model(sh: &Shared) -> String {
    sh.settings().cat_model
}

pub fn start(sh: Arc<Shared>) {
    let mut powered = false;
    std::thread::spawn(move || loop {
        if sh.cat_pause.load(std::sync::atomic::Ordering::SeqCst) {
            sh.status.lock().unwrap().rig = None;
            std::thread::sleep(Duration::from_millis(200));
            continue;
        }
        let cfg = sh.settings();
        let backend = cfg.rig_backend.clone();
        let sig = (
            cfg.rig_backend.clone(),
            cfg.cat_port.clone(),
            cfg.cat_baud,
            cfg.cat_model.clone(),
            cfg.cat_civ,
            cat_lines(&cfg),
            cfg.rig_host.clone(),
            cfg.rig_port,
            remote_sig(&cfg),
        );
        if backend == "none" {
            sh.status.lock().unwrap().rig = None;
            std::thread::sleep(Duration::from_millis(500));
            continue;
        }
        enum B {
            S(Serial),
            R(Rigctld),
            N(crate::remote::RemoteRig),
        }
        let opened = if backend == "cat" {
            Serial::open(&sh).map(B::S)
        } else if backend == "remote" {
            crate::remote::RemoteRig::open(&sh).map(B::N)
        } else {
            Rigctld::open(&sh).map(B::R)
        };
        let mut dev = match opened {
            Ok(d) => d,
            Err(e) => {
                sh.status(|st| {
                    st.rig = None;
                    let t = e.to_string();
                    let recent_drop = st.cat_drops.last().map(|(d, _)| (chrono::Local::now() - *d).num_seconds() < 120).unwrap_or(false);
                    st.rig_msg = if recent_drop {
                        format!("Liaison CAT coupée à {} : reconnexion automatique dès que le port du poste revient…", st.cat_drops.last().map(|(d, _)| d.format("%H:%M:%S").to_string()).unwrap_or_default())
                    } else if t.contains("No such file") || t.contains("introuvable") || t.contains("cannot find") || t.contains("os error 2") {
                        "Poste non branché (port série absent)".into()
                    } else if t.contains("ermission") || t.contains("os error 13") {
                        "Poste : accès au port refusé (Linux : groupe dialout)".into()
                    } else {
                        format!("Poste non connecté : {t}")
                    };
                });
                std::thread::sleep(Duration::from_secs(3));
                continue;
            }
        };
        if let B::S(s) = &dev {
            *sh.cat_port.lock().unwrap() = s.port.try_clone().ok();
        }
        if let B::S(s) = &mut dev {
            if (cfg.cat_power_on || std::env::var_os(RELIGHT_ENV).is_some()) && !powered {
                powered = true;
                sh.status(|st| st.rig_msg = "Allumage du poste…".into());
                let _ = s.power(true, cfg.cat_baud);
                // laisse le poste démarrer : on attend qu'il réponde (jusqu'à 20 s)
                let t0 = Instant::now();
                while t0.elapsed() < Duration::from_secs(20) && s.freq_only().is_err() {
                    std::thread::sleep(Duration::from_millis(500));
                }
            }
        }
        let reconnect = sh.status(|st| st.cat_drops.last().map(|(d, _)| (chrono::Local::now() - *d).num_seconds() < 600).unwrap_or(false));
        let connected = match &dev {
            B::N(n) => format!("Poste connecté : {}", n.name),
            _ if reconnect => "Poste reconnecté après une coupure de la liaison CAT".into(),
            _ => "Poste connecté".into(),
        };
        sh.status(|st| st.rig_msg = connected);
        let mut state = RigState {
            mode: "USB".into(),
            ..Default::default()
        };
        let mut ok_once = false;
        let mut tick = 0u64;
        let mut fails = 0;
        let mut volts_at: Option<Instant> = None;
        let mut volts_fail = 0;
        loop {
            let c = sh.settings();
            if sh.cat_pause.load(std::sync::atomic::Ordering::SeqCst)
                || (
                    c.rig_backend.clone(),
                    c.cat_port.clone(),
                    c.cat_baud,
                    c.cat_model.clone(),
                    c.cat_civ,
                    cat_lines(&c),
                    c.rig_host.clone(),
                    c.rig_port,
                    remote_sig(&c),
                ) != sig
            {
                break; // réglages modifiés : on rouvre
            }
            let cmds: Vec<RigCmd> = std::mem::take(&mut *sh.rig_cmds.lock().unwrap());
            for c in &cmds {
                if let RigCmd::TxGet = c {
                    let r = match &mut dev {
                        B::S(s) => Ok(s.tx_get()),
                        B::R(r) => Ok(r.tx_get()),
                        B::N(_) => Err("réglages d'émission : à faire sur le PC de la station".to_string()),
                    };
                    sh.status(|st| match r {
                        Ok(m) => {
                            st.tx_msg = if m.is_empty() { "Aucun réglage d'émission accessible par le CAT sur ce poste".into() } else { String::new() };
                            st.tx_audio = Some(m);
                        }
                        Err(e) => {
                            st.tx_msg = e;
                            st.tx_audio = Some(Default::default());
                        }
                    });
                    continue;
                }
                if let RigCmd::CtlGet = c {
                    let r = match &mut dev {
                        B::S(s) => Ok(s.ctl_get()),
                        B::R(r) => Ok(r.ctl_get()),
                        B::N(_) => Err("réglages du poste : à faire sur le PC de la station".to_string()),
                    };
                    sh.status(|st| match r {
                        Ok(m) => {
                            st.ctl_msg = if m.is_empty() { "Aucune commande de façade accessible par le CAT sur ce poste".into() } else { String::new() };
                            st.ctl_vals = Some(m);
                        }
                        Err(e) => {
                            st.ctl_msg = e;
                            st.ctl_vals = Some(Default::default());
                        }
                    });
                    continue;
                }
                if let RigCmd::MenuRead { from, to } = c {
                    let prog = |m: String| sh.status(|st| st.menu_msg = m);
                    let r = match &mut dev {
                        B::S(s) => s.menu_read(*from, *to, &prog),
                        _ => Err("menus du poste : CAT natif seulement (pas par rigctld ni à distance)".to_string()),
                    };
                    sh.status(|st| {
                        st.menu_msg = match &r {
                            Ok(v) => format!("{} menus lus", v.len()),
                            Err(e) => e.clone(),
                        };
                        st.menu_read = Some(r.unwrap_or_default());
                    });
                    continue;
                }
                if let RigCmd::MenuSet(n, raw) = c {
                    let r = match &mut dev {
                        B::S(s) => s.menu_set(*n, raw),
                        _ => Err("menus du poste : CAT natif seulement".to_string()),
                    };
                    sh.status(|st| st.menu_set.push((*n, raw.clone(), r)));
                    continue;
                }
                if let RigCmd::MemRead { .. } | RigCmd::MemWrite { .. } = c {
                    let prog = |m: String| sh.status(|st| st.mem_msg = m);
                    let model = c_model(&sh);
                    match (&mut dev, c) {
                        (B::S(s), RigCmd::MemRead { group }) => {
                            let r = s.mem_read(&model, *group, &prog);
                            sh.status(|st| {
                                st.mem_msg = match &r {
                                    Ok(v) => {
                                        if v.len() == 1 {
                                            "1 canal lu".to_string()
                                        } else {
                                            format!("{} canaux lus", v.len())
                                        }
                                    }
                                    Err(e) => e.clone(),
                                };
                                st.mem_read = Some(r.unwrap_or_default());
                            });
                        }
                        (
                            B::S(s),
                            RigCmd::MemWrite {
                                group,
                                mems,
                                template,
                            },
                        ) => {
                            let r = s.mem_write(&model, *group, mems, template, &prog);
                            sh.status(|st| {
                                st.mem_msg = match &r {
                                    Ok(v) => {
                                        let ok = v.iter().filter(|x| x.1).count();
                                        if ok == v.len() {
                                            if ok == 1 {
                                                "1 canal écrit et vérifié".to_string()
                                            } else {
                                                format!("{ok} canaux écrits et vérifiés")
                                            }
                                        } else {
                                            format!(
                                                "{ok}/{} canaux vérifiés ; échec : {:?}",
                                                v.len(),
                                                v.iter()
                                                    .filter(|x| !x.1)
                                                    .map(|x| x.0)
                                                    .collect::<Vec<_>>()
                                            )
                                        }
                                    }
                                    Err(e) => e.clone(),
                                };
                                st.mem_written = Some(r.unwrap_or_default());
                            });
                        }
                        _ => sh.status(|st| {
                            st.mem_msg =
                                "mémoires du poste : CAT natif seulement (pas par rigctld)".into()
                        }),
                    }
                    continue;
                }
                let r = match &mut dev {
                    B::S(s) => s.exec(c),
                    B::R(r) => r.exec(c),
                    B::N(n) => n.exec(c),
                };
                if let Err(e) = r {
                    sh.status(|st| st.rig_msg = format!("Ordre refusé par le poste : {e}"));
                }
            }
            if !cmds.is_empty() {
                tick = tick.wrapping_sub(tick % 4); // relit aussi le mode au prochain passage
            }
            let r = match &mut dev {
                B::S(s) => s.poll(&state, tick),
                B::R(r) => r.poll(&state),
                B::N(n) => n.poll(&state),
            };
            match r {
                Ok(new) => {
                    fails = 0;
                    ok_once = true;
                    if new.tx {
                        sh.status(|st| st.last_tx = Some(Instant::now()));
                    }
                    if tick == 0 || new != state {
                        state = new;
                        sh.status.lock().unwrap().rig = Some(state.clone());
                        sh.ctx.request_repaint();
                    }
                }
                Err(e) => {
                    fails += 1;
                    if fails >= 3 {
                        let in_tx = state.tx || sh.status(|st| st.last_tx.map(|t| t.elapsed() < Duration::from_secs(4)).unwrap_or(false));
                        sh.status(|st| {
                            // une coupure ne compte que si la liaison marchait (pas à chaque essai de reconnexion)
                            if ok_once {
                                st.cat_drops.push((chrono::Local::now(), in_tx));
                            }
                            st.rig_msg = if in_tx {
                                "Liaison CAT coupée en émission : retour HF sur le câble USB probable (ferrites, terre). Reconnexion automatique…".to_string()
                            } else {
                                format!("Poste muet : {e} (si ça dure : débranchez et rebranchez l'USB du poste)")
                            };
                        });
                        break;
                    }
                }
            }
            // tension d'alimentation : toutes les 20 s (3 échecs de suite : le poste ne la donne pas)
            if volts_fail < 3 && volts_at.map(|t| t.elapsed() > Duration::from_secs(20)).unwrap_or(true) {
                volts_at = Some(Instant::now());
                let model = c_model(&sh);
                let v = match &mut dev {
                    B::S(s) => s.volts(&model),
                    B::R(r) => r.volts(),
                    B::N(_) => None,
                };
                if v.is_none() {
                    volts_fail += 1;
                } else {
                    volts_fail = 0;
                }
                sh.status(|st| {
                    st.rig_volts = v;
                    st.rig_volts_na = v.is_none() && volts_fail >= 3;
                });
            }
            tick += 1;
            std::thread::sleep(Duration::from_millis(120));
        }
        *sh.cat_port.lock().unwrap() = None;
        drop(dev); // libère le port tout de suite
        sh.status(|st| {
            st.rig = None;
            st.rig_volts = None;
            st.rig_volts_na = false;
        });
        std::thread::sleep(Duration::from_millis(
            if sh.cat_pause.load(std::sync::atomic::Ordering::SeqCst) {
                100
            } else {
                1000
            },
        ));
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tension_vd() {
        assert!((vd_cal(13, ICOM_VD_CAL) - 10.0).abs() < 0.01);
        assert!((vd_cal(127, ICOM_VD_CAL) - 13.0).abs() < 0.01);
        assert!((vd_cal(196, YAESU_VD_CAL) - 13.8).abs() < 0.01);
        assert!((vd_cal(300, IC705_VD_CAL) - 16.0).abs() < 0.01);
    }
    #[test]
    fn icom_bcd() {
        assert_eq!(icom_freq_bytes(14_074_000), [0x00, 0x40, 0x07, 0x14, 0x00]);
        assert_eq!(icom_freq_bytes(439_012_345), [0x45, 0x23, 0x01, 0x39, 0x04]);
        assert!((icom_freq(&icom_freq_bytes(7_123_450)) - 7_123_450.0).abs() < 1.0);
    }

    #[test]
    fn conversions() {
        // 14.074.000 Hz -> 00 40 07 14 00
        assert_eq!(icom_freq(&[0x00, 0x40, 0x07, 0x14, 0x00]), 14_074_000.0);
        assert_eq!(icom_level(&[0x01, 0x20]), Some(120));
        assert!((smeter_db(120.0, 120.0, 241.0)).abs() < 0.01);
        assert!((smeter_db(0.0, 120.0, 241.0) + 54.0).abs() < 0.01);
        assert!((icom_swr(80.0) - 2.0).abs() < 0.01);
        assert_eq!(digits("00014074000"), Some(14074000.0));
        assert_eq!(yaesu_mode('C'), "PKTUSB");
    }
}

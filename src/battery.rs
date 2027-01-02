//! Batteries : celle du PC (Linux : /sys/class/power_supply ; Windows : GetSystemPowerStatus) et la tension
//! d'alimentation du poste lue par le CAT (cat.rs, Status.rig_volts). Indicateurs dans la barre d'état et le
//! mode terrain, alerte quand une batterie passe sous le seuil choisi dans Paramètres › Général.
use eframe::egui::{self, RichText};
use std::time::{Duration, Instant};

use crate::theme;

#[derive(Clone, Debug, PartialEq)]
pub struct PcBattery {
    pub percent: u8,
    pub charging: bool,
    /// autonomie restante estimée (minutes), si le système la donne
    pub minutes: Option<u32>,
}

/// État de la batterie du PC ; None : PC fixe (pas de batterie) ou information indisponible
pub fn pc_battery() -> Option<PcBattery> {
    imp::read()
}

#[cfg(target_os = "linux")]
mod imp {
    use super::PcBattery;
    use std::fs;

    pub fn read() -> Option<PcBattery> {
        let mut now = 0.0f64;
        let mut full = 0.0f64;
        let mut rate = 0.0f64;
        let mut charging = false;
        let mut found = false;
        let mut pct_only: Vec<f64> = vec![];
        for e in fs::read_dir("/sys/class/power_supply").ok()?.flatten() {
            let p = e.path();
            let get = |k: &str| fs::read_to_string(p.join(k)).ok().map(|s| s.trim().to_string());
            if get("type").as_deref() != Some("Battery") || get("scope").as_deref() == Some("Device") {
                continue; // souris, casque… sans fil : ignorés
            }
            found = true;
            let st = get("status").unwrap_or_default();
            if st == "Charging" || st == "Full" || st == "Not charging" {
                charging = true;
            }
            let num = |k: &str| get(k).and_then(|v| v.parse::<f64>().ok());
            match (num("energy_now").or(num("charge_now")), num("energy_full").or(num("charge_full"))) {
                (Some(n), Some(f)) if f > 0.0 => {
                    now += n;
                    full += f;
                    rate += num("power_now").or(num("current_now")).unwrap_or(0.0);
                }
                _ => {
                    if let Some(c) = num("capacity") {
                        pct_only.push(c);
                    }
                }
            }
        }
        if !found {
            return None;
        }
        let percent = if full > 0.0 {
            now / full * 100.0
        } else if !pct_only.is_empty() {
            pct_only.iter().sum::<f64>() / pct_only.len() as f64
        } else {
            return None;
        };
        let minutes = (!charging && rate > 0.0 && now > 0.0).then(|| (now / rate * 60.0) as u32);
        Some(PcBattery { percent: percent.round().clamp(0.0, 100.0) as u8, charging, minutes })
    }
}

#[cfg(windows)]
mod imp {
    use super::PcBattery;

    #[repr(C)]
    #[derive(Default)]
    struct SystemPowerStatus {
        ac_line_status: u8,
        battery_flag: u8,
        battery_life_percent: u8,
        system_status_flag: u8,
        battery_life_time: u32,
        battery_full_life_time: u32,
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn GetSystemPowerStatus(s: *mut SystemPowerStatus) -> i32;
    }

    pub fn read() -> Option<PcBattery> {
        let mut s = SystemPowerStatus::default();
        // SAFETY : la structure a la disposition mémoire de SYSTEM_POWER_STATUS
        if unsafe { GetSystemPowerStatus(&mut s) } == 0 {
            return None;
        }
        // 128 : pas de batterie, 255 : inconnu
        if s.battery_flag & 128 != 0 || s.battery_flag == 255 || s.battery_life_percent > 100 {
            return None;
        }
        Some(PcBattery {
            percent: s.battery_life_percent,
            charging: s.ac_line_status == 1,
            minutes: (s.battery_life_time != u32::MAX).then_some(s.battery_life_time / 60),
        })
    }
}

#[cfg(not(any(target_os = "linux", windows)))]
mod imp {
    pub fn read() -> Option<super::PcBattery> {
        None
    }
}

/// Suivi dans l'interface : relecture toutes les 30 s et alertes (une seule fois par passage sous le seuil)
#[derive(Default)]
pub struct BatState {
    pub pc: Option<PcBattery>,
    read_at: Option<Instant>,
    pc_alerted: bool,
    rig_alerted: bool,
    rig_low_since: Option<Instant>,
    /// texte de l'alerte affichée (fenêtre), vide : aucune
    pub alert: String,
    /// batterie extérieure : relevés pour l'autonomie
    pub ext: ExtTrack,
}

/// Relevés de la batterie extérieure : tensions au repos (réception) et part du temps passé en émission
#[derive(Default)]
pub struct ExtTrack {
    /// (instant, tension) lues en réception, 3 dernières minutes
    volts: std::collections::VecDeque<(Instant, f32)>,
    /// (instant, émission, intensité lue) toutes les 2 s, 30 dernières minutes
    duty: std::collections::VecDeque<(Instant, bool, Option<f32>)>,
    sample_at: Option<Instant>,
    last_v: Option<f32>,
    last_tx: Option<Instant>,
}

/// Autonomie estimée de la batterie extérieure
#[derive(Clone, Debug, PartialEq)]
pub enum ExtBat {
    /// tension d'alimentation secteur ou batterie en charge
    Mains,
    Est { percent: u8, minutes: Option<u32>, amps: f32 },
}

/// État de charge (%) selon la tension au repos d'une batterie 12 V
pub fn soc(chem: &str, v: f32) -> f32 {
    const LFP: &[(f32, f32)] = &[(10.0, 0.0), (12.0, 9.0), (12.5, 14.0), (12.8, 17.0), (12.9, 20.0), (13.0, 30.0), (13.1, 40.0), (13.2, 70.0), (13.3, 90.0), (13.4, 99.0), (13.6, 100.0)];
    const PB: &[(f32, f32)] = &[(10.5, 0.0), (11.51, 10.0), (11.66, 20.0), (11.81, 30.0), (11.96, 40.0), (12.1, 50.0), (12.24, 60.0), (12.37, 70.0), (12.5, 80.0), (12.62, 90.0), (12.73, 100.0)];
    let t = if chem == "plomb" { PB } else { LFP };
    if v <= t[0].0 {
        return 0.0;
    }
    for w in t.windows(2) {
        let ((v0, p0), (v1, p1)) = (w[0], w[1]);
        if v <= v1 {
            return p0 + (p1 - p0) * (v - v0) / (v1 - v0);
        }
    }
    100.0
}

/// Part utilisable : une batterie au plomb ne se décharge pas sous 20 % sans s'abîmer
fn usable_floor(chem: &str) -> f32 {
    if chem == "plomb" { 20.0 } else { 0.0 }
}

/// Autonomie : capacité restante utilisable / consommation moyenne (réception et émission pondérées)
pub fn estimate(chem: &str, ah: f32, v_rest: f32, tx_share: f32, rx_a: f32, tx_a: f32) -> ExtBat {
    if v_rest >= 13.75 {
        return ExtBat::Mains;
    }
    let p = soc(chem, v_rest);
    let amps = rx_a.max(0.05) * (1.0 - tx_share) + tx_a.max(0.0) * tx_share;
    let left = ((p - usable_floor(chem)).max(0.0) / 100.0) * ah;
    let minutes = (ah > 0.0).then(|| (left / amps * 60.0).round() as u32);
    ExtBat::Est { percent: p.round() as u8, minutes, amps }
}

impl ExtTrack {
    /// Enregistre l'état du poste (appelé à chaque image ; échantillonne toutes les 2 s)
    fn feed(&mut self, v: Option<f32>, tx: Option<bool>, id: Option<f32>) {
        let now = Instant::now();
        if tx == Some(true) {
            self.last_tx = Some(now);
        }
        // une nouvelle tension : gardée seulement en réception, 5 s au moins après la dernière émission
        if v != self.last_v {
            self.last_v = v;
            if let Some(v) = v {
                let calm = tx == Some(false) && self.last_tx.map(|t| t.elapsed() > Duration::from_secs(5)).unwrap_or(true);
                if calm && v > 5.0 {
                    self.volts.push_back((now, v));
                }
            }
        }
        while self.volts.front().map(|x| x.0.elapsed() > Duration::from_secs(180)).unwrap_or(false) && self.volts.len() > 1 {
            self.volts.pop_front();
        }
        if v.is_none() {
            self.volts.clear();
        }
        if self.sample_at.map(|t| t.elapsed() >= Duration::from_secs(2)).unwrap_or(true) {
            self.sample_at = Some(now);
            if let Some(tx) = tx {
                self.duty.push_back((now, tx, if tx { id } else { None }));
            }
            while self.duty.front().map(|x| x.0.elapsed() > Duration::from_secs(1800)).unwrap_or(false) {
                self.duty.pop_front();
            }
        }
    }

    /// Tension au repos (médiane des 3 dernières minutes)
    fn rest(&self) -> Option<f32> {
        let mut v: Vec<f32> = self.volts.iter().map(|x| x.1).collect();
        if v.is_empty() {
            return None;
        }
        v.sort_by(|a, b| a.total_cmp(b));
        Some(v[v.len() / 2])
    }

    /// (part du temps en émission, intensité moyenne mesurée en émission) sur 30 min ; 10 % tant qu'il y a moins de 5 min
    fn tx_stats(&self) -> (f32, Option<f32>) {
        let n = self.duty.len();
        let share = if n < 150 {
            0.10
        } else {
            self.duty.iter().filter(|x| x.1).count() as f32 / n as f32
        };
        let ids: Vec<f32> = self.duty.iter().filter_map(|x| x.2).filter(|a| *a > 0.2).collect();
        let id = (ids.len() >= 3).then(|| ids.iter().sum::<f32>() / ids.len() as f32);
        (share, id)
    }
}

/// Le poste est-il sous le seuil ? (en émission la tension chute : on attend 30 s sous le seuil)
fn rig_low(v: f32, thr: f32) -> bool {
    thr > 0.0 && v > 1.0 && v < thr
}

impl super::App {
    /// Relit la batterie du PC et déclenche les alertes
    pub(crate) fn battery_check(&mut self, ctx: &egui::Context) {
        let cfg = self.shared.settings();
        let b = &mut self.bat;
        if b.read_at.map(|t| t.elapsed() > Duration::from_secs(30)).unwrap_or(true) {
            b.read_at = Some(Instant::now());
            b.pc = pc_battery();
        }
        // PC
        if let Some(p) = &b.pc {
            let low = cfg.bat_pc_low > 0 && !p.charging && p.percent <= cfg.bat_pc_low;
            if low && !b.pc_alerted {
                b.pc_alerted = true;
                b.alert = format!("Batterie du PC faible : {} %", p.percent);
            }
            if !low && (p.charging || p.percent > cfg.bat_pc_low + 3) {
                b.pc_alerted = false;
            }
        }
        // poste
        let (v, tx, id) = {
            let st = self.shared.status.lock().unwrap();
            (st.rig_volts, st.rig.as_ref().map(|r| r.tx), st.rig.as_ref().and_then(|r| r.id))
        };
        b.ext.feed(v, tx, id);
        match v {
            Some(v) if rig_low(v, cfg.bat_rig_low) => {
                let since = *b.rig_low_since.get_or_insert_with(Instant::now);
                if since.elapsed() > Duration::from_secs(30) && !b.rig_alerted {
                    b.rig_alerted = true;
                    b.alert = format!("Batterie du poste faible : {}", volts_txt(v));
                }
            }
            Some(v) => {
                b.rig_low_since = None;
                if v > cfg.bat_rig_low + 0.3 {
                    b.rig_alerted = false;
                }
            }
            None => b.rig_low_since = None,
        }
        if !b.alert.is_empty() {
            let mut open = true;
            let mut close = false;
            egui::Window::new(crate::i18n::tr("🔋 Batterie faible"))
                .id(egui::Id::new("bat_alert"))
                .open(&mut open)
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_TOP, egui::vec2(0.0, 60.0))
                .show(ctx, |ui| {
                    ui.label(RichText::new(crate::i18n::tr(&b.alert)).size(20.0).strong().color(theme::RED()));
                    ui.label(RichText::new(crate::i18n::tr("Seuils réglables dans Paramètres › Général.")).small().color(theme::MUTED()));
                    if ui.button(crate::i18n::tr("Compris")).clicked() {
                        close = true;
                    }
                });
            if !open || close {
                b.alert.clear();
            }
        }
    }

    /// Autonomie de la batterie extérieure (None : désactivée ou tension non lue)
    pub(crate) fn ext_battery(&self) -> Option<ExtBat> {
        let cfg = self.shared.settings();
        if !cfg.ext_bat_on {
            return None;
        }
        let v = self.bat.ext.rest()?;
        let (share, id) = self.bat.ext.tx_stats();
        Some(estimate(&cfg.ext_bat_chem, cfg.ext_bat_ah, v, share, cfg.ext_bat_rx_a, id.unwrap_or(cfg.ext_bat_tx_a)))
    }

    /// Indicateurs (barre d'état ; big : mode terrain)
    pub(crate) fn battery_widgets(&self, ui: &mut egui::Ui, big: bool) {
        let cfg = self.shared.settings();
        let size = if big { 22.0 } else { 13.0 };
        if let Some(p) = &self.bat.pc {
            let col = if !p.charging && p.percent <= cfg.bat_pc_low {
                theme::RED()
            } else if !p.charging && p.percent <= cfg.bat_pc_low + 15 {
                theme::AMBER()
            } else {
                theme::TEXT()
            };
            let mut t = format!("PC {} %", p.percent);
            if p.charging {
                t.push_str(" ⚡");
            }
            let r = ui.label(RichText::new(crate::i18n::tr(t)).size(size).color(col));
            let tip = match (p.charging, p.minutes) {
                (true, _) => crate::i18n::tr("Batterie du PC : sur secteur"),
                (false, Some(m)) => crate::i18n::tr(format!("Batterie du PC : environ {} h {:02} restantes", m / 60, m % 60)),
                (false, None) => crate::i18n::tr("Batterie du PC"),
            };
            r.on_hover_text(tip);
        }
        let (v, na, rig_on) = {
            let st = self.shared.status.lock().unwrap();
            (st.rig_volts, st.rig_volts_na, st.rig.is_some())
        };
        match v {
            Some(v) => {
                let col = if rig_low(v, cfg.bat_rig_low) {
                    theme::RED()
                } else if v < cfg.bat_rig_low + 0.4 {
                    theme::AMBER()
                } else {
                    theme::TEXT()
                };
                ui.label(RichText::new(crate::i18n::tr(format!("Poste {}", volts_txt(v)))).size(size).color(col))
                    .on_hover_text(crate::i18n::tr("Tension d'alimentation du poste, lue par le CAT"));
                if let Some(e @ ExtBat::Est { .. }) = self.ext_battery() {
                    let (t, c) = ext_txt(&e);
                    ui.label(RichText::new(t).size(size).color(c))
                        .on_hover_text(crate::i18n::tr("Batterie extérieure : charge et autonomie estimées (Paramètres › Général)"));
                }
            }
            None if na && rig_on => {
                ui.label(RichText::new(crate::i18n::tr("Poste : tension non disponible")).size(size * 0.85).color(theme::MUTED()))
                    .on_hover_text(crate::i18n::tr("Ce poste ne donne pas sa tension par le CAT : c'est le cas du FT-891 (Icom, Yaesu FT-991/710/DX10/DX101 et rigctld la donnent)."));
            }
            None => {}
        }
    }
}

/// Texte court : « 72 % · ≈ 5 h 10 » ; couleur selon le pourcentage
pub fn ext_txt(e: &ExtBat) -> (String, egui::Color32) {
    match e {
        ExtBat::Mains => (crate::i18n::tr("⚡ secteur ou en charge"), theme::GREEN()),
        ExtBat::Est { percent, minutes, .. } => {
            let col = if *percent <= 20 { theme::RED() } else if *percent <= 40 { theme::AMBER() } else { theme::GREEN() };
            let t = match minutes {
                Some(m) if *m >= 6000 => format!("{percent} % · ≈ 99 h+"),
                Some(m) => format!("{percent} % · ≈ {} h {:02}", m / 60, m % 60),
                None => format!("{percent} %"),
            };
            (t, col)
        }
    }
}

pub fn volts_txt(v: f32) -> String {
    format!("{v:.1} V").replace('.', crate::i18n::comma())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seuil_poste() {
        assert!(rig_low(11.2, 11.8));
        assert!(!rig_low(12.6, 11.8));
        assert!(!rig_low(0.0, 11.8)); // lecture nulle : pas d'alerte
        assert!(!rig_low(10.0, 0.0)); // alerte désactivée
        // lecture sans plantage sur la machine d'essai
        let _ = pc_battery();
    }

    #[test]
    fn autonomie() {
        assert_eq!(soc("lifepo4", 13.6), 100.0);
        assert!((soc("lifepo4", 13.15) - 55.0).abs() < 0.1);
        assert_eq!(soc("plomb", 12.1), 50.0);
        assert_eq!(soc("plomb", 10.0), 0.0);
        assert_eq!(estimate("lifepo4", 20.0, 13.8, 0.1, 1.5, 12.0), ExtBat::Mains);
        // LiFePO4 20 Ah à 13,2 V (70 %) : 14 Ah ; 1,5 A × 0,9 + 12 A × 0,1 = 2,55 A -> 5 h 29
        match estimate("lifepo4", 20.0, 13.2, 0.1, 1.5, 12.0) {
            ExtBat::Est { percent, minutes, .. } => {
                assert_eq!(percent, 70);
                assert_eq!(minutes, Some(329));
            }
            e => panic!("{e:?}"),
        }
        // plomb à 50 % : seuls 30 % sont utilisables
        match estimate("plomb", 40.0, 12.1, 0.0, 2.0, 15.0) {
            ExtBat::Est { minutes, .. } => assert_eq!(minutes, Some(360)),
            e => panic!("{e:?}"),
        }
        let (t, _) = ext_txt(&ExtBat::Est { percent: 70, minutes: Some(329), amps: 2.55 });
        assert_eq!(t, "70 % · ≈ 5 h 29");
    }
}

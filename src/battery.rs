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
        let v = self.shared.status.lock().unwrap().rig_volts;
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
            }
            None if na && rig_on => {
                ui.label(RichText::new(crate::i18n::tr("Poste : tension non disponible")).size(size * 0.85).color(theme::MUTED()))
                    .on_hover_text(crate::i18n::tr("Ce poste ne donne pas sa tension par le CAT (Icom, Yaesu FT-991/710/DX10/DX101 et rigctld le font)."));
            }
            None => {}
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
}

//! Trafic par le satellite géostationnaire QO-100 (Es'hail-2, 25,9° Est), transpondeur bande étroite :
//! montée 2400,000 – 2400,500 MHz, descente 10489,500 – 10490,000 MHz, non inversé.
//! Dans l'ADIF et pour LoTW, QO-100 n'est pas un mode mais une propagation : PROP_MODE = SAT, SAT_NAME = QO-100.
use super::{ex, theme, App};
use crate::db::Qso;
use eframe::egui::{self, RichText};

pub const NAME: &str = "QO-100";
/// Numéro NORAD d'Es'hail-2
pub const NORAD: u64 = 43700;
pub const UP: (f64, f64) = (2400.0, 2400.5);
/// Descente = montée + 8089,5 MHz
pub const SHIFT: f64 = 8089.5;
const LON: f64 = 25.9;

/// Transverters courants : (nom, décalage à ajouter à la fréquence du poste)
const CONVERTERS: &[(&str, f64)] = &[
    ("Aucun (saisie à la main)", 0.0),
    ("Émission 28 → 2400 MHz", 2372.0),
    ("Émission 144 → 2400 MHz", 2256.0),
    ("Émission 432 → 2400 MHz", 1968.0),
    ("Réception LNB 9750 (739 MHz)", 9750.0),
];

/// Plan de bande AMSAT-DL : (début, fin, usage), en kHz au-dessus de 2400,000 (ou de 10489,500)
const PLAN: &[(f64, f64, &str)] = &[
    (0.0, 5.0, "balise, ne pas émettre"),
    (5.0, 40.0, "CW"),
    (40.0, 80.0, "numérique étroit (500 Hz)"),
    (80.0, 150.0, "numérique (2,7 kHz)"),
    (150.0, 245.0, "BLU"),
    (245.0, 255.0, "balise, ne pas émettre"),
    (255.0, 350.0, "BLU"),
    (350.0, 357.5, "bulletins"),
    (357.5, 365.0, "urgence"),
    (365.0, 490.0, "tous modes, concours"),
    (490.0, 500.0, "balises, ne pas émettre"),
];

/// Fréquence de montée (MHz) d'après une fréquence de montée ou de descente
pub fn uplink(f: f64) -> Option<f64> {
    // arrondi au Hz : les bornes ne doivent pas dépendre des erreurs de calcul
    let r = |x: f64| (x * 1e6).round() / 1e6;
    [r(f), r(f - SHIFT)].into_iter().find(|x| (UP.0..=UP.1).contains(x))
}

/// Même chose, en acceptant aussi la fréquence du poste avant transverter
pub fn from_rig(f: f64, lo: f64) -> Option<f64> {
    uplink(f).or_else(|| uplink(f + lo).filter(|_| lo != 0.0))
}

/// Fréquence à donner au poste pour cette montée (transverter d'émission ou convertisseur de réception)
pub fn to_rig(up: f64, lo: f64) -> Option<f64> {
    let real = if lo > UP.1 { up + SHIFT } else { up };
    (lo != 0.0).then_some(real - lo).filter(|f| *f > 0.0)
}

pub fn segment(up: f64) -> &'static str {
    let k = (up - UP.0) * 1e3;
    PLAN.iter().find(|(a, b, _)| k >= *a - 1e-6 && k < *b - 1e-6).or(PLAN.last()).map(|x| x.2).unwrap_or("")
}

pub fn is(q: &Qso) -> bool {
    ex(q, "SAT_NAME").eq_ignore_ascii_case(NAME)
}

/// Complète un QSO fait par QO-100 : bande et fréquence de montée, descente, satellite
pub fn fill(q: &mut Qso, lo: f64) {
    q.extra.insert("PROP_MODE".into(), "SAT".into());
    q.extra.insert("SAT_NAME".into(), NAME.into());
    q.band = "13cm".into();
    q.extra.insert("BAND_RX".into(), "3cm".into());
    match from_rig(q.freq, lo) {
        Some(up) => {
            q.freq = up;
            q.extra.insert("FREQ_RX".into(), format!("{:.6}", up + SHIFT));
        }
        None => {
            q.freq = 0.0;
            q.extra.remove("FREQ_RX");
        }
    }
}

/// Le QSO n'est plus un QSO par satellite
pub fn clear(q: &mut Qso) {
    for k in ["PROP_MODE", "SAT_NAME", "FREQ_RX", "BAND_RX"] {
        q.extra.remove(k);
    }
}

/// Azimut et élévation (degrés) du satellite vu d'un lieu
pub fn look(lat: f64, lon: f64) -> (f64, f64) {
    let (la, d) = (lat.to_radians(), (LON - lon).to_radians());
    let az = d.sin().atan2(-la.sin() * d.cos()).to_degrees().rem_euclid(360.0);
    let c = la.cos() * d.cos();
    let el = (c - 6378.137 / 42164.0).atan2((1.0 - c * c).sqrt()).to_degrees();
    (az, el)
}

impl App {
    /// Trafic par QO-100 pour les prochains QSO (jamais gardé au redémarrage, pour ne pas marquer d'autres QSO par oubli)
    pub(crate) fn qo100_set(&mut self, on: bool) {
        self.qo100 = on;
        // la fréquence affichée est celle de l'autre trafic : reprise depuis le poste, sinon à saisir
        self.form.freq.clear();
        self.form.q.band = if on { "13cm".into() } else { String::new() };
        self.last_rig = None;
    }

    /// Fréquence tapée ou lue, telle qu'elle sera notée (MHz)
    pub(crate) fn qo100_info(&self, ui: &mut egui::Ui, size: f32) {
        info(ui, &self.form.freq, self.shared.settings().qo100_lo, size);
    }
}

/// Descente et segment du plan de bande, ou ce qui manque ; size = 0 : petit texte
fn info(ui: &mut egui::Ui, freq: &str, lo: f64, size: f32) {
    let (txt, col) = match super::parse_freq_input(freq).and_then(|f| from_rig(f, lo)) {
        Some(up) => {
            let seg = segment(up);
            let t = format!("Descente {} MHz · {seg}", format!("{:.4}", up + SHIFT).replace('.', crate::i18n::comma()));
            (t, if seg.ends_with("ne pas émettre") { theme::ORANGE() } else { theme::CYAN() })
        }
        None => ("Tapez la fréquence de montée (2400,…) ou de descente (10489,…), sinon le QSO est noté sans fréquence".into(), theme::ORANGE()),
    };
    let t = RichText::new(crate::i18n::tr(txt)).color(col);
    ui.add(egui::Label::new(if size > 0.0 { t.size(size) } else { t.small() }).wrap());
}

/// Ligne « Transmission » de la saisie : directe ou par QO-100. « on » : choix pour les prochains QSO, « lo » : transverter.
/// En modification, le choix ne porte que sur le QSO ouvert.
pub(crate) fn form_row(ui: &mut egui::Ui, f: &mut super::Form, on: &mut bool, lo: &mut f64, home: Option<(f64, f64)>) {
    let tr = crate::i18n::tr::<&str>;
    let was = if f.editing { is(&f.q) } else { *on };
    let mut now = was;
    ui.label(tr("Transmission"));
    ui.horizontal(|ui| {
        let cur = if now { NAME.to_string() } else { tr("Directe") };
        egui::ComboBox::from_id_salt("via").selected_text(cur).width(110.0).show_ui(ui, |ui| {
            ui.selectable_value(&mut now, false, tr("Directe"));
            ui.selectable_value(&mut now, true, NAME);
        });
        if was {
            ui.menu_button("⚙", |ui| menu(ui, lo, home)).response.on_hover_text(tr("Transverter et pointage de l'antenne"));
        }
    });
    ui.end_row();
    if now != was {
        if !f.editing {
            *on = now;
        } else if now {
            f.q.extra.insert("PROP_MODE".into(), "SAT".into());
            f.q.extra.insert("SAT_NAME".into(), NAME.into());
            f.q.band = "13cm".into();
        } else {
            clear(&mut f.q);
        }
    }
    if was {
        ui.label("");
        info(ui, &f.freq, *lo, 0.0);
        ui.end_row();
    }
}

fn menu(ui: &mut egui::Ui, lo: &mut f64, home: Option<(f64, f64)>) {
    let tr = crate::i18n::tr::<&str>;
    ui.set_min_width(330.0);
    ui.label(RichText::new(tr("Transverter relié au poste")).strong());
    for (n, v) in CONVERTERS {
        ui.radio_value(lo, *v, tr(n));
    }
    ui.horizontal(|ui| {
        ui.label(tr("Décalage ajouté à la fréquence du poste"));
        ui.add(egui::DragValue::new(lo).range(0.0..=10490.0).speed(0.001).max_decimals(6).suffix(" MHz"));
    });
    if let Some((la, lon)) = home {
        let (az, el) = look(la, lon);
        ui.separator();
        let t = if el > 0.0 {
            format!("Antenne vers QO-100 : azimut {az:.1}° (nord vrai), élévation {el:.1}°").replace('.', crate::i18n::comma())
        } else {
            "QO-100 est sous l'horizon depuis votre locator".into()
        };
        ui.label(tr(&t));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frequences() {
        assert_eq!(uplink(10489.680), Some(2400.18));
        assert_eq!(uplink(2400.18), Some(2400.18));
        assert_eq!((uplink(2400.0), uplink(10490.0)), (Some(2400.0), Some(2400.5)));
        assert_eq!((uplink(2400.6), uplink(14.2), uplink(0.0)), (None, None, None));
        // transverter 432 -> 2400 et LNB 9750
        assert_eq!(from_rig(432.18, 1968.0), Some(2400.18));
        assert_eq!(from_rig(739.68, 9750.0), Some(2400.18));
        assert_eq!(from_rig(432.18, 0.0), None);
        assert!((to_rig(2400.18, 1968.0).unwrap() - 432.18).abs() < 1e-6);
        assert!((to_rig(2400.18, 9750.0).unwrap() - 739.68).abs() < 1e-6);
        assert_eq!(to_rig(2400.18, 0.0), None);
        assert_eq!((segment(2400.18), segment(2400.02), segment(2400.25)), ("BLU", "CW", "balise, ne pas émettre"));
        assert_eq!((segment(2400.04), segment(2400.5)), ("numérique étroit (500 Hz)", "balises, ne pas émettre"));
    }

    #[test]
    fn adif() {
        let mut q = Qso { call: "F9DEMO".into(), mode: "SSB".into(), freq: 10489.68, band: "3cm".into(), ..Default::default() };
        fill(&mut q, 0.0);
        let t = crate::adif::export(&[q.clone()]).to_uppercase();
        for x in ["<PROP_MODE:3>SAT", "<SAT_NAME:6>QO-100", "<BAND:4>13CM", "<BAND_RX:3>3CM", "<FREQ:11>2400.180000", "<FREQ_RX:12>10489.680000", "<MODE:3>SSB"] {
            assert!(t.contains(x), "{x} absent de {t}");
        }
        // fréquence sans rapport (poste sur 20 m) : jamais notée comme fréquence de QO-100
        q.freq = 14.2;
        fill(&mut q, 0.0);
        assert!(q.freq == 0.0 && q.band == "13cm" && !q.extra.contains_key("FREQ_RX"));
        clear(&mut q);
        assert!(!is(&q) && q.extra.is_empty());
    }

    #[test]
    fn pointage() {
        // sous le satellite : au zénith ; Paris : sud-est, environ 30° d'élévation ; Brésil sud : sous l'horizon ou presque
        assert!(look(0.0, 25.9).1 > 89.0);
        let (az, el) = look(48.85, 2.35);
        assert!((az - 150.0).abs() < 2.0 && (el - 30.0).abs() < 2.5, "{az} {el}");
        assert!((look(-30.0, 25.9).0).min(360.0 - look(-30.0, 25.9).0) < 0.1);
        assert!(look(40.0, -100.0).1 < 0.0);
    }
}

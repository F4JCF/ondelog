//! Prévision de propagation HF simplifiée : pour un trajet (ma station -> un pays), une date et l'activité solaire,
//! estime heure par heure la MUF et la LUF du trajet et la probabilité d'ouverture de chaque bande.
//!
//! Ce n'est pas VOACAP : c'est un modèle d'ionosphère volontairement simple (couche F2 pilotée par la hauteur
//! du soleil aux points de réflexion, absorption de la couche D aux traversées), assez juste pour dire
//! « quelle bande, à quelle heure », pas pour calculer un rapport signal/bruit.
use crate::carte;
use crate::solar::sun_elevation;
use chrono::{DateTime, Duration, Utc};

/// Bandes étudiées : (nom, fréquence en MHz)
pub const BANDS: [(&str, f64); 11] = [
    ("160m", 1.85),
    ("80m", 3.65),
    ("60m", 5.36),
    ("40m", 7.1),
    ("30m", 10.12),
    ("20m", 14.15),
    ("17m", 18.1),
    ("15m", 21.2),
    ("12m", 24.9),
    ("10m", 28.5),
    ("6m", 50.2),
];

const EARTH: f64 = 6371.0;
/// hauteur de la couche F2 (km)
const HF2: f64 = 320.0;
/// angle de départ minimal d'une antenne courante (degrés)
const MIN_ELEV: f64 = 3.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Ssb,
    Cw,
    Digi,
}

impl Mode {
    pub fn name(self) -> &'static str {
        match self {
            Mode::Ssb => "Phonie (SSB)",
            Mode::Cw => "CW",
            Mode::Digi => "FT8 / numérique",
        }
    }
    /// les modes à faible débit passent un peu au-dessus de la MUF (diffusion) et bien plus bas que la LUF
    fn margins(self) -> (f64, f64) {
        match self {
            Mode::Ssb => (1.0, 1.0),
            Mode::Cw => (1.05, 0.8),
            Mode::Digi => (1.12, 0.6),
        }
    }
}

/// Résultat pour une heure
#[derive(Clone, Debug)]
pub struct Hour {
    pub t: DateTime<Utc>,
    pub muf: f64,
    pub luf: f64,
    /// probabilité d'ouverture de chaque bande de BANDS (0..1)
    pub p: [f64; 11],
}

#[derive(Clone, Debug)]
pub struct Forecast {
    pub dist_km: f64,
    pub azimuth: f64,
    pub hops: usize,
    pub hours: Vec<Hour>,
}

/// Nombre de taches solaires équivalent au flux solaire 10,7 cm (F = 63,7 + 0,728 R + 0,00089 R²)
pub fn ssn_from_sfi(sfi: f64) -> f64 {
    let (a, b, c) = (0.00089, 0.728, 63.7 - sfi);
    let d = b * b - 4.0 * a * c;
    if d <= 0.0 {
        return 0.0;
    }
    ((-b + d.sqrt()) / (2.0 * a)).clamp(0.0, 250.0)
}

/// Angle de départ (degrés) d'un bond de `l` km par la couche F2
fn hop_elevation(l: f64) -> f64 {
    let th = l / (2.0 * EARTH);
    ((th.cos() - EARTH / (EARTH + HF2)) / th.sin()).atan().to_degrees()
}

/// Facteur d'obliquité (sécante de l'angle d'incidence sur la couche) pour un bond de `l` km
fn obliquity(l: f64) -> f64 {
    let elev = hop_elevation(l.max(1.0)).to_radians();
    let sin_i = EARTH * elev.cos() / (EARTH + HF2);
    1.0 / (1.0 - sin_i * sin_i).max(1e-4).sqrt()
}

/// Nombre de bonds F2 nécessaires
pub fn hops_for(d: f64) -> usize {
    let mut n = 1;
    while hop_elevation(d / n as f64) < MIN_ELEV && n < 40 {
        n += 1;
    }
    n
}

/// Fréquence critique de la couche F2 (MHz) au point donné
pub fn fof2(lat: f64, lon: f64, t: DateTime<Utc>, ssn: f64) -> f64 {
    // l'ionisation suit le soleil avec un retard d'environ trois quarts d'heure
    let x = sun_elevation(lat, lon, t - Duration::minutes(45));
    // même un soleil bas (hiver) ionise fortement la couche F2 (« anomalie d'hiver »)
    let day = if x >= 0.0 {
        0.55 + 0.45 * x.to_radians().sin().powf(0.5)
    } else if x > -18.0 {
        0.55 * (x + 18.0) / 18.0
    } else {
        0.0
    };
    let noon = 6.0 + 0.07 * ssn;
    let night = 2.3 + 0.012 * ssn;
    let mut f = night + (noon - night) * day;
    // hautes latitudes : couche F2 plus faible
    let al = lat.abs();
    if al > 55.0 {
        f *= (1.0 - 0.012 * (al - 55.0)).max(0.65);
    }
    f
}

/// Pente de la courbe d'ouverture (variation d'un jour à l'autre, environ ±15 %)
fn logistic(x: f64) -> f64 {
    1.0 / (1.0 + (-x).exp())
}

/// Prévision sur 24 heures à partir de `start` (heures pleines UTC)
pub fn forecast(from: (f64, f64), to: (f64, f64), start: DateTime<Utc>, sfi: f64, k: f64, mode: Mode) -> Forecast {
    let ssn = ssn_from_sfi(sfi);
    let d = carte::distance_km(from, to).max(30.0);
    let hops = hops_for(d);
    let hop = d / hops as f64;
    let obl = obliquity(hop);
    // traversée oblique de la couche D (vers 90 km) : plus le départ est rasant, plus l'absorption est forte
    let d_sec = {
        let e = hop_elevation(hop).to_radians();
        let sin_i = EARTH * e.cos() / (EARTH + 90.0);
        1.0 / (1.0 - sin_i * sin_i).max(0.01).sqrt()
    };
    // points du trajet : milieux des bonds (réflexion F2) et extrémités des bonds (traversées de la couche D)
    let pts = carte::great_circle(from, to, 4 * hops);
    let at = |frac: f64| -> (f64, f64) {
        let i = ((pts.len() - 1) as f64 * frac).round() as usize;
        pts[i.min(pts.len() - 1)]
    };
    let mids: Vec<(f64, f64)> = (0..hops).map(|i| at((i as f64 + 0.5) / hops as f64)).collect();
    let feet: Vec<(f64, f64)> = (0..=hops).map(|i| at(i as f64 / hops as f64)).collect();
    let max_lat = pts.iter().map(|p| p.0.abs()).fold(0.0, f64::max);
    // orage magnétique : MUF en baisse, surtout sur les trajets qui passent près des pôles
    let storm = if k > 4.0 { (k - 4.0) * if max_lat > 55.0 { 0.1 } else { 0.05 } } else { 0.0 };
    let (mm, lm) = mode.margins();
    let hours = (0..24)
        .map(|h| {
            let t = start + Duration::hours(h);
            let muf = mids.iter().map(|&(la, lo)| fof2(la, lo, t, ssn) * obl).fold(f64::MAX, f64::min) * (1.0 - storm).max(0.5);
            // absorption D : chaque traversée de jour compte (deux par bond, en bout de bond)
            let a: f64 = feet
                .iter()
                .enumerate()
                .map(|(i, &(la, lo))| {
                    let w = if i == 0 || i == hops { 1.0 } else { 2.0 };
                    let e = sun_elevation(la, lo, t).max(0.0).to_radians().sin();
                    w * e.powf(0.75)
                })
                .sum::<f64>()
                * (1.0 + 0.0067 * ssn)
                * d_sec;
            let luf = (2.5 * a.sqrt()).max(1.2);
            let mut p = [0.0; 11];
            for (j, (_, f)) in BANDS.iter().enumerate() {
                let up = logistic((muf * mm - f) / (0.08 * muf));
                let low = logistic((f - luf * lm) / (0.12 * luf * lm));
                p[j] = up * low;
            }
            Hour { t, muf, luf, p }
        })
        .collect();
    Forecast { dist_km: d, azimuth: carte::bearing(from, to), hops, hours }
}

/// Créneaux (heures UTC de début et de fin, fin exclue) où la bande dépasse le seuil
pub fn windows(fc: &Forecast, band: usize, threshold: f64) -> Vec<(u32, u32)> {
    use chrono::Timelike;
    let mut out: Vec<(u32, u32)> = vec![];
    let mut cur: Option<u32> = None;
    for (i, h) in fc.hours.iter().enumerate() {
        let on = h.p[band] >= threshold;
        let hr = h.t.hour();
        match (on, cur) {
            (true, None) => cur = Some(hr),
            (false, Some(s)) => {
                out.push((s, hr));
                cur = None;
            }
            _ => {}
        }
        if i == fc.hours.len() - 1 {
            if let Some(s) = cur {
                out.push((s, (hr + 1) % 24));
            }
        }
    }
    // une ouverture à cheval sur minuit forme un seul créneau
    if out.len() > 1 && out[0].0 == fc.hours[0].t.hour() && out.last().map(|w| w.1) == Some(fc.hours[0].t.hour()) {
        let last = out.pop().unwrap();
        out[0].0 = last.0;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn band(b: &str) -> usize {
        BANDS.iter().position(|x| x.0 == b).unwrap()
    }

    #[test]
    fn geometrie_et_flux() {
        assert!((ssn_from_sfi(150.0) - 106.0).abs() < 5.0);
        assert_eq!(ssn_from_sfi(60.0), 0.0);
        assert_eq!(hops_for(1500.0), 1);
        assert_eq!(hops_for(6500.0), 2);
        assert!(hops_for(16000.0) >= 4);
        // bond de 3000 km : facteur M(3000)F2 classique autour de 3
        let m = obliquity(3000.0);
        assert!(m > 2.6 && m < 3.6, "{m}");
    }

    #[test]
    fn france_etats_unis_en_hiver() {
        let nice = (43.7, 7.3);
        let usa = (39.0, -95.0);
        let start = Utc.with_ymd_and_hms(2026, 12, 19, 0, 0, 0).unwrap();
        let fc = forecast(nice, usa, start, 150.0, 2.0, Mode::Ssb);
        let p = |h: usize, b: &str| fc.hours[h].p[band(b)];
        // l'après-midi européen : 20 m et 15 m ouverts vers les USA, 80 m fermé
        assert!(p(15, "20m") > 0.6, "20m 15h {}", p(15, "20m"));
        assert!(p(15, "15m") > 0.5, "15m 15h {}", p(15, "15m"));
        assert!(p(14, "80m") < 0.2);
        // la nuit : 40 m / 80 m ouverts, 15 m fermé
        assert!(p(3, "40m") > 0.6, "40m 3h {}", p(3, "40m"));
        assert!(p(3, "80m") > 0.4, "80m 3h {}", p(3, "80m"));
        assert!(p(3, "15m") < 0.1);
        // 6 m F2 : pas en ce moment
        assert!(fc.hours.iter().all(|h| h.p[band("6m")] < 0.3));
        let w = windows(&fc, band("20m"), 0.5);
        assert!(!w.is_empty());
    }

    #[test]
    fn creneau_a_cheval_sur_minuit() {
        let nice = (43.7, 7.3);
        let usa = (39.0, -95.0);
        let start = Utc.with_ymd_and_hms(2026, 12, 19, 0, 0, 0).unwrap();
        let fc = forecast(nice, usa, start, 150.0, 2.0, Mode::Ssb);
        let w = windows(&fc, band("40m"), 0.5);
        assert_eq!(w.len(), 1, "{w:?}");
        assert!(w[0].0 > w[0].1, "{w:?}");
    }
}

#[cfg(test)]
mod apercu {
    use super::*;
    use chrono::TimeZone;
    #[test]
    #[ignore]
    fn tableau() {
        let nice = (43.7, 7.3);
        for (name, to, sfi) in [("USA", (39.0, -95.0), 150.0), ("Japon", (36.0, 138.0), 150.0), ("VK", (-25.0, 134.0), 150.0), ("DL", (51.0, 10.0), 150.0), ("USA min", (39.0, -95.0), 70.0)] {
            let fc = forecast(nice, to, Utc.with_ymd_and_hms(2026, 12, 19, 0, 0, 0).unwrap(), sfi, 2.0, Mode::Ssb);
            println!("{name} {:.0} km {} bonds", fc.dist_km, fc.hops);
            for (j, (b, _)) in BANDS.iter().enumerate() {
                let s: String = fc.hours.iter().map(|h| if h.p[j] > 0.7 { '#' } else if h.p[j] > 0.35 { '+' } else { '.' }).collect();
                println!("{b:>5} {s}");
            }
            println!("  MUF {}", fc.hours.iter().map(|h| format!("{:.0}", h.muf)).collect::<Vec<_>>().join(" "));
        }
    }
}

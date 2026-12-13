//! Géographie de la carte : orthodromie, azimut, nuit et lever / coucher du soleil.
use chrono::{DateTime, Duration, Timelike, Utc};

const R_KM: f64 = 6371.0;

fn vec3(lat: f64, lon: f64) -> [f64; 3] {
    let (la, lo) = (lat.to_radians(), lon.to_radians());
    [la.cos() * lo.cos(), la.cos() * lo.sin(), la.sin()]
}

fn angle(a: (f64, f64), b: (f64, f64)) -> f64 {
    let (p1, p2) = (a.0.to_radians(), b.0.to_radians());
    let dl = (b.1 - a.1).to_radians();
    (p1.sin() * p2.sin() + p1.cos() * p2.cos() * dl.cos()).clamp(-1.0, 1.0).acos()
}

/// Distance orthodromique en km
pub fn distance_km(a: (f64, f64), b: (f64, f64)) -> f64 {
    angle(a, b) * R_KM
}

/// Azimut (degrés depuis le nord, sens horaire) de a vers b, par le chemin court
pub fn bearing(a: (f64, f64), b: (f64, f64)) -> f64 {
    let (p1, p2) = (a.0.to_radians(), b.0.to_radians());
    let dl = (b.1 - a.1).to_radians();
    let y = dl.sin() * p2.cos();
    let x = p1.cos() * p2.sin() - p1.sin() * p2.cos() * dl.cos();
    (y.atan2(x).to_degrees() + 360.0) % 360.0
}

/// Points de l'orthodromie de a vers b (n segments), longitudes ramenées dans [-180, 180]
pub fn great_circle(a: (f64, f64), b: (f64, f64), n: usize) -> Vec<(f64, f64)> {
    let d = angle(a, b);
    let (va, vb) = (vec3(a.0, a.1), vec3(b.0, b.1));
    if d < 1e-9 || (std::f64::consts::PI - d).abs() < 1e-9 {
        return vec![a, b];
    }
    (0..=n)
        .map(|i| {
            let f = i as f64 / n as f64;
            let (ka, kb) = (((1.0 - f) * d).sin() / d.sin(), (f * d).sin() / d.sin());
            let v: Vec<f64> = (0..3).map(|k| ka * va[k] + kb * vb[k]).collect();
            (v[2].atan2((v[0] * v[0] + v[1] * v[1]).sqrt()).to_degrees(), v[1].atan2(v[0]).to_degrees())
        })
        .collect()
}

/// Découpe une polyligne là où elle franchit l'antiméridien (saut de longitude de plus de 180°)
pub fn split_dateline(pts: &[(f64, f64)]) -> Vec<Vec<(f64, f64)>> {
    let mut out: Vec<Vec<(f64, f64)>> = vec![vec![]];
    for (i, &p) in pts.iter().enumerate() {
        if i > 0 && (p.1 - pts[i - 1].1).abs() > 180.0 {
            out.push(vec![]);
        }
        out.last_mut().unwrap().push(p);
    }
    out
}

/// Hauteur du soleil (degrés) connaissant le point subsolaire
pub fn elevation(sub: (f64, f64), lat: f64, lon: f64) -> f64 {
    90.0 - angle(sub, (lat, lon)).to_degrees()
}

/// Opacité (0..1) de l'ombre de la nuit selon la hauteur du soleil : nulle de jour,
/// croissante pendant les crépuscules civil, nautique et astronomique (jusqu'à -18°)
pub fn night_alpha(elev: f64) -> f32 {
    if elev > 0.0 {
        0.0
    } else {
        ((-elev / 18.0).min(1.0) as f32).powf(0.6)
    }
}

/// Lever et coucher du soleil (UTC) le jour de `t` au lieu donné ; None si jour ou nuit polaire
pub fn sun_times(lat: f64, lon: f64, t: DateTime<Utc>) -> (Option<DateTime<Utc>>, Option<DateTime<Utc>>) {
    let day = t.with_hour(0).and_then(|d| d.with_minute(0)).and_then(|d| d.with_second(0)).unwrap_or(t);
    let up = |m: i64| crate::solar::sun_elevation(lat, lon, day + Duration::minutes(m)) > -0.833;
    let (mut rise, mut set) = (None, None);
    let mut prev = up(0);
    for m in 1..=1440 {
        let cur = up(m);
        if cur && !prev && rise.is_none() {
            rise = Some(day + Duration::minutes(m));
        }
        if !cur && prev && set.is_none() {
            set = Some(day + Duration::minutes(m));
        }
        prev = cur;
    }
    (rise, set)
}

/// Couleur des points de la carte selon la bande
pub fn band_rgb(band: &str) -> [u8; 3] {
    match band.to_lowercase().as_str() {
        "160m" => [150, 90, 60],
        "80m" => [200, 60, 60],
        "60m" => [210, 90, 120],
        "40m" => [240, 140, 30],
        "30m" => [230, 200, 50],
        "20m" => [80, 210, 90],
        "17m" => [60, 200, 180],
        "15m" => [70, 170, 255],
        "12m" => [120, 120, 255],
        "10m" => [190, 110, 250],
        "6m" => [250, 110, 200],
        "4m" => [255, 160, 160],
        "2m" => [235, 235, 235],
        "70cm" => [170, 220, 255],
        _ => [180, 180, 180],
    }
}

pub const LEGEND: &[&str] = &["160m", "80m", "40m", "30m", "20m", "17m", "15m", "12m", "10m", "6m", "2m", "70cm"];

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn geographie() {
        let paris = (48.85, 2.35);
        let ny = (40.71, -74.0);
        assert!((distance_km(paris, ny) - 5837.0).abs() < 30.0);
        assert!((bearing(paris, ny) - 292.0).abs() < 2.0);
        let gc = great_circle(paris, ny, 50);
        assert_eq!(gc.len(), 51);
        assert!((gc[0].0 - paris.0).abs() < 1e-6 && (gc[50].1 - ny.1).abs() < 1e-6);
        // le chemin court Paris - New York passe au nord des deux villes
        assert!(gc[25].0 > 50.0);
        // franchissement de l'antiméridien (Japon - Hawaï)
        let p = great_circle((35.7, 139.7), (21.3, -157.8), 40);
        assert_eq!(split_dateline(&p).len(), 2);
        // soleil : à midi UTC à l'équinoxe, zénith vers 0° de longitude
        let t = DateTime::parse_from_rfc3339("2026-03-20T12:00:00Z").unwrap().with_timezone(&Utc);
        let s = crate::solar::subsolar(t);
        assert!(s.0.abs() < 1.0 && s.1.abs() < 3.0, "{s:?}");
        assert!(elevation(s, 0.0, 180.0) < -80.0);
        // Paris le 21 juin : lever vers 3 h 47 UTC, coucher vers 19 h 58 UTC
        let t = DateTime::parse_from_rfc3339("2026-06-21T10:00:00Z").unwrap().with_timezone(&Utc);
        let (r, c) = sun_times(paris.0, paris.1, t);
        let mn = |d: DateTime<Utc>| d.hour() as i64 * 60 + d.minute() as i64;
        assert!((mn(r.unwrap()) - 227).abs() < 10, "{r:?}");
        assert!((mn(c.unwrap()) - 1198).abs() < 10, "{c:?}");
        assert!(night_alpha(10.0) == 0.0 && night_alpha(-20.0) == 1.0);
    }

    #[test]
    fn positions_dxcc() {
        let f = crate::dxcc::lookup("F4JCF").unwrap();
        let (la, lo) = crate::dxcc::position(f.dxcc).unwrap();
        assert!((la - 46.0).abs() < 3.0 && (lo - 2.0).abs() < 3.0);
        let h = crate::dxcc::lookup("KH6ABC").unwrap();
        let (_, lo) = crate::dxcc::position(h.dxcc).unwrap();
        assert!(lo < -150.0);
    }
}

//! Données solaires et conditions de propagation HF (hamqsl.com, N0NBH), lues en arrière-plan.
use crate::shared::Shared;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

const URL: &str = "https://www.hamqsl.com/solarxml.php";
pub const BAND_GROUPS: [&str; 4] = ["80m-40m", "30m-20m", "17m-15m", "12m-10m"];

#[derive(Clone, Debug, Default)]
pub struct Solar {
    pub sfi: String,
    pub a: String,
    pub k: String,
    pub sn: String,
    pub xray: String,
    pub geomag: String,
    pub noise: String,
    pub updated: String,
    /// (groupe de bandes, "day"/"night") -> "Good" / "Fair" / "Poor"
    pub bands: BTreeMap<(String, String), String>,
    /// phénomènes VHF : (nom, lieu) -> état (« Band Closed », « 6m Es »…)
    pub vhf: BTreeMap<(String, String), String>,
}

fn tag(xml: &str, t: &str) -> String {
    let open = format!("<{t}>");
    let close = format!("</{t}>");
    xml.find(&open)
        .and_then(|i| {
            let s = i + open.len();
            xml[s..]
                .find(&close)
                .map(|j| xml[s..s + j].trim().to_string())
        })
        .unwrap_or_default()
}

fn attr(head: &str, name: &str) -> Option<String> {
    let k = format!("{name}=\"");
    let i = head.find(&k)? + k.len();
    let j = head[i..].find('"')?;
    Some(head[i..i + j].to_string())
}

pub fn parse(xml: &str) -> Option<Solar> {
    if !xml.contains("<solardata") {
        return None;
    }
    let mut s = Solar {
        sfi: tag(xml, "solarflux"),
        a: tag(xml, "aindex"),
        k: tag(xml, "kindex"),
        sn: tag(xml, "sunspots"),
        xray: tag(xml, "xray"),
        geomag: tag(xml, "geomagfield"),
        noise: tag(xml, "signalnoise"),
        updated: tag(xml, "updated"),
        bands: BTreeMap::new(),
        vhf: BTreeMap::new(),
    };
    let mut rest = xml;
    while let Some(i) = rest.find("<band ") {
        rest = &rest[i + 6..];
        let Some(gt) = rest.find('>') else { break };
        let head = &rest[..gt];
        let Some(end) = rest[gt..].find("</band>") else {
            break;
        };
        let val = rest[gt + 1..gt + end].trim().to_string();
        if let (Some(n), Some(t)) = (attr(head, "name"), attr(head, "time")) {
            s.bands.insert((n, t), val);
        }
        rest = &rest[gt + end..];
    }
    let mut rest = xml;
    while let Some(i) = rest.find("<phenomenon ") {
        rest = &rest[i + 12..];
        let Some(gt) = rest.find('>') else { break };
        let head = &rest[..gt];
        let Some(end) = rest[gt..].find("</phenomenon>") else {
            break;
        };
        let val = rest[gt + 1..gt + end].trim().to_string();
        if let (Some(n), Some(l)) = (attr(head, "name"), attr(head, "location")) {
            s.vhf.insert((n, l), val);
        }
        rest = &rest[gt + end..];
    }
    Some(s)
}

/// Alertes de propagation : (clé unique, texte). `prev` sert à repérer les bandes qui s'ouvrent.
pub fn alerts(s: &Solar, prev: Option<&Solar>, day: bool) -> Vec<(String, String)> {
    let mut out = vec![];
    for (loc, band) in [("europe_6m", "6 m"), ("europe_4m", "4 m"), ("europe", "2 m")] {
        let v = s.vhf.get(&("E-Skip".to_string(), loc.to_string())).cloned().unwrap_or_default();
        if !v.is_empty() && !v.to_lowercase().contains("closed") {
            out.push((format!("es-{loc}-{v}"), format!("Sporadique E en Europe sur {band} ({v})")));
        }
    }
    let au = s.vhf.get(&("vhf-aurora".to_string(), "northern_hemi".to_string())).cloned().unwrap_or_default();
    if !au.is_empty() && !au.to_lowercase().contains("closed") {
        out.push((format!("aurora-{au}"), format!("Aurore possible en VHF ({au})")));
    }
    let k: f32 = s.k.trim().parse().unwrap_or(0.0);
    if k >= 5.0 {
        out.push((format!("storm-{}", k as i32), format!("Orage magnétique (indice K {k}) : HF perturbées, aurore possible")));
    }
    if let Some(p) = prev {
        let t = if day { "day" } else { "night" };
        for g in BAND_GROUPS {
            let key = (g.to_string(), t.to_string());
            let (a, b) = (p.bands.get(&key).cloned().unwrap_or_default(), s.bands.get(&key).cloned().unwrap_or_default());
            if b == "Good" && a != "Good" && !a.is_empty() {
                out.push((format!("open-{g}-{t}-{}", s.updated), format!("Bandes {g} : propagation devenue bonne")));
            }
        }
    }
    out
}

pub fn fr_cond(c: &str) -> &str {
    match c {
        "Good" => "bonne",
        "Fair" => "moyenne",
        "Poor" => "mauvaise",
        x => x,
    }
}

fn cache_path() -> std::path::PathBuf {
    crate::settings::data_dir().join("solar.xml")
}

/// Rafraîchit toutes les 30 minutes ; la dernière réponse est gardée sur disque pour un démarrage hors ligne.
pub fn start(sh: Arc<Shared>) {
    std::thread::spawn(move || {
        if let Some(s) = std::fs::read_to_string(cache_path())
            .ok()
            .and_then(|x| parse(&x))
        {
            sh.status(|st| st.solar = Some(s));
        }
        let agent = ureq::AgentBuilder::new()
            .timeout(Duration::from_secs(15))
            .user_agent(crate::lookup::AGENT)
            .build();
        loop {
            match agent
                .get(URL)
                .call()
                .map_err(|e| e.to_string())
                .and_then(|r| r.into_string().map_err(|e| e.to_string()))
            {
                Ok(body) => match parse(&body) {
                    Some(s) => {
                        let _ = std::fs::write(cache_path(), &body);
                        sh.status(|st| {
                            st.solar = Some(s);
                            st.solar_msg.clear();
                        });
                    }
                    None => sh.status(|st| st.solar_msg = "réponse hamqsl.com illisible".into()),
                },
                Err(e) => sh.status(|st| st.solar_msg = format!("hamqsl.com inaccessible : {e}")),
            }
            let wait = if sh.status.lock().unwrap().solar_msg.is_empty() {
                30 * 60
            } else {
                5 * 60
            };
            std::thread::sleep(Duration::from_secs(wait));
        }
    });
}

/// Locator Maidenhead (4 ou 6 caractères) -> (latitude, longitude) du centre du carré
pub fn grid_to_latlon(g: &str) -> Option<(f64, f64)> {
    let g: Vec<char> = g.trim().to_uppercase().chars().collect();
    if g.len() < 4 {
        return None;
    }
    let a = |c: char, base: char| (c as i32 - base as i32) as f64;
    if !('A'..='R').contains(&g[0])
        || !('A'..='R').contains(&g[1])
        || !g[2].is_ascii_digit()
        || !g[3].is_ascii_digit()
    {
        return None;
    }
    let mut lon = a(g[0], 'A') * 20.0 - 180.0 + a(g[2], '0') * 2.0;
    let mut lat = a(g[1], 'A') * 10.0 - 90.0 + a(g[3], '0');
    if g.len() >= 6 && ('A'..='X').contains(&g[4]) && ('A'..='X').contains(&g[5]) {
        lon += a(g[4], 'A') * (2.0 / 24.0) + 1.0 / 24.0;
        lat += a(g[5], 'A') * (1.0 / 24.0) + 0.5 / 24.0;
    } else {
        lon += 1.0;
        lat += 0.5;
    }
    Some((lat, lon))
}

/// Point subsolaire (latitude, longitude en degrés) : là où le soleil est au zénith
pub fn subsolar(t: chrono::DateTime<chrono::Utc>) -> (f64, f64) {
    use chrono::{Datelike, Timelike};
    let doy = t.ordinal() as f64;
    let hours = t.hour() as f64 + t.minute() as f64 / 60.0 + t.second() as f64 / 3600.0;
    let g = 2.0 * std::f64::consts::PI / 365.0 * (doy - 1.0 + (hours - 12.0) / 24.0);
    let decl = 0.006918 - 0.399912 * g.cos() + 0.070257 * g.sin() - 0.006758 * (2.0 * g).cos()
        + 0.000907 * (2.0 * g).sin()
        - 0.002697 * (3.0 * g).cos()
        + 0.00148 * (3.0 * g).sin();
    let eqt = 229.18
        * (0.000075 + 0.001868 * g.cos()
            - 0.032077 * g.sin()
            - 0.014615 * (2.0 * g).cos()
            - 0.040849 * (2.0 * g).sin());
    let mut lon = (720.0 - hours * 60.0 - eqt) / 4.0;
    while lon > 180.0 {
        lon -= 360.0;
    }
    while lon < -180.0 {
        lon += 360.0;
    }
    (decl.to_degrees(), lon)
}

/// Hauteur du soleil (degrés) au lieu donné, à l'instant donné (précision ~1°, suffisante pour jour/nuit)
pub fn sun_elevation(lat: f64, lon: f64, t: chrono::DateTime<chrono::Utc>) -> f64 {
    use chrono::{Datelike, Timelike};
    let doy = t.ordinal() as f64;
    let hours = t.hour() as f64 + t.minute() as f64 / 60.0;
    let g = 2.0 * std::f64::consts::PI / 365.0 * (doy - 1.0 + (hours - 12.0) / 24.0);
    let decl = 0.006918 - 0.399912 * g.cos() + 0.070257 * g.sin() - 0.006758 * (2.0 * g).cos()
        + 0.000907 * (2.0 * g).sin()
        - 0.002697 * (3.0 * g).cos()
        + 0.00148 * (3.0 * g).sin();
    let eqt = 229.18
        * (0.000075 + 0.001868 * g.cos()
            - 0.032077 * g.sin()
            - 0.014615 * (2.0 * g).cos()
            - 0.040849 * (2.0 * g).sin());
    let tst = hours * 60.0 + eqt + 4.0 * lon;
    let ha = (tst / 4.0 - 180.0).to_radians();
    let la = lat.to_radians();
    (la.sin() * decl.sin() + la.cos() * decl.cos() * ha.cos())
        .asin()
        .to_degrees()
}

/// Jour au locator donné ; sans locator, de 7 h à 19 h heure locale.
pub fn is_day(grid: &str) -> bool {
    match grid_to_latlon(grid) {
        Some((la, lo)) => sun_elevation(la, lo, chrono::Utc::now()) > -0.833,
        None => {
            use chrono::Timelike;
            (7..19).contains(&chrono::Local::now().hour())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn alertes() {
        let x = r#"<solar><solardata><solarflux>150</solarflux><kindex>6</kindex><updated>x</updated>
<calculatedconditions><band name="80m-40m" time="day">Poor</band><band name="30m-20m" time="day">Good</band></calculatedconditions>
<calculatedvhfconditions><phenomenon name="vhf-aurora" location="northern_hemi">Band Closed</phenomenon>
<phenomenon name="E-Skip" location="europe_6m">50MHz ES</phenomenon><phenomenon name="E-Skip" location="europe">Band Closed</phenomenon></calculatedvhfconditions></solardata></solar>"#;
        let s = parse(x).unwrap();
        assert_eq!(s.vhf.len(), 3);
        let mut p = s.clone();
        p.bands.insert(("30m-20m".into(), "day".into()), "Fair".into());
        let a = alerts(&s, Some(&p), true);
        let t: Vec<&str> = a.iter().map(|x| x.1.as_str()).collect();
        assert!(t.contains(&"Sporadique E en Europe sur 6 m (50MHz ES)"), "{t:?}");
        assert!(t.iter().any(|x| x.starts_with("Orage magnétique")));
        assert!(t.contains(&"Bandes 30m-20m : propagation devenue bonne"));
        assert_eq!(a.len(), 3);
    }

    #[test]
    fn parse_and_sun() {
        let xml = r#"<?xml version="1.0"?><solar><solardata><source url="x">N0NBH</source>
<updated> 12 Dec 2026 2140 GMT</updated><solarflux>106</solarflux><aindex> 8</aindex><kindex>1</kindex>
<xray>B6.4</xray><sunspots>53</sunspots><geomagfield>QUIET</geomagfield><signalnoise>S0-S1</signalnoise>
<calculatedconditions><band name="80m-40m" time="day">Fair</band><band name="30m-20m" time="day">Good</band>
<band name="80m-40m" time="night">Good</band></calculatedconditions></solardata></solar>"#;
        let s = parse(xml).unwrap();
        assert_eq!(
            (s.sfi.as_str(), s.a.as_str(), s.k.as_str(), s.sn.as_str()),
            ("106", "8", "1", "53")
        );
        assert_eq!(
            s.bands[&("80m-40m".to_string(), "night".to_string())],
            "Good"
        );
        assert_eq!(s.bands.len(), 3);
        let (la, lo) = grid_to_latlon("JN33mo").unwrap();
        assert!(
            (la - 43.6).abs() < 0.1 && (lo - 7.04).abs() < 0.1,
            "{la} {lo}"
        );
        use chrono::TimeZone;
        // Nice, midi UTC en décembre : jour ; 22 h UTC : nuit
        assert!(
            sun_elevation(
                la,
                lo,
                chrono::Utc
                    .with_ymd_and_hms(2026, 12, 12, 12, 0, 0)
                    .unwrap()
            ) > 15.0
        );
        assert!(
            sun_elevation(
                la,
                lo,
                chrono::Utc
                    .with_ymd_and_hms(2026, 12, 12, 22, 0, 0)
                    .unwrap()
            ) < -20.0
        );
    }
}

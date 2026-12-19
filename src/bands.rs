/// (bande ADIF, fréquence min MHz, fréquence max MHz)
pub const BANDS: &[(&str, f64, f64)] = &[
    ("2190m", 0.1357, 0.1378),
    ("630m", 0.472, 0.479),
    ("160m", 1.8, 2.0),
    ("80m", 3.5, 4.0),
    ("60m", 5.06, 5.45),
    ("40m", 7.0, 7.3),
    ("30m", 10.1, 10.15),
    ("20m", 14.0, 14.35),
    ("17m", 18.068, 18.168),
    ("15m", 21.0, 21.45),
    ("12m", 24.89, 24.99),
    ("10m", 28.0, 29.7),
    ("6m", 50.0, 54.0),
    ("4m", 70.0, 71.0),
    ("2m", 144.0, 148.0),
    ("1.25m", 222.0, 225.0),
    ("70cm", 420.0, 450.0),
    ("33cm", 902.0, 928.0),
    ("23cm", 1240.0, 1300.0),
    ("13cm", 2300.0, 2450.0),
    ("3cm", 10000.0, 10500.0),
];

pub const MODES: &[&str] = &[
    "SSB",
    "CW",
    "FM",
    "AM",
    "FT8",
    "FT4",
    "RTTY",
    "PSK",
    "JT65",
    "MFSK",
    "OLIVIA",
    "SSTV",
    "DIGITALVOICE",
    "C4FM",
    "JS8",
    "VARA HF",
    "VARA FM 1200",
    "VARA FM 9600",
    "VARA SATELLITE",
];

pub fn band_for(freq_mhz: f64) -> Option<&'static str> {
    BANDS
        .iter()
        .find(|(_, lo, hi)| freq_mhz >= *lo && freq_mhz <= *hi)
        .map(|(b, _, _)| *b)
}

pub fn default_rst(mode: &str) -> &'static str {
    match mode {
        "CW" | "RTTY" | "PSK" => "599",
        "FT8" | "FT4" | "JT65" | "MFSK" | "JS8" | "OLIVIA" => "-10",
        m if m.starts_with("VARA") => "",
        _ => "59",
    }
}

/// Convertit un mode Hamlib en mode ADIF
pub fn hamlib_mode(m: &str) -> &'static str {
    match m {
        "USB" | "LSB" => "SSB",
        "PKTUSB" | "PKTLSB" => "FT8",
        "CW" | "CWR" => "CW",
        "FM" | "WFM" | "PKTFM" => "FM",
        "AM" | "PKTAM" => "AM",
        "C4FM" => "C4FM",
        "RTTY" | "RTTYR" => "RTTY",
        _ => "SSB",
    }
}

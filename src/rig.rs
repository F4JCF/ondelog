//! Lecture fréquence / mode du poste via Hamlib rigctld (protocole TCP texte).
use crate::shared::Shared;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpStream;
use std::sync::Arc;
use std::time::Duration;

fn query(r: &mut BufReader<TcpStream>, w: &mut TcpStream, cmd: &str, lines: usize) -> std::io::Result<Vec<String>> {
    w.write_all(format!("{cmd}\n").as_bytes())?;
    let mut out = vec![];
    for _ in 0..lines {
        let mut l = String::new();
        r.read_line(&mut l)?;
        out.push(l.trim().to_string());
    }
    Ok(out)
}

pub fn start(sh: Arc<Shared>) {
    std::thread::spawn(move || loop {
        let cfg = sh.settings();
        if !cfg.rig_enabled {
            sh.status.lock().unwrap().rig = None;
            std::thread::sleep(Duration::from_secs(1));
            continue;
        }
        let addr = format!("{}:{}", cfg.rig_host.trim(), cfg.rig_port);
        let conn = addr
            .parse()
            .map_err(|_| std::io::Error::other("adresse invalide"))
            .and_then(|a| TcpStream::connect_timeout(&a, Duration::from_secs(2)));
        match conn {
            Ok(s) => {
                let _ = s.set_read_timeout(Some(Duration::from_secs(2)));
                let mut w = s.try_clone().unwrap();
                let mut r = BufReader::new(s);
                sh.status(|st| st.rig_msg = format!("Poste connecté ({addr})"));
                loop {
                    let cfg2 = sh.settings();
                    if !cfg2.rig_enabled {
                        break;
                    }
                    let f = query(&mut r, &mut w, "f", 1);
                    let m = query(&mut r, &mut w, "m", 2);
                    match (f, m) {
                        (Ok(f), Ok(m)) => {
                            let hz: f64 = f[0].parse().unwrap_or(0.0);
                            let new = Some((hz / 1e6, m[0].clone()));
                            let mut st = sh.status.lock().unwrap();
                            if st.rig != new {
                                st.rig = new;
                                sh.ctx.request_repaint();
                            }
                        }
                        _ => break,
                    }
                    std::thread::sleep(Duration::from_millis(500));
                }
                sh.status(|st| {
                    st.rig = None;
                    st.rig_msg = "Poste déconnecté".into()
                });
            }
            Err(e) => {
                sh.status(|st| st.rig_msg = format!("rigctld injoignable ({addr}) : {e}"));
                std::thread::sleep(Duration::from_secs(5));
            }
        }
    });
}

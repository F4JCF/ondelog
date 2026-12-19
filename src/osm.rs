//! Carte OpenStreetMap déplaçable (tuiles en cache dans data_dir/cartes, téléchargées en tâche de fond).
use eframe::egui::{self, Color32, ColorImage, Pos2, Rect, Response, Sense, TextureHandle, Vec2};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const TILE: f64 = 256.0;
pub const ZMIN: u32 = 3;
pub const ZMAX: u32 = 17;

type Key = (u32, u32, u32);

enum Tile {
    Pending,
    Ready(TextureHandle),
    Failed(Instant),
}

pub struct OsmView {
    pub z: u32,
    /// centre (lat, lon)
    pub center: (f64, f64),
    tiles: HashMap<Key, Tile>,
    queue: Arc<Mutex<Vec<Key>>>,
    done: Arc<Mutex<Vec<(Key, Option<ColorImage>)>>>,
    worker: Arc<AtomicBool>,
    scroll: f32,
    pub offline: bool,
}

impl OsmView {
    pub fn new(z: u32, center: (f64, f64)) -> OsmView {
        OsmView { z, center, tiles: HashMap::new(), queue: Default::default(), done: Default::default(), worker: Default::default(), scroll: 0.0, offline: false }
    }
}

/// Coordonnées « monde » en pixels au zoom z (Mercator)
pub fn world_px(lat: f64, lon: f64, z: u32) -> (f64, f64) {
    let n = TILE * 2f64.powi(z as i32);
    let lat = lat.clamp(-85.0, 85.0).to_radians();
    let x = (lon + 180.0) / 360.0 * n;
    let y = (1.0 - (lat.tan() + 1.0 / lat.cos()).ln() / std::f64::consts::PI) / 2.0 * n;
    (x, y)
}

pub fn latlon_of(x: f64, y: f64, z: u32) -> (f64, f64) {
    let n = TILE * 2f64.powi(z as i32);
    let lon = x / n * 360.0 - 180.0;
    let lat = (std::f64::consts::PI * (1.0 - 2.0 * y / n)).sinh().atan().to_degrees();
    (lat, lon)
}

pub struct MapProj {
    pub rect: Rect,
    z: u32,
    cx: f64,
    cy: f64,
}

impl MapProj {
    pub fn pos(&self, lat: f64, lon: f64) -> Pos2 {
        let (x, y) = world_px(lat, lon, self.z);
        let n = TILE * 2f64.powi(self.z as i32);
        // le point le plus proche du centre parmi ses copies (ligne de changement de date)
        let mut dx = x - self.cx;
        if dx > n / 2.0 {
            dx -= n;
        } else if dx < -n / 2.0 {
            dx += n;
        }
        Pos2::new(self.rect.center().x + dx as f32, self.rect.center().y + (y - self.cy) as f32)
    }
    /// mètres par pixel au centre
    pub fn m_per_px(&self) -> f64 {
        let (lat, _) = latlon_of(self.cx, self.cy, self.z);
        156_543.03 * lat.to_radians().cos() / 2f64.powi(self.z as i32)
    }
}

fn cache_file(k: Key) -> std::path::PathBuf {
    let d = crate::settings::data_dir().join("cartes");
    let _ = std::fs::create_dir_all(&d);
    d.join(format!("{}_{}_{}.png", k.0, k.1, k.2))
}

fn load(k: Key, agent: &ureq::Agent) -> Option<ColorImage> {
    let f = cache_file(k);
    let bytes = match std::fs::read(&f) {
        Ok(b) => b,
        Err(_) => {
            let url = format!("https://tile.openstreetmap.org/{}/{}/{}.png", k.0, k.1, k.2);
            let r = agent.get(&url).call().ok()?;
            let mut b = vec![];
            std::io::Read::read_to_end(&mut r.into_reader(), &mut b).ok()?;
            let _ = std::fs::write(&f, &b);
            b
        }
    };
    let img = image::load_from_memory(&bytes).ok()?.to_rgba8();
    Some(ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw()))
}

impl OsmView {
    fn spawn_worker(&self, ctx: &egui::Context) {
        if self.worker.swap(true, Ordering::SeqCst) {
            return;
        }
        let (q, done, w, ctx) = (self.queue.clone(), self.done.clone(), self.worker.clone(), ctx.clone());
        std::thread::spawn(move || {
            let agent = ureq::AgentBuilder::new()
                .timeout(Duration::from_secs(15))
                .user_agent(&format!("OndeLog/{} (logiciel de log radioamateur)", env!("CARGO_PKG_VERSION")))
                .build();
            let mut idle = Instant::now();
            loop {
                // la plus récente d'abord : celles de la vue actuelle
                let k = q.lock().unwrap().pop();
                match k {
                    Some(k) => {
                        let img = load(k, &agent);
                        done.lock().unwrap().push((k, img));
                        ctx.request_repaint();
                        idle = Instant::now();
                    }
                    None => {
                        if idle.elapsed() > Duration::from_secs(30) {
                            break;
                        }
                        std::thread::sleep(Duration::from_millis(80));
                    }
                }
            }
            w.store(false, Ordering::SeqCst);
        });
    }

    /// Dessine la carte ; renvoie la réponse (clics) et la projection pour placer des points
    pub fn show(&mut self, ui: &mut egui::Ui, size: Vec2) -> (Response, MapProj) {
        let (resp, painter) = ui.allocate_painter(size, Sense::click_and_drag());
        let r = resp.rect;
        let (mut cx, mut cy) = world_px(self.center.0, self.center.1, self.z);
        if resp.dragged() {
            let d = resp.drag_delta();
            cx -= d.x as f64;
            cy -= d.y as f64;
        }
        if resp.hovered() {
            self.scroll += ui.input(|i| i.smooth_scroll_delta.y);
            let step = if self.scroll > 60.0 {
                1i32
            } else if self.scroll < -60.0 {
                -1
            } else {
                0
            };
            if step != 0 {
                self.scroll = 0.0;
                let nz = (self.z as i32 + step).clamp(ZMIN as i32, ZMAX as i32) as u32;
                if nz != self.z {
                    // le point sous la souris reste en place
                    let hp = resp.hover_pos().unwrap_or(r.center());
                    let (ox, oy) = ((hp.x - r.center().x) as f64, (hp.y - r.center().y) as f64);
                    let f = 2f64.powi(nz as i32 - self.z as i32);
                    cx = (cx + ox) * f - ox;
                    cy = (cy + oy) * f - oy;
                    self.z = nz;
                }
            }
        }
        let n = TILE * 2f64.powi(self.z as i32);
        cy = cy.clamp((r.height() as f64 / 2.0).min(n / 2.0), (n - r.height() as f64 / 2.0).max(n / 2.0));
        cx = cx.rem_euclid(n);
        self.center = latlon_of(cx, cy, self.z);
        // réception des tuiles chargées
        for (k, img) in std::mem::take(&mut *self.done.lock().unwrap()) {
            let t = match img {
                Some(i) => Tile::Ready(ui.ctx().load_texture(format!("osm{}_{}_{}", k.0, k.1, k.2), i, egui::TextureOptions::LINEAR)),
                None => Tile::Failed(Instant::now()),
            };
            self.tiles.insert(k, t);
        }
        painter.rect_filled(r, 0.0, Color32::from_rgb(170, 200, 220));
        let tiles_n = 1i64 << self.z;
        let x0 = ((cx - r.width() as f64 / 2.0) / TILE).floor() as i64;
        let x1 = ((cx + r.width() as f64 / 2.0) / TILE).floor() as i64;
        let y0 = (((cy - r.height() as f64 / 2.0) / TILE).floor() as i64).max(0);
        let y1 = (((cy + r.height() as f64 / 2.0) / TILE).floor() as i64).min(tiles_n - 1);
        let mut want = vec![];
        let mut failed = 0;
        let mut shown = 0;
        for ty in y0..=y1 {
            for tx in x0..=x1 {
                let k = (self.z, tx.rem_euclid(tiles_n) as u32, ty as u32);
                let p = Pos2::new(r.center().x + (tx as f64 * TILE - cx) as f32, r.center().y + (ty as f64 * TILE - cy) as f32);
                let tr = Rect::from_min_size(p, Vec2::splat(TILE as f32));
                shown += 1;
                match self.tiles.get(&k) {
                    Some(Tile::Ready(t)) => {
                        painter.image(t.id(), tr, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
                    }
                    Some(Tile::Pending) => {}
                    Some(Tile::Failed(at)) => {
                        failed += 1;
                        if at.elapsed() > Duration::from_secs(120) {
                            want.push(k);
                        }
                    }
                    None => want.push(k),
                }
            }
        }
        self.offline = shown > 0 && failed == shown;
        if !want.is_empty() {
            let mut q = self.queue.lock().unwrap();
            for k in want {
                self.tiles.insert(k, Tile::Pending);
                q.push(k);
            }
            drop(q);
            self.spawn_worker(ui.ctx());
        }
        // mémoire : on oublie les tuiles des autres zooms
        if self.tiles.len() > 600 {
            let z = self.z;
            self.tiles.retain(|k, _| k.0 == z);
            self.queue.lock().unwrap().retain(|k| k.0 == z);
        }
        painter.text(r.right_bottom() + Vec2::new(-4.0, -3.0), egui::Align2::RIGHT_BOTTOM, "© OpenStreetMap", egui::FontId::proportional(10.0), Color32::from_gray(60));
        if self.offline {
            painter.text(r.center_top() + Vec2::new(0.0, 14.0), egui::Align2::CENTER_TOP, crate::i18n::tr("Fond de carte indisponible (pas d'accès à OpenStreetMap)"), egui::FontId::proportional(13.0), Color32::from_gray(40));
        }
        (resp, MapProj { rect: r, z: self.z, cx, cy })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mercator_aller_retour() {
        let (x, y) = world_px(48.85, 2.35, 12);
        let (la, lo) = latlon_of(x, y, 12);
        assert!((la - 48.85).abs() < 1e-9 && (lo - 2.35).abs() < 1e-9);
        // même convention que prep.rs : tuile 2074 / 1409 pour Paris au zoom 12
        assert_eq!(((x / 256.0) as u32, (y / 256.0) as u32), (2074, 1409));
    }
}

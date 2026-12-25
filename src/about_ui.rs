//! Fenêtre « À propos d'OndeLog » : licence du logiciel (GPL) et licences de tout ce qu'il contient.
//! Les textes sont dans l'exécutable : OndeLog.exe téléchargé seul les donne aussi.
use super::*;

pub const GPL: &str = include_str!("../LICENSE");
pub const TIERS: &str = include_str!("../THIRD_PARTY_LICENSES.md");

#[derive(Clone, Copy, PartialEq, Default)]
enum Tab {
    #[default]
    Gpl,
    Donnees,
    Biblio,
}

#[derive(Default)]
pub struct AboutUi {
    tab: Tab,
    search: String,
}

/// Une licence et les bibliothèques Rust qui l'utilisent
struct Bloc {
    nom: &'static str,
    /// « crate version, crate version… »
    crates: &'static str,
    texte: &'static str,
}

struct Tiers {
    /// Données, polices, bibliothèques C (partie écrite à la main dans tools/about.hbs)
    donnees: &'static str,
    blocs: Vec<Bloc>,
}

fn tiers() -> &'static Tiers {
    static T: std::sync::OnceLock<Tiers> = std::sync::OnceLock::new();
    T.get_or_init(|| {
        let sep = "-".repeat(72);
        let (donnees, rust) = TIERS.split_once("\n## Bibliothèques Rust").unwrap_or((TIERS, ""));
        let mut parts = vec![];
        let mut start = 0;
        let mut pos = 0;
        for l in rust.split_inclusive('\n') {
            if l.trim_end() == sep {
                parts.push(&rust[start..pos]);
                start = pos + l.len();
            }
            pos += l.len();
        }
        parts.push(&rust[start..]);
        let mut blocs: Vec<Bloc> = parts.into_iter().skip(1).filter_map(bloc).filter(|b| !b.crates.starts_with("ondelog ")).collect();
        blocs.sort_by_key(|b| b.crates.to_lowercase());
        Tiers { donnees, blocs }
    })
}

fn bloc(s: &'static str) -> Option<Bloc> {
    let (nom, s) = s.trim_start().strip_prefix("### ")?.split_once('\n')?;
    let (crates, s) = s.trim_start().strip_prefix("Utilisée par : ")?.split_once('\n')?;
    let texte = s.trim().trim_start_matches("```").trim_end_matches("```").trim_matches(['\r', '\n']);
    Some(Bloc { nom: nom.trim(), crates: crates.trim(), texte })
}

/// Titre d'une ligne : les trois premières bibliothèques, puis le nombre des autres
fn titre(b: &Bloc) -> String {
    let v: Vec<&str> = b.crates.split(", ").collect();
    let plus = if v.len() > 3 { format!(" (+{})", v.len() - 3) } else { String::new() };
    format!("{}{plus} — {}", v[..v.len().min(3)].join(", "), b.nom)
}

fn texte(ui: &mut egui::Ui, t: &str) {
    ui.label(RichText::new(t).monospace().size(11.0));
}

impl App {
    pub(crate) fn about_window(&mut self, ctx: &egui::Context) {
        if !self.about_win {
            return;
        }
        let mut open = true;
        egui::Window::new(i18n::tr("À propos d'OndeLog")).open(&mut open).collapsible(false).default_size([740.0, 560.0]).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.add(egui::Image::new(egui::load::SizedTexture::new(self.logo.id(), egui::vec2(96.0, 96.0))));
                ui.add_space(8.0);
                ui.vertical(|ui| {
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("OndeLog").strong().size(26.0).color(theme::CYAN()));
                        ui.label(RichText::new(i18n::tr(format!("version {}", updater::VERSION))).color(theme::MUTED()));
                    });
                    ui.label(i18n::tr("Carnet de trafic radioamateur — F4JCF"));
                    ui.label(RichText::new("© 2026 F4JCF").color(theme::MUTED()));
                    ui.hyperlink_to("github.com/F4JCF/ondelog", "https://github.com/F4JCF/ondelog");
                });
            });
            ui.add_space(6.0);
            ui.label(i18n::tr("Logiciel libre sous licence GNU GPL version 3 ou ultérieure : vous pouvez l'utiliser, le copier, le modifier et le redistribuer selon ses termes. Il est fourni sans aucune garantie."));
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                ui.selectable_value(&mut self.about.tab, Tab::Gpl, i18n::tr("Licence d'OndeLog (GPL)"));
                ui.selectable_value(&mut self.about.tab, Tab::Donnees, i18n::tr("Données, polices, FT8"));
                ui.selectable_value(&mut self.about.tab, Tab::Biblio, i18n::tr("Bibliothèques Rust"));
                if ui.button(i18n::tr("Enregistrer les licences…")).clicked() {
                    self.save_licences();
                }
            });
            if self.about.tab == Tab::Biblio {
                ui.horizontal(|ui| {
                    ui.label(i18n::tr("Rechercher"));
                    ui.add(egui::TextEdit::singleline(&mut self.about.search).hint_text("rusqlite, MIT…").desired_width(220.0));
                });
            }
            ui.add_space(4.0);
            let tab = self.about.tab;
            egui::ScrollArea::vertical().id_salt(("licences", tab as u8)).max_height(340.0).auto_shrink([false, false]).show(ui, |ui| match tab {
                Tab::Gpl => texte(ui, GPL),
                Tab::Donnees => texte(ui, tiers().donnees),
                Tab::Biblio => {
                    let cherche = self.about.search.trim().to_lowercase();
                    let mut vu = false;
                    for (n, b) in tiers().blocs.iter().enumerate() {
                        if !cherche.is_empty() && !b.crates.to_lowercase().contains(&cherche) && !b.nom.to_lowercase().contains(&cherche) {
                            continue;
                        }
                        vu = true;
                        egui::CollapsingHeader::new(titre(b)).id_salt(("licence", n)).show(ui, |ui| {
                            ui.label(RichText::new(b.crates).color(theme::MUTED()));
                            texte(ui, b.texte);
                        });
                    }
                    if !vu {
                        ui.label(RichText::new(i18n::tr("Aucune bibliothèque de ce nom.")).color(theme::MUTED()));
                    }
                }
            });
        });
        self.about_win = open;
    }

    fn save_licences(&mut self) {
        let Some(p) = rfd::FileDialog::new().set_file_name("OndeLog-licences.txt").add_filter("TXT", &["txt"]).save_file() else {
            return;
        };
        match std::fs::write(&p, format!("{GPL}\n\n{TIERS}")) {
            Ok(()) => self.toast(format!("Licences enregistrées : {}", p.display())),
            Err(e) => self.toast(format!("Licences non enregistrées : {e}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn licences_lues() {
        let t = tiers();
        assert!(GPL.contains("GNU GENERAL PUBLIC LICENSE"));
        for x in ["Panayiotis Lipiridis", "Inter Project Authors", "JetBrains Mono Project Authors", "SIL OPEN FONT LICENSE", "Kārlis Goba", "Mark Borgerding", "OpenStreetMap", "SatNOGS"] {
            assert!(t.donnees.contains(x), "{x} absent");
        }
        // une licence par « Utilisée par », sauf celle d'OndeLog
        assert_eq!(t.blocs.len(), TIERS.lines().filter(|l| l.starts_with("Utilisée par : ")).count() - 1);
        assert!(t.blocs.iter().all(|b| b.texte.len() > 100 && !b.texte.contains("Utilisée par : ")));
    }

    /// Une bibliothèque ajoutée ou mise à jour sans relancer tools/licences.sh fait échouer ce test
    #[test]
    fn licences_a_jour() {
        let deps = include_str!("../Cargo.toml").split("[dependencies]").nth(1).unwrap().split("\n[").next().unwrap();
        let lock = include_str!("../Cargo.lock").replace('\r', "");
        let mut n = 0;
        for nom in deps.lines().filter_map(|l| l.split_once(" = ")).map(|(k, _)| k.trim()) {
            let versions: Vec<&str> = lock.split(&format!("name = \"{nom}\"\nversion = \"")).skip(1).map(|s| s.split('"').next().unwrap()).collect();
            let ok = tiers().blocs.iter().flat_map(|b| b.crates.split(", ")).any(|c| versions.iter().any(|v| c == format!("{nom} {v}")));
            assert!(ok, "{nom} {versions:?} absent de THIRD_PARTY_LICENSES.md : lancer tools/licences.sh");
            n += 1;
        }
        assert!(n > 20);
    }
}

//! Import ADIF avec contrôle des doublons : chaque QSO du fichier qui ressemble à un QSO déjà dans le carnet
//! (même indicatif, même bande, même mode, à 10 minutes près, ou même identifiant OndeLog), ou à un autre QSO du
//! même fichier, est présenté avant l'import : l'utilisateur dit s'il s'agit d'un doublon ou non.
use super::{theme, App};
use crate::db::{self, Qso};
use eframe::egui::{self, RichText};
use egui_extras::{Column, TableBuilder};

/// Écart maximal entre deux QSO pour les considérer comme un doublon possible
const DUP_MINUTES: i64 = 10;

pub struct Dup {
    pub q: Qso,
    /// QSO du carnet (ou du fichier) qui lui ressemble
    pub other: Qso,
    pub why: &'static str,
    /// true : ce n'est pas un doublon, on l'ajoute
    pub add: bool,
}

pub struct ImportPlan {
    pub file: String,
    pub fresh: Vec<Qso>,
    pub dups: Vec<Dup>,
}

fn minutes(start: &str) -> Option<i64> {
    let t = chrono::NaiveDateTime::parse_from_str(start.get(..16)?, "%Y-%m-%d %H:%M").ok()?;
    Some(t.and_utc().timestamp() / 60)
}

fn same(a: &Qso, b: &Qso) -> bool {
    if !a.call.eq_ignore_ascii_case(&b.call) || !a.band.eq_ignore_ascii_case(&b.band) || !a.mode.eq_ignore_ascii_case(&b.mode) {
        return false;
    }
    match (minutes(&a.start), minutes(&b.start)) {
        (Some(x), Some(y)) => (x - y).abs() <= DUP_MINUTES,
        _ => a.start.get(..16) == b.start.get(..16),
    }
}

/// Lit un texte ADIF et sépare les QSO nouveaux des doublons possibles
pub fn analyse(existing: &[Qso], dev: &str, text: &str, file: &str) -> ImportPlan {
    let now = db::now_ms();
    let mut fresh: Vec<Qso> = vec![];
    let mut dups = vec![];
    for rec in crate::adif::parse(text) {
        let Some(mut q) = crate::adif::record_to_qso(rec) else { continue };
        q.updated_at = now;
        q.updated_by = dev.to_string();
        let by_id = (!q.uuid.is_empty()).then(|| existing.iter().find(|x| x.uuid == q.uuid)).flatten();
        if let Some(o) = by_id {
            dups.push(Dup { other: o.clone(), q, why: "même QSO déjà dans le carnet (même identifiant)", add: false });
            continue;
        }
        if let Some(o) = existing.iter().find(|x| !x.deleted && same(x, &q)) {
            dups.push(Dup { other: o.clone(), q, why: "même indicatif, bande et mode à 10 min près", add: false });
            continue;
        }
        if let Some(o) = fresh.iter().find(|x| same(x, &q) || !q.uuid.is_empty() && x.uuid == q.uuid) {
            dups.push(Dup { other: o.clone(), q, why: "deux fois dans le fichier", add: false });
            continue;
        }
        if q.uuid.is_empty() {
            q.uuid = uuid::Uuid::new_v4().to_string();
        }
        fresh.push(q);
    }
    ImportPlan { file: file.to_string(), fresh, dups }
}

impl ImportPlan {
    /// QSO à enregistrer : les nouveaux et les doublons possibles marqués « à ajouter » (avec un nouvel identifiant)
    pub fn to_write(&self) -> Vec<Qso> {
        let mut v = self.fresh.clone();
        for d in self.dups.iter().filter(|d| d.add) {
            let mut q = d.q.clone();
            q.uuid = uuid::Uuid::new_v4().to_string();
            v.push(q);
        }
        v
    }
}

impl App {
    /// Enregistre les QSO d'un import ; retourne le nombre ajouté
    pub(crate) fn import_apply(&mut self, plan: &ImportPlan) {
        let list = plan.to_write();
        let skipped = plan.dups.iter().filter(|d| !d.add).count();
        match self.db.merge_many(&list) {
            Ok(n) => {
                self.toast(format!("Import : {n} QSO ajoutés, {skipped} doublons ignorés"));
                self.reload();
                self.local_changed();
            }
            Err(e) => self.toast(format!("Erreur d'import : {e}")),
        }
    }

    pub(crate) fn import_window(&mut self, ctx: &egui::Context) {
        let Some(plan) = &mut self.import_plan else { return };
        let mut done: Option<bool> = None;
        let mut open = true;
        egui::Window::new(crate::i18n::tr("Import ADIF : doublons possibles"))
            .open(&mut open)
            .collapsible(false)
            .default_size([900.0, 520.0])
            .resizable(true)
            .default_rect(crate::theme::full_rect()).show(ctx, |ui| {
            ui.set_min_height(crate::theme::full_rect().height() - 70.0);
                ui.label(crate::i18n::tr(format!("Fichier : {}", plan.file)));
                let nd = plan.dups.len();
                ui.label(
                    RichText::new(crate::i18n::tr(format!("{} QSO nouveaux, {} doublons possibles", plan.fresh.len(), nd)))
                        .strong(),
                );
                ui.label(
                    RichText::new(crate::i18n::tr("Pour chaque doublon possible, choisissez : « Doublon » (il n'est pas importé) ou « À ajouter » (ce n'est pas un doublon, il est importé)."))
                        .color(theme::MUTED()),
                );
                ui.horizontal(|ui| {
                    if ui.button(crate::i18n::tr("Tous des doublons")).clicked() {
                        plan.dups.iter_mut().for_each(|d| d.add = false);
                    }
                    if ui.button(crate::i18n::tr("Tous à ajouter")).clicked() {
                        plan.dups.iter_mut().for_each(|d| d.add = true);
                    }
                });
                ui.add_space(4.0);
                let h = (ui.available_height() - 44.0).max(140.0);
                TableBuilder::new(ui)
                    .striped(true)
                    .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
                    .max_scroll_height(h)
                    .column(Column::exact(190.0))
                    .column(Column::initial(100.0))
                    .column(Column::initial(240.0))
                    .column(Column::initial(240.0))
                    .column(Column::remainder().at_least(160.0).clip(true))
                    .header(22.0, |mut hd| {
                        for t in ["Décision", "Indicatif", "Dans le fichier", "Déjà présent", "Pourquoi"] {
                            hd.col(|ui| {
                                ui.label(RichText::new(crate::i18n::tr(t)).strong());
                            });
                        }
                    })
                    .body(|body| {
                        body.rows(26.0, plan.dups.len(), |mut row| {
                            let d = &mut plan.dups[row.index()];
                            let desc = |q: &Qso| format!("{}  {}  {}", st(&q.start), q.band, q.mode);
                            row.col(|ui| {
                                let a = d.add;
                                ui.selectable_value(&mut d.add, false, RichText::new(crate::i18n::tr("Doublon")).color(if a { theme::MUTED() } else { theme::AMBER() }));
                                ui.selectable_value(&mut d.add, true, RichText::new(crate::i18n::tr("À ajouter")).color(if a { theme::GREEN() } else { theme::MUTED() }));
                            });
                            row.col(|ui| {
                                ui.label(RichText::new(&d.q.call).strong());
                            });
                            row.col(|ui| {
                                ui.label(RichText::new(desc(&d.q)).monospace());
                            });
                            row.col(|ui| {
                                ui.label(RichText::new(format!("{}  {}", desc(&d.other), d.other.call)).monospace().color(theme::MUTED()));
                            });
                            row.col(|ui| {
                                ui.label(RichText::new(crate::i18n::tr(d.why)).small());
                            });
                        });
                    });
                ui.separator();
                let n = plan.fresh.len() + plan.dups.iter().filter(|d| d.add).count();
                ui.horizontal(|ui| {
                    if ui.add(theme::primary(&format!("Importer ({n} QSO)"))).clicked() {
                        done = Some(true);
                    }
                    if ui.button(crate::i18n::tr("Annuler l'import")).clicked() {
                        done = Some(false);
                    }
                });
            });
        if !open {
            done = Some(false);
        }
        match done {
            Some(true) => {
                if let Some(plan) = self.import_plan.take() {
                    self.import_apply(&plan);
                }
            }
            Some(false) => {
                self.import_plan = None;
                self.toast("Import annulé : rien n'a été ajouté");
            }
            None => {}
        }
    }
}

fn st(s: &str) -> &str {
    s.get(..16).unwrap_or(s)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn q(call: &str, start: &str) -> Qso {
        Qso { call: call.into(), start: start.into(), band: "20m".into(), mode: "FT8".into(), uuid: "x-".to_string() + call + start, ..Default::default() }
    }
    #[test]
    fn doublons() {
        let carnet = vec![q("F1ABC", "2026-12-15 10:00:00")];
        let adif = "<CALL:5>F1ABC<QSO_DATE:8>20261215<TIME_ON:4>1005<BAND:3>20m<MODE:3>FT8<EOR>\
                    <CALL:5>F1ABC<QSO_DATE:8>20261215<TIME_ON:4>1030<BAND:3>20m<MODE:3>FT8<EOR>\
                    <CALL:5>DL1XX<QSO_DATE:8>20261215<TIME_ON:4>1100<BAND:3>40m<MODE:2>CW<EOR>\
                    <CALL:5>DL1XX<QSO_DATE:8>20261215<TIME_ON:4>1100<BAND:3>40m<MODE:2>CW<EOR>";
        let mut p = analyse(&carnet, "pc", adif, "essai.adi");
        assert_eq!(p.fresh.len(), 2, "10h30 et le premier DL1XX sont nouveaux");
        assert_eq!(p.dups.len(), 2);
        assert_eq!(p.dups[0].why, "même indicatif, bande et mode à 10 min près");
        assert_eq!(p.dups[1].why, "deux fois dans le fichier");
        assert_eq!(p.to_write().len(), 2);
        p.dups[0].add = true;
        let w = p.to_write();
        assert_eq!(w.len(), 3);
        // un doublon ajouté reçoit son propre identifiant
        let ids: std::collections::HashSet<_> = w.iter().map(|x| x.uuid.clone()).collect();
        assert_eq!(ids.len(), 3);
    }
}

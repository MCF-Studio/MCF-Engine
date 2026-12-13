//! Fondations dans l'éditeur (étape F6 de `mcf/docs/fondations-batiments.md`, décision de Boss du 2026-12-13) :
//! - jupe ([`DEFAUT`]) sur tout nouveau bâtiment posé (catalogue, bibliothèque, pont distant, collé, dupliqué) ;
//! - « Ajouter une fondation » / « Retirer la fondation » sur la sélection, en une seule étape d'historique ;
//! - état de la sélection dans l'inspecteur et avertissement « bâtiment trop haut sur ce relief » quand la jupe est
//!   coupée à [`mcf_monde::fondations::HAUTEUR_JUPE_MAX_M`] ([`mcf_monde::fondations::Jupe::coupee`]).
//!
//! Les bâtiments déjà posés gardent leur état (aucune fondation ajoutée d'office).

use bevy_egui::egui;
use mcf_carte::{Carte, Id, batiments::Fondation};

use super::Projet;
use crate::theme;

/// Fondation d'un nouveau bâtiment posé dans l'éditeur.
pub const DEFAUT: Option<Fondation> = Some(Fondation::JUPE);

/// État des fondations d'une sélection de bâtiments.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Bilan {
    /// Bâtiments avec fondation.
    pub avec: usize,
    /// Bâtiments sans fondation.
    pub sans: usize,
    /// Bâtiments verrouillés (aucun changement possible).
    pub verrouilles: usize,
    /// Bâtiments modélisés dont la jupe est coupée : trop hauts sur ce relief.
    pub coupees: usize,
}

/// Bilan des bâtiments `ids` (les absents sont ignorés). La jupe est calculée comme au rendu : bâtiment modélisé
/// avec une assise, du terrain final à la dalle `y0`.
pub fn bilan(carte: &mut Carte, ids: &[Id]) -> Bilan {
    let mut bilan = Bilan::default();
    let mut modelises_fondes = Vec::new();
    for id in ids {
        let Some(b) = carte.batiments.get(id) else {
            continue;
        };
        bilan.verrouilles += usize::from(b.verrou);
        if b.fondation.is_some() {
            bilan.avec += 1;
            if b.modele.is_some() {
                modelises_fondes.push(*id);
            }
        } else {
            bilan.sans += 1;
        }
    }
    if !modelises_fondes.is_empty() {
        let d = carte.derive();
        bilan.coupees = modelises_fondes
            .iter()
            .filter_map(|id| d.assises.get(id))
            .filter(|a| {
                mcf_monde::fondations::jupe(&a.empreinte, a.y0, |p| d.terrain.hauteur(p))
                    .is_some_and(|j| j.coupee)
            })
            .count();
    }
    bilan
}

/// Bilan gardé en mémoire de l'interface tant que la sélection, le bâti, le relief, le réseau et le paysage ne
/// changent pas (la jupe n'est pas recalculée à chaque image).
fn bilan_memorise(ui: &egui::Ui, carte: &mut Carte, ids: &[Id]) -> Bilan {
    let r = carte.revisions;
    let cle = (r.batiments, r.relief, r.reseau, r.paysage);
    let id_memoire = egui::Id::new(("bilan_fondations", ids));
    if let Some((c, b)) = ui
        .ctx()
        .memory_mut(|m| m.data.get_temp::<((u64, u64, u64, u64), Bilan)>(id_memoire))
        && c == cle
    {
        return b;
    }
    let b = bilan(carte, ids);
    ui.ctx().memory_mut(|m| m.data.insert_temp(id_memoire, (cle, b)));
    b
}

/// Section « Fondation » de l'inspecteur d'un ou de plusieurs bâtiments.
pub fn inspecteur(ui: &mut egui::Ui, projet: &mut Projet, ids: &[Id]) {
    let b = bilan_memorise(ui, &mut projet.carte, ids);
    if b.avec + b.sans == 0 {
        return;
    }
    ui.separator();
    let etat = match (b.avec, b.sans) {
        (0, _) => "aucune".to_owned(),
        (_, 0) if ids.len() == 1 => "jupe en béton".to_owned(),
        (_, 0) => "tous en ont une".to_owned(),
        (a, s) => format!("{a} avec, {s} sans"),
    };
    ui.label(format!("Fondation : {etat}"));
    ui.horizontal_wrapped(|ui| {
        if ui
            .add_enabled(b.sans > 0, egui::Button::new("Ajouter une fondation"))
            .on_hover_text("Jupe en béton de la dalle jusqu'au terrain. Ctrl+Z annule.")
            .clicked()
        {
            let r = projet.carte.fonder_batiments(ids, DEFAUT);
            projet.resultat(r, |n| format!("Fondation ajoutée à {n} bâtiment(s)."));
        }
        if ui
            .add_enabled(b.avec > 0, egui::Button::new("Retirer la fondation"))
            .on_hover_text("Le bâtiment reprend le sol sous son centre. Ctrl+Z annule.")
            .clicked()
        {
            let r = projet.carte.fonder_batiments(ids, None);
            projet.resultat(r, |n| format!("Fondation retirée de {n} bâtiment(s)."));
        }
    });
    if b.verrouilles > 0 {
        ui.label(
            egui::RichText::new(format!(
                "{} bâtiment(s) verrouillé(s) : fondation inchangée.",
                b.verrouilles
            ))
            .color(theme::couleur::TEXTE_FAIBLE),
        );
    }
    if b.coupees > 0 {
        let max = mcf_monde::fondations::HAUTEUR_JUPE_MAX_M;
        let texte = if ids.len() == 1 {
            format!("⚠ Bâtiment trop haut sur ce relief : la jupe est coupée à {max:.0} m.")
        } else {
            format!(
                "⚠ {} bâtiment(s) trop haut(s) sur ce relief : jupe coupée à {max:.0} m.",
                b.coupees
            )
        };
        ui.label(egui::RichText::new(texte).color(theme::couleur::ATTENTION))
            .on_hover_text("Descendre le bâtiment, le déplacer, ou aplanir le relief sous lui.");
    }
}

#[cfg(test)]
mod tests {
    use mcf_carte::{
        Batiment, Famille, Manifeste, Origine,
        batiments::{ModelePose, empreinte_rectangle},
    };

    use super::*;

    fn batiment(x: f64, modele: bool, dy: f64, verrou: bool, fondation: Option<Fondation>) -> Batiment {
        Batiment {
            empreinte: empreinte_rectangle([x, 0.0], 10.0, 8.0, 0.0),
            niveaux: 2,
            hauteur_niveau_m: 3.0,
            famille: Famille::Residentiel,
            origine: Origine::Manuel,
            verrou,
            affectation: None,
            modele: modele.then(|| ModelePose {
                enseigne: None,
                fiche: "maison_a".into(),
                cap_deg: 0.0,
                tangage_deg: 0.0,
                roulis_deg: 0.0,
            }),
            decalage_y_m: dy,
            fondation,
        }
    }

    #[test]
    fn bilan_compte_et_signale_la_jupe_coupee() {
        let mut c = Carte::nouvelle(Manifeste::nouveau("t", 512.0)).expect("carte");
        let ids: Vec<Id> = (0..5).map(|_| Id::nouveau()).collect();
        c.modifier("pose", |tx| {
            // Relief plat : une dalle à 2 m donne une jupe de 2 m, à 20 m une jupe coupée à 12 m.
            tx.poser_batiment(ids[0], batiment(-80.0, true, 2.0, false, DEFAUT));
            tx.poser_batiment(ids[1], batiment(-40.0, true, 20.0, false, DEFAUT));
            tx.poser_batiment(ids[2], batiment(0.0, false, 20.0, false, DEFAUT));
            tx.poser_batiment(ids[3], batiment(40.0, true, 0.0, true, None));
            tx.poser_batiment(ids[4], batiment(80.0, false, 0.0, false, None));
            Ok(())
        })
        .expect("pose");
        let mut avec_absent = ids.clone();
        avec_absent.push(Id::nouveau());
        assert_eq!(
            bilan(&mut c, &avec_absent),
            Bilan {
                avec: 3,
                sans: 2,
                verrouilles: 1,
                // Le bloc (sans modèle) n'a pas de jupe : ses murs descendent jusqu'au terrain.
                coupees: 1,
            }
        );
        assert_eq!(bilan(&mut c, &ids[..1]).coupees, 0);
        // Retrait de la fondation : plus d'avertissement.
        c.fonder_batiments(&ids[1..2], None).expect("retrait");
        assert_eq!(
            bilan(&mut c, &ids[1..2]),
            Bilan {
                sans: 1,
                ..Bilan::default()
            }
        );
    }
}

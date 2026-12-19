//! Fondations dans l'éditeur (étape F6 de `mcf/docs/fondations-batiments.md`, décision de Boss du 2026-12-13) :
//! - jupe ([`DEFAUT`]) sur tout nouveau bâtiment posé (catalogue, bibliothèque, pont distant, collé, dupliqué) ;
//! - « Ajouter une fondation » / « Retirer la fondation » sur la sélection, en une seule étape d'historique ;
//! - choix de la forme « jupe / talus » sur la sélection, en une seule étape d'historique
//!   (`Carte::changer_genre_fondation`, F5 b) ; le talus est entaillé sous les escaliers et les rampes ;
//! - état de la sélection dans l'inspecteur et avertissement « bâtiment trop haut sur ce relief » quand la jupe est
//!   coupée à [`mcf_monde::fondations::HAUTEUR_JUPE_MAX_M`] ([`mcf_monde::fondations::Jupe::coupee`]) ;
//! - escaliers aux portes ([`escaliers`], F3 b) : même géométrie que le jeu, dessinés dans la vue 3D, et
//!   avertissement « escalier coupé » quand une porte demande plus de [`mcf_monde::fondations::MARCHES_MAX`] marches ;
//! - rampes aux portes de garage ([`rampes`], F4) : même géométrie que le jeu, dessinées dans la vue 3D ;
//!   avertissements « rampe coupée » et « garage côté amont » (rampe descendante sans couloir creusé) ;
//! - couloirs des rampes côté amont ([`fixer_couloirs`], F4 b) : calculés sur le relief source comme le jeu, donnés
//!   à la carte, qui les creuse dans le terrain final.
//!
//! Les bâtiments déjà posés gardent leur état (aucune fondation ajoutée d'office).

use bevy_egui::egui;
use mcf_carte::{
    Batiment, Carte, Id,
    batiments::{Fondation, GenreFondation},
    fondations::Assise,
    relief::Relief,
};
use mcf_monde::fondations::{CouloirRampe, Escaliers, Rampes};
use std::collections::BTreeMap;

use super::Projet;
use super::modeles::Catalogue;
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
    /// Bâtiments dont la fondation est un talus (F5), parmi `avec`.
    pub talus: usize,
    /// Bâtiments verrouillés (aucun changement possible).
    pub verrouilles: usize,
    /// Bâtiments modélisés dont la jupe est coupée : trop hauts sur ce relief.
    pub coupees: usize,
    /// Bâtiments modélisés dont le dessus du socle est incomplet (empreinte dégénérée, E6 point 4).
    pub dessus_incomplets: usize,
    /// Bâtiments modélisés dont un escalier est coupé à [`mcf_monde::fondations::MARCHES_MAX`] marches.
    pub escaliers_coupes: usize,
    /// Bâtiments modélisés dont une rampe de garage est coupée à
    /// [`mcf_monde::fondations::LONGUEUR_RAMPE_MAX_M`] (pied au-dessus du terrain).
    pub rampes_coupees: usize,
    /// Bâtiments modélisés avec un garage côté amont dont le couloir n'est pas creusé : rampe descendante ni
    /// creusée ni dessinée.
    pub rampes_amont: usize,
}

/// Portes du bâtiment `id` posées dans le monde comme dans le jeu ([`mcf_monde::portes_posees`], mêmes
/// identifiants, donc mêmes portes retenues) : bâtiment modélisé dont le modèle est disponible, avec une assise.
/// `None` : aucune porte.
fn portes_monde(
    id: Id,
    b: &Batiment,
    a: &Assise,
    terrain: &Relief,
    catalogue: &Catalogue,
) -> Option<Vec<mcf_monde::PorteCollision>> {
    if !catalogue.modele_affiche(b) {
        return None;
    }
    let m = b.modele.as_ref()?;
    let fiche = catalogue.fiche(&m.fiche)?;
    let portes = catalogue.portes(&m.fiche);
    if portes.is_empty() {
        return None;
    }
    Some(mcf_monde::portes_posees(id, b, fiche, &portes, Some(a), terrain))
}

/// Portes extérieures de la fiche du bâtiment `b` (`Fiche::portes_exterieures`) ; vide sans modèle ou sans fiche.
fn portes_exterieures<'a>(b: &Batiment, catalogue: &'a Catalogue) -> &'a [String] {
    b.modele
        .as_ref()
        .and_then(|m| catalogue.fiche(&m.fiche))
        .map_or(&[], |f| f.portes_exterieures.as_slice())
}

/// Escaliers du bâtiment `id` comme dans le jeu (`mcf_monde::rendu::bati`, collisions) : fondation avec escaliers,
/// portes de [`portes_monde`]. `terrain` : terrain final. `None` : aucun escalier possible.
pub fn escaliers(
    id: Id,
    b: &Batiment,
    assise: Option<&Assise>,
    terrain: &Relief,
    catalogue: &Catalogue,
) -> Option<Escaliers> {
    if !b.fondation.is_some_and(|f| f.escaliers) {
        return None;
    }
    let a = assise?;
    let posees = portes_monde(id, b, a, terrain, catalogue)?;
    let ext = portes_exterieures(b, catalogue);
    mcf_monde::fondations::escaliers_ext(&a.empreinte, a.y0, &posees, ext, |p| terrain.hauteur(p))
}

/// Rampes aux portes de garage du bâtiment `id` comme dans le jeu (F4) : fondation avec rampes, portes de
/// [`portes_monde`]. `couloirs` : couloirs creusés du bâtiment (`Derive::couloirs`, F4 b) ; une rampe côté amont
/// sans couloir n'a pas de maillage ([`mcf_monde::fondations::Rampe::creusee`]). `None` : aucune rampe possible.
pub fn rampes(
    id: Id,
    b: &Batiment,
    assise: Option<&Assise>,
    terrain: &Relief,
    couloirs: &[CouloirRampe],
    catalogue: &Catalogue,
) -> Option<Rampes> {
    if !b.fondation.is_some_and(|f| f.rampes) {
        return None;
    }
    let a = assise?;
    let posees = portes_monde(id, b, a, terrain, catalogue)?;
    let ext = portes_exterieures(b, catalogue);
    mcf_monde::fondations::rampes_ext(&a.empreinte, a.y0, &posees, ext, |p| terrain.hauteur(p), couloirs)
}

/// Couloirs des rampes côté amont de tous les bâtiments modélisés avec fondation et rampes (F4 b), comme le jeu
/// (`mcf_monde::Monde::depuis_carte`) : portes de [`portes_monde`], relief source, assises à jour.
pub fn couloirs(carte: &mut Carte, catalogue: &Catalogue) -> BTreeMap<Id, Vec<CouloirRampe>> {
    carte.derive();
    let Some(d) = carte.derive_a_jour() else {
        return BTreeMap::new();
    };
    let source = &carte.relief;
    let mut r = BTreeMap::new();
    for (id, b) in &carte.batiments {
        if !b.fondation.is_some_and(|f| f.rampes) {
            continue;
        }
        let Some(a) = d.assises.get(id) else {
            continue;
        };
        let Some(posees) = portes_monde(*id, b, a, source, catalogue) else {
            continue;
        };
        let ext = portes_exterieures(b, catalogue);
        if let Some(c) = mcf_monde::fondations::couloirs_rampes_ext(&a.empreinte, a.y0, &posees, ext, |p| {
            source.hauteur(p)
        }) && !c.is_empty()
        {
            r.insert(*id, c);
        }
    }
    r
}

/// Donne à la carte les couloirs des rampes côté amont ([`couloirs`]) : le prochain `Carte::derive` les creuse
/// (seulement les blocs changés ; mêmes couloirs : rien).
pub fn fixer_couloirs(carte: &mut Carte, catalogue: &Catalogue) {
    let c = couloirs(carte, catalogue);
    carte.fixer_couloirs(c);
}

/// Bilan des bâtiments `ids` (les absents sont ignorés). La jupe et les escaliers sont calculés comme au rendu :
/// bâtiment modélisé avec une assise, du terrain final à la dalle `y0`.
pub fn bilan(carte: &mut Carte, ids: &[Id], catalogue: &Catalogue) -> Bilan {
    let mut bilan = Bilan::default();
    let mut modelises_fondes = Vec::new();
    for id in ids {
        let Some(b) = carte.batiments.get(id) else {
            continue;
        };
        bilan.verrouilles += usize::from(b.verrou);
        if let Some(f) = b.fondation {
            bilan.avec += 1;
            bilan.talus += usize::from(f.pente_talus_deg().is_some());
            if b.modele.is_some() {
                modelises_fondes.push((*id, b.clone()));
            }
        } else {
            bilan.sans += 1;
        }
    }
    if !modelises_fondes.is_empty() {
        let d = carte.derive();
        for (id, b) in &modelises_fondes {
            let Some(a) = d.assises.get(id) else {
                continue;
            };
            let e = escaliers(*id, b, Some(a), &d.terrain, catalogue);
            let couloirs = d.couloirs.get(id).map_or(&[][..], Vec::as_slice);
            let r = rampes(*id, b, Some(a), &d.terrain, couloirs, catalogue);
            let entailles = mcf_monde::fondations::passages(e.as_ref(), r.as_ref());
            let jupe = mcf_monde::fondations::socle(
                &a.empreinte,
                a.y0,
                b.fondation.as_ref(),
                |p| d.terrain.hauteur(p),
                &entailles,
            );
            bilan.coupees += usize::from(jupe.as_ref().is_some_and(|j| j.coupee));
            bilan.dessus_incomplets += usize::from(jupe.is_some_and(|j| j.dessus_incomplet));
            bilan.escaliers_coupes += usize::from(e.is_some_and(|e| e.maillage.coupee));
            bilan.rampes_coupees += usize::from(r.as_ref().is_some_and(|r| r.coupees() > 0));
            bilan.rampes_amont += usize::from(r.is_some_and(|r| r.non_creusees() > 0));
        }
    }
    bilan
}

/// Bilan gardé en mémoire de l'interface tant que la sélection, le bâti, le relief, le réseau, le paysage et les
/// couloirs des rampes ne changent pas (la jupe n'est pas recalculée à chaque image).
fn bilan_memorise(ui: &egui::Ui, carte: &mut Carte, ids: &[Id], catalogue: &Catalogue) -> Bilan {
    let r = carte.revisions;
    let cle = (
        r.batiments,
        r.relief,
        r.reseau,
        r.paysage,
        carte.version_couloirs(),
    );
    let id_memoire = egui::Id::new(("bilan_fondations", ids));
    if let Some((c, b)) = ui
        .ctx()
        .memory_mut(|m| m.data.get_temp::<((u64, u64, u64, u64, u64), Bilan)>(id_memoire))
        && c == cle
    {
        return b;
    }
    let b = bilan(carte, ids, catalogue);
    ui.ctx().memory_mut(|m| m.data.insert_temp(id_memoire, (cle, b)));
    b
}

/// Section « Fondation » de l'inspecteur d'un ou de plusieurs bâtiments.
pub fn inspecteur(ui: &mut egui::Ui, projet: &mut Projet, ids: &[Id], catalogue: &Catalogue) {
    let b = bilan_memorise(ui, &mut projet.carte, ids, catalogue);
    if b.avec + b.sans == 0 {
        return;
    }
    ui.separator();
    let etat = match (b.avec, b.sans) {
        (0, _) => "aucune".to_owned(),
        (_, 0) if ids.len() == 1 && b.talus == 1 => "talus en béton".to_owned(),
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
    // Choix « jupe / talus » (F5 b) : une seule étape d'historique pour toute la sélection.
    if b.avec > 0 {
        ui.horizontal_wrapped(|ui| {
            ui.label("Forme :");
            for (genre, nom, aide, choisi) in [
                (
                    GenreFondation::Jupe,
                    "Jupe",
                    "Socle vertical en béton, de la dalle jusqu'au terrain. Ctrl+Z annule.",
                    b.talus == 0,
                ),
                (
                    GenreFondation::Talus,
                    "Talus",
                    "Bloc à bords inclinés (45°), pour un bâtiment isolé et peu haut. Ctrl+Z annule.",
                    b.talus == b.avec,
                ),
            ] {
                if ui.selectable_label(choisi, nom).on_hover_text(aide).clicked() && !choisi {
                    let r = projet.carte.changer_genre_fondation(ids, genre);
                    projet.resultat(r, |n| {
                        format!("Fondation en {} : {n} bâtiment(s).", nom.to_lowercase())
                    });
                }
            }
        });
    }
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
    if b.dessus_incomplets > 0 {
        let texte = if ids.len() == 1 {
            "⚠ Dessus de la fondation incomplet : empreinte dégénérée (le terrain se voit sous le béton)."
                .to_owned()
        } else {
            format!(
                "⚠ {} bâtiment(s) avec un dessus de fondation incomplet (empreinte dégénérée).",
                b.dessus_incomplets
            )
        };
        ui.label(egui::RichText::new(texte).color(theme::couleur::ATTENTION))
            .on_hover_text("Redessiner l'empreinte (arêtes qui se croisent ou presque nulles).");
    }
    if b.escaliers_coupes > 0 {
        let max = mcf_monde::fondations::MARCHES_MAX;
        let texte = if ids.len() == 1 {
            format!("⚠ Escalier coupé : une porte est trop haute sur ce relief ({max} marches au plus).")
        } else {
            format!(
                "⚠ {} bâtiment(s) avec un escalier coupé ({max} marches au plus).",
                b.escaliers_coupes
            )
        };
        ui.label(egui::RichText::new(texte).color(theme::couleur::ATTENTION))
            .on_hover_text(
                "La porte n'est pas atteinte à pied. Descendre le bâtiment ou aplanir le relief devant.",
            );
    }
    if b.rampes_coupees > 0 {
        let max = mcf_monde::fondations::LONGUEUR_RAMPE_MAX_M;
        let texte = if ids.len() == 1 {
            format!("⚠ Rampe coupée : un garage est trop haut sur ce relief (rampe de {max:.0} m au plus).")
        } else {
            format!(
                "⚠ {} bâtiment(s) avec une rampe de garage coupée ({max:.0} m au plus).",
                b.rampes_coupees
            )
        };
        ui.label(egui::RichText::new(texte).color(theme::couleur::ATTENTION))
            .on_hover_text(
                "Le garage n'est pas atteint en voiture. Descendre le bâtiment ou aplanir le relief devant.",
            );
    }
    if b.rampes_amont > 0 {
        let texte = if ids.len() == 1 {
            "⚠ Garage côté amont : la rampe descendante n'est pas creusée.".to_owned()
        } else {
            format!(
                "⚠ {} bâtiment(s) avec un garage côté amont : rampe descendante pas creusée.",
                b.rampes_amont
            )
        };
        ui.label(egui::RichText::new(texte).color(theme::couleur::ATTENTION))
            .on_hover_text(
                "Le terrain devant ce garage est plus haut que son seuil. Tourner le bâtiment ou aplanir le relief devant.",
            );
    }
}

#[cfg(test)]
mod tests {
    use mcf_carte::{
        Batiment, Famille, Fiche, Manifeste, Origine,
        batiments::{ModelePose, empreinte_rectangle},
    };
    use mcf_monde::glb::{MouvementGlb, PorteGlb};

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
            bilan(&mut c, &avec_absent, &Catalogue::default()),
            Bilan {
                avec: 3,
                sans: 2,
                verrouilles: 1,
                // Le bloc (sans modèle) n'a pas de jupe : ses murs descendent jusqu'au terrain.
                coupees: 1,
                ..Bilan::default()
            }
        );
        assert_eq!(bilan(&mut c, &ids[..1], &Catalogue::default()).coupees, 0);
        // Retrait de la fondation : plus d'avertissement.
        c.fonder_batiments(&ids[1..2], None).expect("retrait");
        assert_eq!(
            bilan(&mut c, &ids[1..2], &Catalogue::default()),
            Bilan {
                sans: 1,
                ..Bilan::default()
            }
        );
    }

    /// Catalogue avec la fiche « maison_a » (10 × 8 m, centre d'encombrement à l'origine) disponible, et une porte
    /// battante de 1 × 2 m au milieu de la façade z = −4 (bas de la boîte au sol du modèle).
    fn catalogue_maison() -> Catalogue {
        let mut cat = Catalogue::default();
        cat.fiches.push(Fiche {
            materiaux_enseigne: Vec::new(),
            id: "maison_a".into(),
            nom: "Maison A".into(),
            famille: Famille::Residentiel,
            fichier: "maison_a.glb".into(),
            largeur_m: 10.0,
            profondeur_m: 8.0,
            hauteur_m: 6.0,
            centre_m: [0.0, 0.0],
            portes_exterieures: Vec::new(),
        });
        cat.disponibles.insert("maison_a".into());
        cat.avec_portes(
            "maison_a",
            vec![PorteGlb {
                noeud: "Pivot_Porte".into(),
                indice: 1,
                pivot: [-0.5, 0.0, -4.0],
                axes: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
                mouvement: MouvementGlb::Rotation {
                    axe: [0.0, 1.0, 0.0],
                    angle_rad: std::f64::consts::FRAC_PI_2,
                },
                boite: [[0.0, 0.0, -0.02], [1.0, 2.0, 0.02]],
                depuis_col: true,
            }],
        )
    }

    /// F3 b : l'éditeur calcule les escaliers du jeu sans construire de monde, et signale l'escalier coupé.
    #[test]
    fn escaliers_sans_monde_et_escalier_coupe_signale() {
        let mut c = Carte::nouvelle(Manifeste::nouveau("t", 512.0)).expect("carte");
        let ids: Vec<Id> = (0..3).map(|_| Id::nouveau()).collect();
        let sans_escaliers = Some(Fondation {
            escaliers: false,
            ..Fondation::JUPE
        });
        c.modifier("pose", |tx| {
            // Relief plat : seuil à 2 m (escalier entier), à 20 m (plus de 15 marches : coupé).
            tx.poser_batiment(ids[0], batiment(-80.0, true, 2.0, false, DEFAUT));
            tx.poser_batiment(ids[1], batiment(-40.0, true, 20.0, false, DEFAUT));
            tx.poser_batiment(ids[2], batiment(0.0, true, 2.0, false, sans_escaliers));
            Ok(())
        })
        .expect("pose");
        let cat = catalogue_maison();
        // Modèle absent du dossier : bloc, aucun escalier.
        assert_eq!(bilan(&mut c, &ids, &Catalogue::default()).escaliers_coupes, 0);
        let b = bilan(&mut c, &ids, &cat);
        assert_eq!((b.coupees, b.escaliers_coupes), (1, 1));
        let bats: Vec<Batiment> = ids.iter().map(|i| c.batiments[i].clone()).collect();
        let d = c.derive();
        let e = |k: usize| escaliers(ids[k], &bats[k], d.assises.get(&ids[k]), &d.terrain, &cat);
        let entier = e(0).expect("escalier");
        assert_eq!(entier.marches.len(), 1, "un escalier devant la porte");
        assert!(entier.marches[0] >= 2 && !entier.maillage.coupee, "{entier:?}");
        assert!(entier.maillage.triangles() > 0);
        assert!(e(1).expect("escalier").maillage.coupee);
        assert!(e(2).is_none(), "fondation sans escaliers");
    }

    /// F4 : rampe du jeu devant un garage (la porte de « maison_a » devenue volet roulant), rampe coupée et garage
    /// côté amont signalés.
    #[test]
    fn rampes_sans_monde_coupee_et_amont_signales() {
        let mut c = Carte::nouvelle(Manifeste::nouveau("t", 512.0)).expect("carte");
        let ids: Vec<Id> = (0..4).map(|_| Id::nouveau()).collect();
        let sans_rampes = Some(Fondation {
            rampes: false,
            ..Fondation::JUPE
        });
        c.modifier("pose", |tx| {
            // Relief plat : seuil à 0,6 m (rampe de 5 m), à 2 m (rampe coupée), 0,5 m sous le terrain (amont).
            tx.poser_batiment(ids[0], batiment(-80.0, true, 0.6, false, DEFAUT));
            tx.poser_batiment(ids[1], batiment(-40.0, true, 2.0, false, DEFAUT));
            tx.poser_batiment(ids[2], batiment(0.0, true, -0.5, false, DEFAUT));
            tx.poser_batiment(ids[3], batiment(40.0, true, 0.6, false, sans_rampes));
            Ok(())
        })
        .expect("pose");
        let maison = catalogue_maison();
        let mut porte = maison.portes("maison_a").as_ref().clone();
        porte[0].noeud = "Pivot_Volet".into();
        porte[0].mouvement = MouvementGlb::Enroulement {
            axe: [1.0, 0.0, 0.0],
            echelle: 0.1,
        };
        let cat = maison.avec_portes("maison_a", porte);
        let b = bilan(&mut c, &ids, &cat);
        assert_eq!((b.escaliers_coupes, b.rampes_coupees, b.rampes_amont), (0, 1, 1));
        let bats: Vec<Batiment> = ids.iter().map(|i| c.batiments[i].clone()).collect();
        let d = c.derive();
        let r = |k: usize| rampes(ids[k], &bats[k], d.assises.get(&ids[k]), &d.terrain, &[], &cat);
        let entiere = r(0).expect("rampe");
        assert_eq!(entiere.rampes.len(), 1, "une rampe devant le garage");
        let rp = entiere.rampes[0];
        assert!(!rp.amont && !rp.coupee, "{rp:?}");
        assert!(
            (rp.longueur_m - 0.6 / mcf_monde::fondations::PENTE_RAMPE).abs() < 1e-2,
            "{rp:?}"
        );
        assert!(entiere.maillage.triangles() > 0);
        assert!(
            escaliers(ids[0], &bats[0], d.assises.get(&ids[0]), &d.terrain, &cat)
                .is_some_and(|e| e.marches.is_empty()),
            "un garage n'a pas d'escalier"
        );
        assert!(r(1).expect("rampe").maillage.coupee);
        let amont = r(2).expect("rampe");
        assert_eq!((amont.amont(), amont.non_creusees()), (1, 1));
        assert_eq!(
            amont.maillage.triangles(),
            0,
            "rampe côté amont sans couloir : pas dessinée"
        );
        assert!(r(3).is_none(), "fondation sans rampes");
    }

    /// F4 b : l'éditeur calcule le couloir du garage côté amont comme le jeu, la carte le creuse, la rampe est
    /// dessinée au-dessus du terrain final et l'avertissement disparaît.
    #[test]
    fn rampe_amont_creusee_par_l_editeur() {
        let mut c = Carte::nouvelle(Manifeste::nouveau("t", 512.0)).expect("carte");
        let ids: Vec<Id> = (0..2).map(|_| Id::nouveau()).collect();
        let sans_rampes = Some(Fondation {
            rampes: false,
            ..Fondation::JUPE
        });
        c.modifier("pose", |tx| {
            // Relief plat, seuil 0,5 m sous le terrain : garage côté amont.
            tx.poser_batiment(ids[0], batiment(0.0, true, -0.5, false, DEFAUT));
            tx.poser_batiment(ids[1], batiment(40.0, true, -0.5, false, sans_rampes));
            Ok(())
        })
        .expect("pose");
        let maison = catalogue_maison();
        let mut porte = maison.portes("maison_a").as_ref().clone();
        porte[0].noeud = "Pivot_Volet".into();
        porte[0].mouvement = MouvementGlb::Enroulement {
            axe: [1.0, 0.0, 0.0],
            echelle: 0.1,
        };
        let cat = maison.avec_portes("maison_a", porte);
        assert_eq!(bilan(&mut c, &ids, &cat).rampes_amont, 1);
        let source = c.relief.clone();
        let calcules = couloirs(&mut c, &cat);
        assert_eq!(
            calcules.keys().copied().collect::<Vec<_>>(),
            vec![ids[0]],
            "rampes: false : aucun couloir"
        );
        fixer_couloirs(&mut c, &cat);
        assert_eq!(c.couloirs(), &calcules);
        assert_eq!(bilan(&mut c, &ids, &cat).rampes_amont, 0, "avertissement retiré");
        let b = c.batiments[&ids[0]].clone();
        let d = c.derive();
        let couloir = d.couloirs[&ids[0]][0];
        assert!(
            d.terrain.h.iter().zip(&source.h).any(|(t, s)| t < s),
            "couloir creusé"
        );
        let r = rampes(
            ids[0],
            &b,
            d.assises.get(&ids[0]),
            &d.terrain,
            &d.couloirs[&ids[0]],
            &cat,
        )
        .expect("rampe");
        assert_eq!((r.amont(), r.non_creusees()), (1, 0));
        assert!(r.rampes[0].creusee && r.maillage.triangles() > 0);
        // Sol de la rampe au-dessus du terrain final, partout.
        for (q, n) in r.maillage.positions.iter().zip(&r.maillage.normales) {
            if n[1] > 0.5 {
                let p = [f64::from(q[0]), f64::from(q[2])];
                assert!(
                    d.terrain.hauteur(p) <= f64::from(q[1]) - 0.04,
                    "terrain au-dessus de la rampe en {p:?}"
                );
            }
        }
        // Même couloir calculé deux fois : aucune version nouvelle.
        let v = c.version_couloirs();
        fixer_couloirs(&mut c, &cat);
        assert_eq!(c.version_couloirs(), v);
        assert!(couloir.valide());
    }
}

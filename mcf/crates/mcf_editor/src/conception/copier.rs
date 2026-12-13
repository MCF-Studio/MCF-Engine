//! Presse-papiers de l'éditeur de carte : Ctrl+C copie, Ctrl+X coupe, Ctrl+V colle sous la souris, Ctrl+D duplique
//! à côté. Porte sur les bâtiments ou les objets de décor sélectionnés (la sélection n'en mélange jamais).
//!
//! Le presse-papiers reste dans l'éditeur (pas celui du système) : rien ne sort de la carte, rien n'y entre d'autre
//! que des éléments déjà validés. Chaque collage est une seule étape d'historique ; les copies sont neuves
//! (nouveaux identifiants), jamais verrouillées, et un bâtiment copié devient « manuel » (une régénération du
//! quartier ne l'efface pas).

use mcf_carte::{Batiment, Id, ObjetDecor, Origine, Transformation};
use mcf_geo::P2;

use super::{Edition, Projet, Selection};

/// Écart d'une duplication (Ctrl+D) au-delà de l'encombrement de la sélection (m).
const ECART_DUPLICATION_M: f64 = 1.0;

/// Contenu du presse-papiers.
#[derive(Debug, Clone, Default)]
pub enum PressePapiers {
    /// Vide.
    #[default]
    Vide,
    /// Des bâtiments.
    Batiments(Vec<Batiment>),
    /// Des objets de décor.
    Objets(Vec<ObjetDecor>),
}

impl PressePapiers {
    /// Nombre d'éléments copiés.
    pub fn len(&self) -> usize {
        match self {
            Self::Vide => 0,
            Self::Batiments(v) => v.len(),
            Self::Objets(v) => v.len(),
        }
    }

    /// Centre des éléments (moyenne des centres) et largeur de leur encombrement sur X (m).
    fn centre_et_largeur(&self) -> Option<(P2, f64)> {
        let (points, centres): (Vec<P2>, Vec<P2>) = match self {
            Self::Vide => return None,
            Self::Batiments(v) => (
                v.iter().flat_map(|b| b.empreinte.iter().copied()).collect(),
                v.iter().map(Batiment::centre).collect(),
            ),
            Self::Objets(v) => {
                let p: Vec<P2> = v.iter().map(|o| o.position).collect();
                (p.clone(), p)
            }
        };
        if centres.is_empty() {
            return None;
        }
        let n = centres.len() as f64;
        let c = [
            centres.iter().map(|p| p[0]).sum::<f64>() / n,
            centres.iter().map(|p| p[1]).sum::<f64>() / n,
        ];
        let (min, max) = points
            .iter()
            .fold((f64::MAX, f64::MIN), |(a, b), p| (a.min(p[0]), b.max(p[0])));
        Some((c, (max - min).max(0.0)))
    }
}

/// Copie la sélection (bâtiments ou objets) dans le presse-papiers. Renvoie le nombre d'éléments copiés.
fn prendre(projet: &Projet, selection: &Selection) -> PressePapiers {
    let c = &projet.carte;
    match selection {
        Selection::Batiments(ids) => {
            PressePapiers::Batiments(ids.iter().filter_map(|i| c.batiments.get(i).cloned()).collect())
        }
        Selection::Objets(ids) => {
            PressePapiers::Objets(ids.iter().filter_map(|i| c.decor.get(i).cloned()).collect())
        }
        _ => PressePapiers::Vide,
    }
}

/// Ctrl+C.
pub fn copier(projet: &mut Projet, edition: &mut Edition) {
    let p = prendre(projet, &edition.selection);
    match p.len() {
        0 => projet.info("Rien à copier : sélectionnez des bâtiments ou des objets de décor."),
        n => {
            edition.presse_papiers = p;
            projet.info(format!(
                "{n} élément(s) copié(s). Ctrl+V : coller sous la souris, Ctrl+D : dupliquer à côté."
            ));
        }
    }
}

/// Ctrl+X : copie puis supprime (une étape d'historique ; les éléments verrouillés restent sur la carte).
pub fn couper(projet: &mut Projet, edition: &mut Edition) {
    let p = prendre(projet, &edition.selection);
    if p.len() == 0 {
        projet.info("Rien à couper : sélectionnez des bâtiments ou des objets de décor.");
        return;
    }
    edition.presse_papiers = p;
    super::outils::supprimer(projet, edition);
}

/// Ctrl+V : colle le presse-papiers centré sous la souris (sinon à côté de l'original) et sélectionne les copies.
pub fn coller(projet: &mut Projet, edition: &mut Edition) {
    let Some((centre, largeur)) = edition.presse_papiers.centre_et_largeur() else {
        projet.info("Presse-papiers vide : Ctrl+C sur une sélection d'abord.");
        return;
    };
    let cible = match edition.curseur {
        Some((p, _)) => p,
        None => [centre[0] + largeur + ECART_DUPLICATION_M, centre[1]],
    };
    let delta = [cible[0] - centre[0], cible[1] - centre[1]];
    let contenu = edition.presse_papiers.clone();
    poser(projet, edition, &contenu, delta, "Coller");
}

/// Ctrl+D : duplique la sélection juste à côté (décalée sur X de sa largeur plus un mètre) et sélectionne les copies.
/// Le presse-papiers n'est pas touché.
pub fn dupliquer(projet: &mut Projet, edition: &mut Edition) {
    let p = prendre(projet, &edition.selection);
    let Some((_, largeur)) = p.centre_et_largeur() else {
        projet.info("Rien à dupliquer : sélectionnez des bâtiments ou des objets de décor.");
        return;
    };
    // Un objet seul n'a pas d'encombrement connu ici (le modèle n'est pas lu) : 2 m le sortent de l'original.
    let pas = if largeur > 0.0 { largeur } else { 1.0 } + ECART_DUPLICATION_M;
    poser(projet, edition, &p, [pas, 0.0], "Dupliquer");
}

/// Copies prêtes à poser : déplacées de `delta`, déverrouillées, « manuelles » ; celles qui sortiraient de la carte
/// sont écartées (comptées dans le second terme).
fn copies(projet: &Projet, contenu: &PressePapiers, delta: P2) -> (PressePapiers, usize) {
    let m = &projet.carte.manifeste;
    let t = Transformation::deplacement(delta);
    match contenu {
        PressePapiers::Vide => (PressePapiers::Vide, 0),
        PressePapiers::Batiments(v) => {
            let ok: Vec<Batiment> = v
                .iter()
                .map(|b| {
                    let mut b = b.clone();
                    b.transformer(&t);
                    b.verrou = false;
                    b.origine = Origine::Manuel;
                    b.affectation = None;
                    // Nouveau bâtiment posé : jupe par défaut (F6) ; une fondation copiée (talus) est gardée.
                    if b.fondation.is_none() {
                        b.fondation = super::fondations::DEFAUT;
                    }
                    b
                })
                .filter(|b| b.valider(m).is_ok())
                .collect();
            let refus = v.len() - ok.len();
            (PressePapiers::Batiments(ok), refus)
        }
        PressePapiers::Objets(v) => {
            let ok: Vec<ObjetDecor> = v
                .iter()
                .map(|o| {
                    let mut o = o.clone();
                    o.transformer(&t);
                    o.verrou = false;
                    o
                })
                .filter(|o| o.valider(m).is_ok())
                .collect();
            let refus = v.len() - ok.len();
            (PressePapiers::Objets(ok), refus)
        }
    }
}

fn poser(projet: &mut Projet, edition: &mut Edition, contenu: &PressePapiers, delta: P2, verbe: &str) {
    let (copies, refus) = copies(projet, contenu, delta);
    if copies.len() == 0 {
        projet.echec(format!("{verbe} : les copies tomberaient hors de la carte."));
        return;
    }
    let libelle = format!("{verbe} {} élément(s)", copies.len());
    let r = projet.carte.modifier(&libelle, |tx| {
        let mut ids = Vec::new();
        match &copies {
            PressePapiers::Vide => {}
            PressePapiers::Batiments(v) => {
                for b in v {
                    let id = Id::nouveau();
                    tx.poser_batiment(id, b.clone());
                    ids.push(id);
                }
            }
            PressePapiers::Objets(v) => {
                for o in v {
                    let id = Id::nouveau();
                    tx.poser_objet(id, o.clone());
                    ids.push(id);
                }
            }
        }
        Ok(ids)
    });
    match r {
        Ok(ids) => {
            let n = ids.len();
            edition.selection = match copies {
                PressePapiers::Batiments(_) => Selection::Batiments(ids),
                _ => Selection::Objets(ids),
            };
            edition.outil = super::Outil::Selection;
            let ecartes = if refus > 0 {
                format!(" ({refus} hors de la carte, écarté(s))")
            } else {
                String::new()
            };
            projet.info(format!(
                "{n} élément(s) posé(s){ecartes}. Les copies sont sélectionnées."
            ));
        }
        Err(e) => projet.echec(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn projet() -> Projet {
        Projet {
            carte: mcf_carte::Carte::nouvelle(mcf_carte::Manifeste::nouveau("t", 512.0)).expect("carte"),
            message: String::new(),
            erreur: false,
            nouvelles: Vec::new(),
        }
    }

    #[test]
    fn copier_coller_sous_la_souris_puis_dupliquer() {
        let mut p = projet();
        let mut e = Edition::default();
        let id = p
            .carte
            .poser_objet("bench_wood", [10.0, 20.0], 30.0)
            .expect("pose");
        p.carte.verrouiller_objets(&[id], true).expect("verrou");
        e.selection = Selection::Objets(vec![id]);
        copier(&mut p, &mut e);
        assert_eq!(e.presse_papiers.len(), 1);

        // Collé sous la souris, déverrouillé, cap gardé, sélectionné ; une seule annulation.
        e.curseur = Some(([-50.0, 5.0], 0.0));
        coller(&mut p, &mut e);
        let Selection::Objets(ids) = e.selection.clone() else {
            panic!("copies non sélectionnées : {:?}", e.selection)
        };
        let o = &p.carte.decor[&ids[0]];
        assert_eq!((o.position, o.cap_deg, o.verrou), ([-50.0, 5.0], 30.0, false));
        assert_eq!(p.carte.decor.len(), 2);

        // Dupliquer : à côté de la copie, l'original et la copie restent.
        dupliquer(&mut p, &mut e);
        assert_eq!(p.carte.decor.len(), 3);
        let Selection::Objets(ids2) = e.selection.clone() else {
            panic!()
        };
        assert_eq!(p.carte.decor[&ids2[0]].position, [-48.0, 5.0]);
        p.carte.annuler();
        p.carte.annuler();
        assert_eq!(p.carte.decor.len(), 1);

        // Hors de la carte : rien n'est posé.
        e.curseur = Some(([10_000.0, 0.0], 0.0));
        coller(&mut p, &mut e);
        assert_eq!(p.carte.decor.len(), 1);
        assert!(p.erreur);
    }

    #[test]
    fn un_batiment_colle_devient_manuel() {
        let mut p = projet();
        let mut e = Edition::default();
        let b = Batiment {
            empreinte: mcf_carte::batiments::empreinte_rectangle([0.0, 0.0], 10.0, 8.0, 0.0),
            niveaux: 2,
            hauteur_niveau_m: 3.0,
            famille: mcf_carte::Famille::Residentiel,
            origine: Origine::Genere,
            verrou: true,
            affectation: Some(Id::nouveau()),
            modele: None,
            decalage_y_m: 0.0,
            fondation: None,
        };
        let id = Id::nouveau();
        p.carte
            .modifier("t", |tx| {
                tx.poser_batiment(id, b.clone());
                Ok(())
            })
            .expect("pose");
        e.selection = Selection::Batiments(vec![id]);
        dupliquer(&mut p, &mut e);
        let Selection::Batiments(ids) = e.selection.clone() else {
            panic!()
        };
        let c = &p.carte.batiments[&ids[0]];
        assert_eq!(
            (c.origine, c.verrou, c.affectation),
            (Origine::Manuel, false, None)
        );
        // Décalé de sa largeur (10 m) plus un mètre.
        assert!((c.centre()[0] - 11.0).abs() < 1e-9, "{:?}", c.centre());
        // Nouveau bâtiment posé : jupe par défaut (F6) ; l'original garde son état.
        assert_eq!(c.fondation, super::super::fondations::DEFAUT);
        assert_eq!(p.carte.batiments[&id].fondation, None);
    }
}

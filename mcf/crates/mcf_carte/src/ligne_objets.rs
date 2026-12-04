//! Alignement d'objets entiers selon leur boîte de collision, dans le sens d'un segment.
//! Les mesures viennent du modèle chargé par l'éditeur ; elles ne sont jamais des chemins de fichier.

use crate::{Carte, Id, ObjetDecor};
use mcf_geo::P2;

/// Limite d'une pose et de son aperçu, avant toute allocation proportionnelle au tracé.
pub const MAX_PAR_LIGNE: usize = 500;

/// Boîte mesurée dans le repère du modèle, transformations des nœuds incluses.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EmpriseLigne {
    /// Coin minimal (X, Y, Z), en mètres.
    pub min: [f64; 3],
    /// Coin maximal (X, Y, Z), en mètres.
    pub max: [f64; 3],
    /// Faux si le modèle n'a pas de maillage de collision : repli explicite sur le visuel.
    pub collision: bool,
}

/// Axe du modèle à aligner sur le tracé. L'automatisme retient le plus long axe horizontal.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum AxeLigne {
    #[default]
    /// Le plus long des axes X et Z de la boîte.
    Automatique,
    /// Axe X local du modèle.
    X,
    /// Axe Z local du modèle.
    Z,
}

impl EmpriseLigne {
    /// L'axe choisi pour la répétition est X.
    pub fn axe_x(self, axe: AxeLigne) -> bool {
        match axe {
            AxeLigne::Automatique => self.max[0] - self.min[0] >= self.max[2] - self.min[2],
            AxeLigne::X => true,
            AxeLigne::Z => false,
        }
    }

    /// Pas entre deux éléments jointifs, en mètres.
    pub fn longueur(self, axe: AxeLigne) -> f64 {
        let i = if self.axe_x(axe) { 0 } else { 2 };
        self.max[i] - self.min[i]
    }
}

/// Les boîtes sont centrées sur le trait ; `ecart_m` est l'espace libre entre deux boîtes (0 : jointives).
/// L'origine décentrée du modèle est compensée.
/// Le bas de chaque boîte repose sur le sol à la position de l'objet. Aucun objet n'est étiré.
pub fn preparer(
    modele: &str,
    debut: P2,
    fin: P2,
    emprise: EmpriseLigne,
    axe: AxeLigne,
    inverser: bool,
    ecart_m: f64,
) -> Result<Vec<ObjetDecor>, String> {
    if !ecart_m.is_finite() || !(0.0..=1000.0).contains(&ecart_m) {
        return Err("L'espace entre les objets doit être compris entre 0 et 1 000 m.".into());
    }
    if !debut
        .into_iter()
        .chain(fin)
        .chain(emprise.min)
        .chain(emprise.max)
        .all(f64::is_finite)
        || (0..3).any(|i| emprise.max[i] < emprise.min[i] || emprise.max[i] - emprise.min[i] > 1000.0)
        || emprise.min[1].abs() > crate::decor::DECALAGE_Y_MAX_M
    {
        return Err("Boîte du modèle invalide ou trop grande pour une pose en ligne.".into());
    }
    let longueur = emprise.longueur(axe);
    if longueur < 0.05 {
        return Err("Le modèle doit mesurer au moins 5 cm sur l'axe du tracé.".into());
    }
    let delta = [fin[0] - debut[0], fin[1] - debut[1]];
    let distance = delta[0].hypot(delta[1]);
    let pas = longueur + ecart_m;
    let nombre = ((distance + ecart_m) / pas + 1e-8).floor();
    if nombre < 1.0 {
        return Err(format!("Trait trop court : un élément mesure {longueur:.2} m."));
    }
    if nombre > MAX_PAR_LIGNE as f64 {
        return Err(format!(
            "Au plus {MAX_PAR_LIGNE} éléments par ligne ; raccourcissez le trait."
        ));
    }
    let direction = [delta[0] / distance, delta[1] / distance];
    let angle = if emprise.axe_x(axe) {
        (-direction[1]).atan2(direction[0])
    } else {
        direction[0].atan2(direction[1])
    } + if inverser { std::f64::consts::PI } else { 0.0 };
    let cap = crate::batiments::normaliser_cap(angle.to_degrees());
    let centre = [
        (emprise.min[0] + emprise.max[0]) * 0.5,
        (emprise.min[2] + emprise.max[2]) * 0.5,
    ];
    let centre = crate::batiments::tourner(centre, [0.0, 0.0], cap);
    Ok((0..nombre as usize)
        .map(|i| {
            let d = longueur * 0.5 + i as f64 * pas;
            let mut o = ObjetDecor::nouveau(
                modele,
                [
                    debut[0] + direction[0] * d - centre[0],
                    debut[1] + direction[1] * d - centre[1],
                ],
                cap,
            );
            o.decalage_y_m = -emprise.min[1];
            o
        })
        .collect())
}

impl Carte {
    /// Une ligne entière = une transaction validée et une seule annulation.
    pub fn poser_ligne_objets(
        &mut self,
        modele: &str,
        debut: P2,
        fin: P2,
        emprise: EmpriseLigne,
        axe: AxeLigne,
        inverser: bool,
        ecart_m: f64,
    ) -> Result<Vec<Id>, String> {
        let poses = preparer(modele, debut, fin, emprise, axe, inverser, ecart_m)?;
        self.modifier("Poser une ligne d'objets", |tx| {
            let mut ids = Vec::with_capacity(poses.len());
            for o in poses {
                let id = Id::nouveau();
                tx.poser_objet(id, o);
                ids.push(id);
            }
            Ok(ids)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn boite() -> EmpriseLigne {
        EmpriseLigne {
            min: [3.0, -0.5, 1.0],
            max: [5.0, 1.5, 1.2],
            collision: true,
        }
    }

    #[test]
    fn boites_jointives_origine_decentree_et_tous_les_caps() {
        for fin in [[10.0, 0.0], [0.0, 10.0], [-10.0, 0.0], [0.0, -10.0], [6.0, 8.0]] {
            for inverser in [false, true] {
                for axe in [AxeLigne::X, AxeLigne::Z] {
                    let mut b = boite();
                    if axe == AxeLigne::Z {
                        b.min.swap(0, 2);
                        b.max.swap(0, 2);
                    }
                    let poses =
                        preparer("mur", [0.0, 0.0], fin, b, axe, inverser, 0.0).expect("ligne valide");
                    assert_eq!(poses.len(), 5);
                    let centre_local = [(b.min[0] + b.max[0]) / 2.0, (b.min[2] + b.max[2]) / 2.0];
                    for (i, o) in poses.iter().enumerate() {
                        let c = crate::batiments::tourner(centre_local, [0.0, 0.0], o.cap_deg);
                        for k in 0..2 {
                            assert!((o.position[k] + c[k] - fin[k] * (i as f64 + 0.5) / 5.0).abs() < 1e-8);
                        }
                        assert_eq!(o.decalage_y_m, 0.5);
                    }
                }
            }
        }
    }

    #[test]
    fn aucun_etirement_et_nombre_borne() {
        assert_eq!(
            preparer(
                "mur",
                [0.0, 0.0],
                [9.5, 0.0],
                boite(),
                AxeLigne::Automatique,
                false,
                0.0
            )
            .expect("ligne de 9,5 m")
            .len(),
            4
        );
        for fin in [[1.0, 0.0], [0.0, 0.0], [1002.0, 0.0], [f64::NAN, 0.0]] {
            assert!(preparer("mur", [0.0, 0.0], fin, boite(), AxeLigne::Automatique, false, 0.0).is_err());
        }
    }

    #[test]
    fn validation_atomique_et_annulation_de_la_ligne_entiere() {
        let mut c = Carte::nouvelle(crate::Manifeste::nouveau("test", 256.0)).expect("carte");
        c.poser_ligne_objets(
            "mur",
            [0.0, 0.0],
            [10.0, 0.0],
            boite(),
            AxeLigne::Automatique,
            false,
            0.0,
        )
        .expect("pose valide");
        assert_eq!(c.decor.len(), 5);
        c.annuler();
        assert!(c.decor.is_empty());
        c.refaire();
        assert_eq!(c.decor.len(), 5);
        let avant = c.decor.clone();
        assert!(
            c.poser_ligne_objets(
                "mur",
                [126.0, 0.0],
                [140.0, 0.0],
                boite(),
                AxeLigne::Automatique,
                false,
                0.0
            )
            .is_err()
        );
        assert_eq!(c.decor, avant);
    }

    #[test]
    fn espace_libre_entre_boites_et_aucun_espace_apres_le_dernier() {
        let poses =
            preparer("mur", [0.0, 0.0], [8.0, 0.0], boite(), AxeLigne::X, false, 1.0).expect("ligne espacée");
        assert_eq!(poses.len(), 3); // 2 + 1 + 2 + 1 + 2 = 8 m.
        for paire in poses.windows(2) {
            assert!((paire[1].position[0] - paire[0].position[0] - 3.0).abs() < 1e-8);
        }
        assert_eq!(
            preparer("mur", [0.0, 0.0], [2.0, 0.0], boite(), AxeLigne::X, false, 1000.0)
                .expect("un seul élément")
                .len(),
            1
        );
        for ecart in [-1.0, f64::NAN, f64::INFINITY, 1000.1] {
            assert!(preparer("mur", [0.0, 0.0], [8.0, 0.0], boite(), AxeLigne::X, false, ecart).is_err());
        }
    }
}

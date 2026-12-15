//! Contrôle de la carte (lot S4, `mcf/docs/controle-carte.md`) : règles pures qui listent les problèmes, sans rien
//! corriger. Étape S4 a : bâtiments qui se chevauchent, bâtiment sur une route, polygone invalide, route non
//! raccordée (sauf « impasse voulue », drapeau du nœud, S4 d).
//!
//! La carte est une donnée non fiable : chaque règle passe par un index en grille, examine au plus
//! [`VOISINS_MAX`] voisins par bâtiment, et le rapport garde au plus [`CONSTATS_MAX`] constats (le total exact est
//! compté).

use std::collections::BTreeMap;

use mcf_geo::{P2, polygone};

use crate::{Carte, Id, grille};

/// Constats gardés au plus dans un rapport.
pub const CONSTATS_MAX: usize = 10_000;
/// Voisins examinés au plus par bâtiment (règle de chevauchement).
pub const VOISINS_MAX: usize = 64;
/// Côté des cases de l'index (m).
const COTE_CASE_M: f64 = 64.0;

/// Gravité d'un constat (ordre : erreur d'abord).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Gravite {
    /// La carte est fausse (le jeu le montrera).
    Erreur,
    /// À vérifier.
    Avertissement,
    /// Pour information.
    Info,
}

/// Règle qui a produit un constat.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Regle {
    /// Deux bâtiments se chevauchent.
    Chevauchement,
    /// Un bâtiment empiète sur une route ou un carrefour.
    BatimentSurRoute,
    /// Polygone dont les bords se croisent ou qui a moins de 3 points.
    PolygoneInvalide,
    /// Nœud de route à un seul bras.
    RouteNonRaccordee,
    /// Objet ou bâtiment sous le terrain ou qui flotte (règle de l'éditeur, S4 c).
    HorsSol,
    /// Modèle hors catalogue ou fichier manquant (règle de l'éditeur, S4 c).
    AssetAbsent,
    /// Avertissement des fondations : jupe, escalier ou rampe coupé, garage côté amont (règle de l'éditeur, S4 c).
    Fondations,
}

impl Regle {
    /// Nom affiché.
    pub fn nom(self) -> &'static str {
        match self {
            Regle::Chevauchement => "Bâtiments qui se chevauchent",
            Regle::BatimentSurRoute => "Bâtiment sur une route",
            Regle::PolygoneInvalide => "Polygone invalide",
            Regle::RouteNonRaccordee => "Route non raccordée",
            Regle::HorsSol => "Sous le terrain ou qui flotte",
            Regle::AssetAbsent => "Asset absent",
            Regle::Fondations => "Fondations",
        }
    }
}

/// Élément visé par un constat.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Cible {
    /// Bâtiment.
    Batiment(Id),
    /// Zone libre (quartier dessiné).
    Zone(Id),
    /// Nœud du réseau routier.
    Noeud(Id),
    /// Objet de décor.
    Objet(Id),
}

/// Un problème trouvé.
#[derive(Debug, Clone, PartialEq)]
pub struct Constat {
    /// Gravité.
    pub gravite: Gravite,
    /// Règle.
    pub regle: Regle,
    /// Élément visé (la caméra et la sélection vont sur lui).
    pub cible: Cible,
    /// Point où regarder.
    pub point: P2,
    /// Texte affiché (peut contenir des noms venant de la carte : donnée, jamais interprétée).
    pub message: String,
}

/// Où contrôler.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Portee {
    /// Toute la carte.
    Carte,
    /// Constats dont le point est dans la boîte (vue du Plan).
    Boite(grille::Boite),
}

impl Portee {
    /// Le point est-il dans la portée ?
    pub fn contient(&self, p: P2) -> bool {
        match self {
            Portee::Carte => true,
            Portee::Boite([a, b]) => p[0] >= a[0] && p[0] <= b[0] && p[1] >= a[1] && p[1] <= b[1],
        }
    }
}

/// Résultat d'un contrôle.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Rapport {
    /// Constats triés (gravité, règle, cible), au plus [`CONSTATS_MAX`].
    pub constats: Vec<Constat>,
    /// Nombre exact de constats trouvés (peut dépasser `constats.len()`).
    pub total: usize,
}

impl Rapport {
    /// Nombre de constats gardés d'une gravité.
    pub fn nombre(&self, g: Gravite) -> usize {
        self.constats.iter().filter(|c| c.gravite == g).count()
    }
}

/// Contrôle la carte dans la portée donnée.
pub fn controler(carte: &mut Carte, portee: Portee) -> Rapport {
    controler_si(carte, Vec::new(), |c| portee.contient(c.point))
}

/// Contrôle la carte : constats des règles de ce module plus `autres` (règles de l'éditeur, qui demandent son
/// catalogue), gardés si `garder` les accepte (portée : vue, sélection), triés puis bornés à [`CONSTATS_MAX`].
pub fn controler_si(carte: &mut Carte, autres: Vec<Constat>, garder: impl Fn(&Constat) -> bool) -> Rapport {
    let mut tous = autres;
    chevauchements(carte, &mut tous);
    batiments_sur_route(carte, &mut tous);
    polygones_invalides(carte, &mut tous);
    routes_non_raccordees(carte, &mut tous);
    tous.retain(|c| garder(c));
    tous.sort_by_key(|c| (c.gravite, c.regle, c.cible));
    let total = tous.len();
    tous.truncate(CONSTATS_MAX);
    Rapport {
        constats: tous,
        total,
    }
}

/// Point de repère d'un polygone (centre de sa boîte : défini même si le polygone est invalide).
fn repere(poly: &[P2]) -> P2 {
    let [a, b] = grille::boite(poly);
    if poly.is_empty() || !a[0].is_finite() || !b[0].is_finite() {
        return [0.0, 0.0];
    }
    [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5]
}

fn chevauchements(carte: &Carte, sortie: &mut Vec<Constat>) {
    // Empreintes réduites de 5 cm : deux bâtiments mitoyens (bords communs) ne se chevauchent pas.
    let (ids, reduites): (Vec<Id>, Vec<Vec<P2>>) = carte
        .batiments
        .iter()
        .filter(|(_, b)| b.empreinte.len() >= 3)
        .map(|(id, b)| (*id, polygone::reduit(&b.empreinte, 0.05)))
        .unzip();
    let index = grille::Grille::de_polygones(&reduites, COTE_CASE_M);
    for (i, r) in reduites.iter().enumerate() {
        for j in index
            .proches(&grille::boite(r))
            .into_iter()
            .map(|j| j as usize)
            .filter(|&j| j > i)
            .take(VOISINS_MAX)
        {
            if polygone::se_chevauchent(r, &reduites[j]) {
                sortie.push(Constat {
                    gravite: Gravite::Erreur,
                    regle: Regle::Chevauchement,
                    cible: Cible::Batiment(ids[i]),
                    point: repere(r),
                    message: format!("Le bâtiment {} chevauche le bâtiment {}.", ids[i], ids[j]),
                });
            }
        }
    }
}

fn batiments_sur_route(carte: &mut Carte, sortie: &mut Vec<Constat>) {
    for id in carte.conflits() {
        let point = carte
            .batiments
            .get(&id)
            .map_or([0.0, 0.0], |b| repere(&b.empreinte));
        sortie.push(Constat {
            gravite: Gravite::Erreur,
            regle: Regle::BatimentSurRoute,
            cible: Cible::Batiment(id),
            point,
            message: format!("Le bâtiment {id} empiète sur une route ou un carrefour."),
        });
    }
}

fn polygones_invalides(carte: &Carte, sortie: &mut Vec<Constat>) {
    for (id, b) in &carte.batiments {
        if b.empreinte.len() < 3 || !polygone::est_simple(&b.empreinte) {
            sortie.push(Constat {
                gravite: Gravite::Erreur,
                regle: Regle::PolygoneInvalide,
                cible: Cible::Batiment(*id),
                point: repere(&b.empreinte),
                message: format!(
                    "L'empreinte du bâtiment {id} est invalide (bords qui se croisent ou moins de 3 points)."
                ),
            });
        }
    }
    for (id, z) in &carte.quartiers.zones {
        if z.polygone.len() < 3 || !polygone::est_simple(&z.polygone) {
            sortie.push(Constat {
                gravite: Gravite::Erreur,
                regle: Regle::PolygoneInvalide,
                cible: Cible::Zone(*id),
                point: repere(&z.polygone),
                message: format!(
                    "La zone « {} » est invalide (bords qui se croisent ou moins de 3 points).",
                    z.nom
                ),
            });
        }
    }
}

fn routes_non_raccordees(carte: &Carte, sortie: &mut Vec<Constat>) {
    // Degrés calculés en un passage (pas `Reseau::degre` par nœud, qui reparcourt tous les tronçons).
    let mut degres: BTreeMap<Id, usize> = BTreeMap::new();
    for t in carte.reseau.troncons.values() {
        *degres.entry(t.de).or_default() += 1;
        *degres.entry(t.vers).or_default() += 1;
    }
    for (id, n) in &carte.reseau.noeuds {
        if degres.get(id).copied() == Some(1) && !n.impasse_voulue {
            sortie.push(Constat {
                gravite: Gravite::Avertissement,
                regle: Regle::RouteNonRaccordee,
                cible: Cible::Noeud(*id),
                point: n.position,
                message: format!("Route non raccordée au nœud {id} (impasse ?)."),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn impasse_voulue_non_signalee_et_format_ancien_lu() {
        let mut c = carte();
        let r = controler(&mut c, Portee::Carte);
        let Some(n) = de_regle(&r, Regle::RouteNonRaccordee).first().map(|k| k.cible) else {
            panic!("la carte de test a une impasse");
        };
        let Cible::Noeud(id) = n else {
            panic!("cible nœud")
        };
        let avant = de_regle(&r, Regle::RouteNonRaccordee).len();
        c.reseau.noeuds.get_mut(&id).expect("nœud").impasse_voulue = true;
        let r = controler(&mut c, Portee::Carte);
        assert_eq!(de_regle(&r, Regle::RouteNonRaccordee).len(), avant - 1);
        // Format : absent = faux (carte ancienne) ; écrit seulement si vrai ; relu à l'identique.
        let ancien: crate::reseau::Noeud =
            serde_json::from_str(r#"{"position":[1.0,2.0]}"#).expect("nœud ancien");
        assert!(!ancien.impasse_voulue);
        assert!(!serde_json::to_string(&ancien).expect("json").contains("impasse"));
        let marque = c.reseau.noeuds[&id].clone();
        let texte = serde_json::to_string(&marque).expect("json");
        assert!(texte.contains("\"impasse_voulue\":true"));
        assert_eq!(
            serde_json::from_str::<crate::reseau::Noeud>(&texte).expect("relu"),
            marque
        );
    }

    fn carte() -> Carte {
        crate::carte_de_test::construire().expect("carte de test")
    }

    fn de_regle(r: &Rapport, regle: Regle) -> Vec<&Constat> {
        r.constats.iter().filter(|c| c.regle == regle).collect()
    }

    #[test]
    fn chevauchement_trouve() {
        let mut c = carte();
        let (_, b) = c.batiments.iter().next().expect("un bâtiment");
        let mut copie = b.clone();
        for p in &mut copie.empreinte {
            p[0] += 1.0;
        }
        let avant = de_regle(&controler(&mut c, Portee::Carte), Regle::Chevauchement).len();
        c.batiments.insert(Id::nouveau(), copie);
        let r = controler(&mut c, Portee::Carte);
        assert!(de_regle(&r, Regle::Chevauchement).len() > avant);
        assert!(
            r.constats
                .iter()
                .all(|k| k.regle != Regle::Chevauchement || k.gravite == Gravite::Erreur)
        );
    }

    #[test]
    fn batiment_sur_route_trouve() {
        let mut c = carte();
        let (_, b) = c.batiments.iter().next().expect("un bâtiment");
        let mut copie = b.clone();
        // Posé sur l'impasse de la carte de test.
        let centre = repere(&copie.empreinte);
        let cible = crate::carte_de_test::IMPASSE[0];
        let cible = [cible[0], cible[1] + 25.0];
        for p in &mut copie.empreinte {
            p[0] += cible[0] - centre[0];
            p[1] += cible[1] - centre[1];
        }
        let id = Id::nouveau();
        c.batiments.insert(id, copie);
        let r = controler(&mut c, Portee::Carte);
        assert!(
            de_regle(&r, Regle::BatimentSurRoute)
                .iter()
                .any(|k| k.cible == Cible::Batiment(id))
        );
    }

    #[test]
    fn polygone_invalide_trouve() {
        let mut c = carte();
        let (id, b) = c.batiments.iter_mut().next().expect("un bâtiment");
        let id = *id;
        b.empreinte = vec![[0.0, 0.0], [10.0, 10.0], [10.0, 0.0], [0.0, 10.0]];
        let r = controler(&mut c, Portee::Carte);
        assert!(
            de_regle(&r, Regle::PolygoneInvalide)
                .iter()
                .any(|k| k.cible == Cible::Batiment(id))
        );
    }

    #[test]
    fn impasse_signalee_et_portee() {
        let mut c = carte();
        let r = controler(&mut c, Portee::Carte);
        let fin = crate::carte_de_test::IMPASSE[1];
        let impasses = de_regle(&r, Regle::RouteNonRaccordee);
        assert!(
            impasses.iter().any(|k| mcf_geo::distance(k.point, fin) < 1.0),
            "le bout de l'impasse doit être signalé"
        );
        // Portée : une boîte autour du bout de l'impasse garde ce constat et écarte ceux qui sont loin.
        let boite = [[fin[0] - 5.0, fin[1] - 5.0], [fin[0] + 5.0, fin[1] + 5.0]];
        let r = controler(&mut c, Portee::Boite(boite));
        assert!(!r.constats.is_empty());
        assert!(r.constats.iter().all(|k| Portee::Boite(boite).contient(k.point)));
        assert_eq!(r.total, r.constats.len());
    }

    #[test]
    fn tri_par_gravite() {
        let mut c = carte();
        let (id, b) = c.batiments.iter_mut().next().expect("un bâtiment");
        let _ = id;
        b.empreinte = vec![[0.0, 0.0], [1.0, 1.0]];
        let r = controler(&mut c, Portee::Carte);
        assert!(r.constats.windows(2).all(|w| w[0].gravite <= w[1].gravite));
        assert_eq!(
            r.nombre(Gravite::Erreur) + r.nombre(Gravite::Avertissement) + r.nombre(Gravite::Info),
            r.constats.len()
        );
    }
}

//! « Sélectionner les mêmes » (menu du clic droit) : ajoute à la sélection les éléments **du même type** que ceux
//! déjà choisis, visibles dans la vue ou dans un rayon autour du point cliqué. Exemple : une dalle de sol choisie,
//! toutes les dalles alentour en un clic, puis « Mettre à niveau » dans l'inspecteur.
//!
//! Même type :
//! - objet de décor : même modèle de la bibliothèque (`ObjetDecor::modele`) ;
//! - bâtiment modélisé : même fiche du catalogue ;
//! - bloc procédural : même famille (résidentiel, commerce…).
//!
//! Les éléments verrouillés sont sélectionnés comme les autres (ils restent protégés par leur verrou). Rien n'est
//! écrit dans la carte : seule la sélection change.

use bevy::prelude::*;
use mcf_carte::{Batiment, Carte, Famille, Id};
use mcf_geo::P2;

use super::{Edition, Projet, Selection, camera::Vue};

/// Où chercher les semblables.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Portee {
    /// Visibles dans cette vue (dans son cadre, devant la caméra).
    Ecran(Vue),
    /// À `rayon` m au plus de `centre`, mesuré au sol.
    Rayon {
        /// Centre (m).
        centre: P2,
        /// Rayon (m).
        rayon: f64,
    },
}

/// Demande posée par le menu (passe egui) et traitée à l'image suivante, quand les caméras sont lisibles.
#[derive(Resource, Default)]
pub struct Demande(pub Option<Portee>);

pub struct SemblablesPlugin;

impl Plugin for SemblablesPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Demande>().add_systems(
            Update,
            traiter
                .before(super::outils::SystemesOutils)
                .in_set(crate::moteur::CARTE),
        );
    }
}

/// Type d'un élément, au sens de « les mêmes ».
#[derive(Debug, Clone, PartialEq, Eq)]
enum Genre {
    Objet(String),
    Modele(String),
    Bloc(Famille),
}

fn genre_batiment(b: &Batiment) -> Genre {
    match &b.modele {
        Some(m) => Genre::Modele(m.fiche.clone()),
        None => Genre::Bloc(b.famille),
    }
}

/// La sélection permet-elle de chercher des semblables (bâtiments ou objets de décor) ?
pub fn possible(selection: &Selection) -> bool {
    matches!(selection, Selection::Batiments(v) | Selection::Objets(v) if !v.is_empty())
}

/// Éléments du même type que la sélection, hors sélection : identifiant et position au sol (centre pour un
/// bâtiment).
pub fn candidats(carte: &Carte, selection: &Selection) -> Vec<(Id, P2)> {
    match selection {
        Selection::Objets(ids) => {
            let genres: Vec<Genre> = ids
                .iter()
                .filter_map(|i| carte.decor.get(i))
                .map(|o| Genre::Objet(o.modele.clone()))
                .collect();
            carte
                .decor
                .iter()
                .filter(|(id, o)| !ids.contains(id) && genres.contains(&Genre::Objet(o.modele.clone())))
                .map(|(id, o)| (*id, o.position))
                .collect()
        }
        Selection::Batiments(ids) => {
            let genres: Vec<Genre> = ids
                .iter()
                .filter_map(|i| carte.batiments.get(i))
                .map(genre_batiment)
                .collect();
            carte
                .batiments
                .iter()
                .filter(|(id, b)| !ids.contains(id) && genres.contains(&genre_batiment(b)))
                .map(|(id, b)| (*id, b.centre()))
                .collect()
        }
        _ => Vec::new(),
    }
}

/// Sélection augmentée de `ajout` (même genre que la sélection : bâtiments ou objets).
fn ajouter(selection: &Selection, ajout: impl IntoIterator<Item = Id>) -> Selection {
    match selection {
        Selection::Objets(v) => Selection::Objets(v.iter().copied().chain(ajout).collect()),
        Selection::Batiments(v) => Selection::Batiments(v.iter().copied().chain(ajout).collect()),
        s => s.clone(),
    }
}

/// « Sélectionner les mêmes » permis : la catégorie de la sélection n'est ni verrouillée ni cachée (calques).
pub fn permis(selection: &Selection, filtre: super::calques::Filtre) -> bool {
    super::calques::Categorie::de(selection).is_some_and(|c| filtre.ok(c))
}

/// Étend la sélection aux semblables qui passent `garder` (position au sol). Renvoie le nombre d'ajouts.
pub fn etendre(carte: &Carte, selection: &mut Selection, garder: impl Fn(P2) -> bool) -> usize {
    let ajout: Vec<Id> = candidats(carte, selection)
        .into_iter()
        .filter(|(_, p)| garder(*p))
        .map(|(id, _)| id)
        .collect();
    let n = ajout.len();
    if n > 0 {
        *selection = ajouter(selection, ajout);
    }
    n
}

fn traiter(
    mut demande: ResMut<Demande>,
    mut projet: ResMut<Projet>,
    mut edition: ResMut<Edition>,
    cameras: Query<(&Vue, &Camera, &GlobalTransform)>,
    calques: Res<super::calques::Calques>,
) {
    let Some(portee) = demande.0.take() else {
        return;
    };
    if !possible(&edition.selection) {
        projet.attention("Sélectionnez d'abord un bâtiment ou un objet de décor.");
        return;
    }
    let vue = match portee {
        Portee::Ecran(vue) => Some(vue),
        Portee::Rayon { .. } => None,
    };
    if !permis(&edition.selection, calques.filtre(vue)) {
        projet.attention("Catégorie verrouillée ou cachée (calques, panneau Affichage) : rien n'est ajouté.");
        return;
    }
    let mut selection = edition.selection.clone();
    let n = match portee {
        Portee::Rayon { centre, rayon } => etendre(&projet.carte, &mut selection, |p| {
            mcf_geo::distance(p, centre) <= rayon
        }),
        Portee::Ecran(vue) => {
            let Some((_, cam, gt)) = cameras.iter().find(|(v, ..)| **v == vue) else {
                return;
            };
            let Some(cadre) = cam.logical_viewport_rect() else {
                return;
            };
            // Altitudes lues d'abord (le terrain dérivé demande la carte en écriture).
            let candidats = candidats(&projet.carte, &selection);
            let terrain = &projet.carte.derive().terrain;
            let visibles: Vec<Id> = candidats
                .into_iter()
                .filter(|(_, q)| {
                    let w = Vec3::new(q[0] as f32, terrain.hauteur(*q) as f32, q[1] as f32);
                    cam.world_to_viewport(gt, w).is_ok_and(|s| cadre.contains(s))
                })
                .map(|(id, _)| id)
                .collect();
            let n = visibles.len();
            selection = ajouter(&selection, visibles);
            n
        }
    };
    let total = match &selection {
        Selection::Objets(v) | Selection::Batiments(v) => v.len(),
        _ => 0,
    };
    edition.selection = selection;
    let ou = match portee {
        Portee::Ecran(_) => "à l'écran".to_string(),
        Portee::Rayon { rayon, .. } => format!("à moins de {rayon:.0} m"),
    };
    if n == 0 {
        projet.info(format!("Aucun autre élément du même type {ou}."));
    } else {
        projet.info(format!(
            "{n} élément(s) du même type {ou} ajouté(s) : {total} sélectionné(s)."
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mcf_carte::Manifeste;

    fn carte() -> (Carte, Vec<Id>) {
        let mut c = Carte::nouvelle(Manifeste::nouveau("t", 512.0)).expect("carte");
        let ids = [
            ("floor_4x4", [0.0, 0.0]),
            ("floor_4x4", [8.0, 0.0]),
            ("floor_4x4", [100.0, 0.0]),
            ("bench_park_backrest", [4.0, 4.0]),
        ]
        .iter()
        .map(|(m, p)| c.poser_objet(m, *p, 0.0).expect("poser"))
        .collect();
        (c, ids)
    }

    #[test]
    fn rien_ajoute_dans_une_categorie_verrouillee_ou_cachee() {
        use super::super::calques::{Calques, Categorie};
        let (_, ids) = carte();
        let s = Selection::Objets(vec![ids[0]]);
        let mut calques = Calques::default();
        assert!(permis(&s, calques.filtre(None)));
        calques.cacher(Categorie::Decor, Vue::Plan);
        assert!(!permis(&s, calques.filtre(Some(Vue::Plan))), "caché dans le Plan");
        assert!(permis(&s, calques.filtre(Some(Vue::Perspective))));
        calques.verrouiller(Categorie::Decor);
        for vue in [None, Some(Vue::Plan), Some(Vue::Perspective)] {
            assert!(!permis(&s, calques.filtre(vue)), "verrouillé : {vue:?}");
        }
        // Un bâti sélectionné ne dépend pas du cadenas du décor.
        assert!(permis(&Selection::Batiments(vec![ids[0]]), calques.filtre(None)));
        assert!(!permis(&Selection::Rien, calques.filtre(None)));
    }

    #[test]
    fn meme_modele_dans_le_rayon_seulement() {
        let (c, ids) = carte();
        let mut s = Selection::Objets(vec![ids[0]]);
        let n = etendre(&c, &mut s, |p| mcf_geo::distance(p, [0.0, 0.0]) <= 30.0);
        assert_eq!(
            n, 1,
            "le banc n'est pas une dalle, la dalle à 100 m est hors du rayon"
        );
        assert_eq!(s, Selection::Objets(vec![ids[0], ids[1]]));
        // Partout : les trois dalles, sans doublon.
        let n = etendre(&c, &mut s, |_| true);
        assert_eq!(n, 1);
        assert_eq!(s, Selection::Objets(vec![ids[0], ids[1], ids[2]]));
        assert_eq!(etendre(&c, &mut s, |_| true), 0);
    }

    #[test]
    fn plusieurs_types_choisis_cherchent_chacun() {
        let (c, ids) = carte();
        let mut s = Selection::Objets(vec![ids[3], ids[2]]);
        etendre(&c, &mut s, |_| true);
        let Selection::Objets(v) = s else {
            panic!("objets attendus")
        };
        assert_eq!(v.len(), 4);
    }

    #[test]
    fn rien_a_chercher_sans_batiment_ni_objet() {
        let (c, _) = carte();
        for s in [Selection::Rien, Selection::Objets(Vec::new())] {
            assert!(!possible(&s));
            let mut t = s.clone();
            assert_eq!(etendre(&c, &mut t, |_| true), 0);
            assert_eq!(t, s);
        }
    }
}

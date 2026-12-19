//! Bâti et décor (B-05, étape 4 de `mcf/docs/mcf-monde.md`).
//!
//! - Pose et géométrie, partagées avec l'éditeur (mêmes positions au bit près) : [`rotation`], [`placement_batiment`],
//!   [`placement_decor`], [`geometrie_bloc`], [`teinte_facade`].
//! - [`McfBatiPlugin`] (jeu) : blocs de tous les bâtiments, par cases de [`MORCEAU_BATI_M`], jusqu'à
//!   [`PORTEE_BLOC_M`] ; modèles `.glb` des bâtiments modélisés jusqu'à [`PORTEE_MODELE_M`] (au-delà, leur bloc, avec
//!   un fondu entre les deux) ; modèles du décor jusqu'à la fin de leur catégorie (E-41,
//!   [`crate::distances::Categorie::du_decor`] ; fin à 600 m pour toutes, seuils de LOD par catégorie). Les modèles sont créés
//!   et retirés autour de l'œil du terrain ([`TerrainRendu::oeil`]), comme dans l'éditeur.
//! - Dessiné = collision (E-40, E-42, [`crate::Monde::en_modele`]) : un bâtiment dont la fiche n'a aucun maillage
//!   `-col` fixe n'est jamais dessiné en modèle. Il est dessiné en bloc plein, comme sa collision (client et serveur
//!   lisent la même règle), avec un avertissement par fiche au chargement du monde.
//! - Niveaux de détail : un modèle qui a des nœuds `…_LOD1` (et `…_LOD2`…) faits main montre chaque niveau dans la
//!   bande de distance de sa catégorie ([`bandes_lod`]). Sans ces nœuds (tous les modèles au 2026-12-10 : seulement
//!   `…_LOD0`), ses maillages reçoivent des LOD automatiques ([`super::lod_auto`], E-41 b).
//! - Repères pour le jeu (animer une porte de [`crate::Monde::portes`]) : [`ModeleBatiment`] sur la racine d'un
//!   bâtiment modélisé ([`BatiJeu::modele`]), [`NoeudModele`] (indice `nodes[k]` du `.glb`) sur ses entités de nœud.
//!   [`ModeleDecor`] sur la racine d'un objet du décor posé (objets cassables de `mcf_destruction`).
//! - Fin du décor par taille à l'écran ([`ReglagesBati::pixels_fin`], [`crate::distances::fin_a_l_ecran`]).
//! - Pas encore dans le jeu : les enseignes personnalisées (`conception/enseignes.rs` de l'éditeur, texte dessiné
//!   par egui) ; le modèle garde son matériau d'origine.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::ops::Range;
use std::path::PathBuf;

use bevy::{
    asset::{AssetPath, RenderAssetUsages},
    camera::{primitives::MeshAabb, visibility::VisibilityRange},
    gltf::GltfNode,
    image::{ImageAddressMode, ImageFilterMode, ImageLoaderSettings, ImageSampler, ImageSamplerDescriptor},
    math::{Affine2, Affine3A},
    mesh::{Indices, PrimitiveTopology},
    prelude::*,
    render::render_resource::TextureFormat,
    world_serialization::WorldInstanceReady,
};
use mcf_carte::fondations::Assise;
use mcf_carte::relief::Relief;
use mcf_carte::{Batiment, Famille, Fiche, Id, ModelePose, ObjetDecor};
use mcf_geo::{Maillage, P2, polygone};

use crate::distances::{Categorie, Distances, FIN_DECOR_MAX_M, PIXELS_FIN_DEFAUT, bandes, fin_a_l_ecran};
use crate::flux::{Flux, Index};
use crate::fondations::{Jupe, escaliers_ext, passages, rampes_ext, socle};

use super::fusion::{McfFusionPlugin, ModeleAFusionner};
use super::lod_auto::{DemandeLod, McfLodAutoPlugin, ReglagesLod};
use super::mipmaps_modeles::{DossiersModeles, McfMipmapsModelesPlugin};
use super::{
    MondeCharge, RepereMaillage, TerrainRendu, TerrainSet, lin_f, mipmaps, tangente, tangente_sol,
    tangentes_par_uv,
};

/// Distance au-delà de laquelle un bâtiment modélisé laisse place à son bloc (m).
pub const PORTEE_MODELE_M: f32 = Categorie::Batiment.distances().fin;
/// Fondu entre le modèle d'un bâtiment et son bloc (m, avant [`PORTEE_MODELE_M`]).
pub const FONDU_MODELE_M: f32 = Categorie::Batiment.distances().fondu;
/// Rayon de chargement des modèles du décor (m) : la plus longue fin des catégories du décor. Chaque objet disparaît
/// ensuite à la fin de sa catégorie.
pub const PORTEE_DECOR_M: f32 = FIN_DECOR_MAX_M;
/// Distance au-delà de laquelle les blocs du bâti ne sont plus dessinés (m).
pub const PORTEE_BLOC_M: f32 = 4500.0;
/// Fondu de sortie des blocs (m, avant [`PORTEE_BLOC_M`]).
pub const FONDU_BLOC_M: f32 = 400.0;
/// Côté des cases du bâti en blocs (m) : un maillage de toits et un de murs par case.
pub const MORCEAU_BATI_M: f64 = 512.0;
/// Case du chargement des modèles de bâtiments (m), ancien mécanisme : le jeu suit [`crate::flux`] depuis E3 (chunk
/// de 128 m) ; gardée pour les hôtes qui la lisent.
pub const PAS_ZONE_BATI_M: f32 = 200.0;
/// Case du chargement des modèles du décor (m).
pub const PAS_ZONE_DECOR_M: f32 = 100.0;
/// Niveau de détail le plus haut lu dans les noms des nœuds (`…_LOD4`) ; au-delà, le nom est ignoré.
pub const MAX_LOD: u8 = 4;

// --- Pose et géométrie (partagées avec l'éditeur)

/// Orientation d'un modèle posé : cap autour de +Y, puis tangage autour de son axe X, puis roulis autour de son axe
/// Z (`Ry · Rx · Rz`), en degrés.
pub fn rotation(cap_deg: f64, tangage_deg: f64, roulis_deg: f64) -> Quat {
    let r = |deg: f64| (deg as f32).to_radians();
    Quat::from_rotation_y(r(cap_deg))
        * Quat::from_rotation_x(r(tangage_deg))
        * Quat::from_rotation_z(r(roulis_deg))
}

/// Orientation d'un bâtiment modélisé ([`rotation`]).
pub fn rotation_modele(m: &ModelePose) -> Quat {
    rotation(m.cap_deg, m.tangage_deg, m.roulis_deg)
}

/// Orientation d'un objet du décor ([`rotation`]).
pub fn rotation_decor(o: &ObjetDecor) -> Quat {
    rotation(o.cap_deg, o.tangage_deg, o.roulis_deg)
}

/// `Transform` du bâtiment modélisé `b` (fiche `fiche`), le sol sous son centre étant à `sol` : le centre de
/// l'encombrement du modèle tombe sur le centre de l'empreinte, au sol plus le décalage vertical. `None` : bâtiment
/// sans modèle.
pub fn placement_batiment(fiche: &Fiche, b: &Batiment, sol: f64) -> Option<Transform> {
    placement_batiment_dalle(fiche, b, sol + b.decalage_y_m)
}

/// Comme [`placement_batiment`], la dalle (sol du modèle, décalage vertical compris) étant à `dalle` : le `y0` de
/// l'assise d'un bâtiment avec fondation ([`dalle_modele`]).
pub fn placement_batiment_dalle(fiche: &Fiche, b: &Batiment, dalle: f64) -> Option<Transform> {
    let rot = rotation_modele(b.modele.as_ref()?);
    let c = b.centre();
    let decal = rot * Vec3::new(fiche.centre_m[0] as f32, 0.0, fiche.centre_m[1] as f32);
    let ancre = Vec3::new(c[0] as f32, dalle as f32, c[1] as f32);
    Some(Transform::from_translation(ancre - decal).with_rotation(rot))
}

/// Dalle d'un bâtiment modélisé (décalage vertical compris) : le `y0` de son assise s'il a une fondation, sinon le
/// terrain sous le centre de l'empreinte. Même règle que les collisions (`collisions::Pose::de`).
pub fn dalle_modele(b: &Batiment, assise: Option<&Assise>, terrain: &Relief) -> f64 {
    assise.map_or_else(|| terrain.hauteur(b.centre()) + b.decalage_y_m, |a| a.y0)
}

/// `Transform` d'un objet du décor : posé au sol `sol` sous sa position, plus son décalage ; tourné et incliné autour
/// de son origine (pied de l'objet) ; mis à l'échelle.
pub fn placement_decor(o: &ObjetDecor, sol: f64) -> Transform {
    Transform::from_xyz(
        o.position[0] as f32,
        (sol + o.decalage_y_m) as f32,
        o.position[1] as f32,
    )
    .with_rotation(rotation_decor(o))
    .with_scale(Vec3::splat(o.echelle as f32))
}

/// Teinte des façades d'une famille (multiplie l'enduit) : la couleur du plan, désaturée et éclaircie en pastel pour
/// rester lisible sans écraser la texture.
pub fn teinte_facade(f: Famille) -> [f32; 4] {
    let c = f.couleur_plan().map(|x| f32::from(x) / 255.0);
    let gris = (c[0] + c[1] + c[2]) / 3.0;
    lin_f(c.map(|x| 0.45 + 0.55 * (gris * 0.4 + x * 0.6)))
}

/// Un mur d'un bloc : quadrilatère (bas gauche, bas droit, haut droit, haut gauche), coordonnées de texture (m, `u`
/// le long du mur, `v` vers le bas), normale vers l'extérieur et tangente.
#[derive(Debug, Clone, PartialEq)]
pub struct MurBloc {
    /// Coins.
    pub coins: [Vec3; 4],
    /// Coordonnées de texture des coins.
    pub uv: [Vec2; 4],
    /// Normale (horizontale, vers l'extérieur).
    pub normale: Vec3,
    /// Tangente (`w` : sens de la bitangente).
    pub tangente: [f32; 4],
}

/// Géométrie d'un bloc : toit plat et murs.
#[derive(Debug, Clone)]
pub struct GeometrieBloc {
    /// Toit à plat (en haut du bâtiment).
    pub toit: Maillage,
    /// Murs, du bas (pieds enterrés jusqu'au point le plus bas de l'empreinte) au toit.
    pub murs: Vec<MurBloc>,
}

/// Bloc d'un bâtiment (toit à plat et murs) posé sur `terrain` : pieds enterrés jusqu'au point le plus bas de
/// l'empreinte, décalage vertical compris. `None` : empreinte de moins de 3 points.
pub fn geometrie_bloc(b: &Batiment, terrain: &Relief) -> Option<GeometrieBloc> {
    geometrie_bloc_assise(b, None, terrain)
}

/// Comme [`geometrie_bloc`] ; bâtiment avec fondation (`assise`) : sol au `y0` de l'assise, murs prolongés jusque
/// sous le terrain final (même règle que les collisions, `collisions::triangles_bati`).
pub fn geometrie_bloc_assise(
    b: &Batiment,
    assise: Option<&Assise>,
    terrain: &Relief,
) -> Option<GeometrieBloc> {
    bloc_murs_locaux(b, assise, terrain, RepereMaillage::MONDE)
}

/// Seuls les murs sont déjà convertis en sommets locaux. Le toit reste en f64 jusqu'au tampon.
fn bloc_murs_locaux(
    b: &Batiment,
    assise: Option<&Assise>,
    terrain: &Relief,
    repere: RepereMaillage,
) -> Option<GeometrieBloc> {
    if b.empreinte.len() < 3 {
        return None;
    }
    let hs: Vec<f64> = b.empreinte.iter().map(|p| terrain.hauteur(*p)).collect();
    // Décalage vertical : socle (vers le haut) ou bâtiment enfoncé (vers le bas, murs prolongés d'autant).
    let bas = hs.iter().copied().fold(f64::INFINITY, f64::min) - 0.3 + b.decalage_y_m.min(0.0);
    let sol = match assise {
        Some(a) => a.y0,
        None => terrain.hauteur(b.centre()).max(bas + 0.3) + b.decalage_y_m,
    };
    let bas = bas.min(sol - 0.3);
    let haut = sol + b.hauteur();
    let toit = mcf_geo::maillage_polygone(&b.empreinte, |_| haut);
    let c = polygone::centroide(&b.empreinte);
    let n = b.empreinte.len();
    let mut murs = Vec::with_capacity(n);
    let mut u_mur = 0.0f32;
    for k in 0..n {
        let (a, bb): (P2, P2) = (b.empreinte[k], b.empreinte[(k + 1) % n]);
        let (dx, dz) = ((bb[0] - a[0]) as f32, (bb[1] - a[1]) as f32);
        let mut normale = Vec3::new(dz, 0.0, -dx).normalize_or_zero();
        let milieu = Vec3::new(
            ((a[0] + bb[0]) * 0.5 - c[0]) as f32,
            0.0,
            ((a[1] + bb[1]) * 0.5 - c[1]) as f32,
        );
        if normale.dot(milieu) < 0.0 {
            normale = -normale;
        }
        let p = |q: P2, y: f64| Vec3::from_array(repere.local([q[0], y, q[1]]));
        let coins = [p(a, bas), p(bb, bas), p(bb, haut), p(a, haut)];
        // Texture : u le long du mur (continu d'un mur au suivant), v vers le bas (haut de l'image en haut du mur).
        let (u0, u1) = (u_mur, u_mur + Vec2::new(dx, dz).length());
        u_mur = u1;
        let (vb, vh) = (-(bas as f32), -(haut as f32));
        murs.push(MurBloc {
            coins,
            uv: [
                Vec2::new(u0, vb),
                Vec2::new(u1, vb),
                Vec2::new(u1, vh),
                Vec2::new(u0, vh),
            ],
            normale,
            tangente: tangente(normale, (coins[1] - coins[0]).normalize_or_zero(), Vec3::NEG_Y),
        });
    }
    Some(GeometrieBloc { toit, murs })
}

// --- Niveaux de détail

/// Niveau de détail d'un nœud d'après son nom : `…_LOD<n>` (casse indifférente), suivi au plus d'un suffixe `.<…>`
/// (doublon de Blender, `maison_LOD1.001`). `None` : pas de niveau, ou niveau au-delà de [`MAX_LOD`].
pub fn niveau_lod(nom: &str) -> Option<u8> {
    let haut = nom.to_ascii_uppercase();
    let i = haut.rfind("_LOD")?;
    let reste = &haut[i + 4..];
    let fin = reste.find(|c: char| !c.is_ascii_digit()).unwrap_or(reste.len());
    let (chiffres, suite) = reste.split_at(fin);
    if chiffres.is_empty() || chiffres.len() > 2 || !(suite.is_empty() || suite.starts_with('.')) {
        return None;
    }
    chiffres.parse::<u8>().ok().filter(|n| *n <= MAX_LOD)
}

/// Portées de visibilité des niveaux `0..=max` d'un modèle de distances `d` : bandes de
/// [`crate::distances::bandes`], fondu croisé à chaque passage d'un niveau au suivant (10 % de la plus courte des
/// deux bandes, de part et d'autre du seuil), fondu de sortie `d.fondu` à la fin.
pub fn bandes_lod(d: &Distances, max: u8) -> Vec<VisibilityRange> {
    portees_bandes(&bandes(d, max), d.fondu)
}

/// Portées de visibilité de bandes contiguës `[début, fin[` (la première commence à 0) : fondu croisé à chaque
/// passage d'une bande à la suivante (10 % de la plus courte des deux, de part et d'autre du seuil), fondu de sortie
/// `fondu` à la fin de la dernière. Partagé par les LOD faits main ([`bandes_lod`]) et automatiques
/// ([`super::lod_auto`]).
pub fn portees_bandes(b: &[(f32, f32)], fondu: f32) -> Vec<VisibilityRange> {
    portees_bandes_croise_max(b, fondu, f32::INFINITY)
}

/// [`portees_bandes`], avec une demi-largeur du fondu croisé plafonnée à `demi_croise_max` (m). La végétation
/// l'utilise : son tramage de Bayer 4 × 4 en pixels d'écran se voit sur une bande large (C-2026-12-16-R4).
pub fn portees_bandes_croise_max(b: &[(f32, f32)], fondu: f32, demi_croise_max: f32) -> Vec<VisibilityRange> {
    if b.is_empty() {
        return Vec::new();
    }
    // Demi-largeur du fondu croisé au début de chaque bande (0 pour la première).
    let croise: Vec<f32> = (0..b.len())
        .map(|k| {
            if k == 0 {
                0.0
            } else {
                (0.1 * (b[k - 1].1 - b[k - 1].0).min(b[k].1 - b[k].0)).min(demi_croise_max)
            }
        })
        .collect();
    let dernier = b.len() - 1;
    b.iter()
        .enumerate()
        .map(|(k, &(debut, fin))| {
            let start_margin: Range<f32> = if k == 0 {
                0.0..0.0
            } else {
                (debut - croise[k])..(debut + croise[k])
            };
            let end_margin = if k == dernier {
                (fin - fondu).max(debut + croise[k])..fin
            } else {
                (fin - croise[k + 1])..(fin + croise[k + 1])
            };
            VisibilityRange {
                start_margin,
                end_margin,
                use_aabb: false,
            }
        })
        .collect()
}

// --- Plugin du jeu

/// Ce que le jeu affiche du bâti et du décor (mesures : avec et sans bâti, une famille de modèles seule).
#[derive(Debug, Clone, PartialEq, Default)]
pub enum FiltreBati {
    /// Tout : blocs, modèles des bâtiments, décor.
    #[default]
    Tout,
    /// Rien.
    Aucun,
    /// Seulement les bâtiments modélisés dont l'identifiant de fiche contient l'un de ces textes (modèle et bloc
    /// lointain), sans décor.
    Fiches(Vec<String>),
}

impl FiltreBati {
    /// Le bâtiment est-il affiché ?
    pub fn batiment(&self, b: &Batiment) -> bool {
        match self {
            Self::Tout => true,
            Self::Aucun => false,
            Self::Fiches(f) => b
                .modele
                .as_ref()
                .is_some_and(|m| f.iter().any(|x| m.fiche.contains(x.as_str()))),
        }
    }

    /// Le décor est-il affiché ?
    pub fn decor(&self) -> bool {
        *self == Self::Tout
    }
}

/// Réglages du bâti et du décor dans le jeu. Changer ces réglages refait tout.
#[derive(Resource, Debug, Clone)]
pub struct ReglagesBati {
    /// Dossier des modèles de bâtiments dans les assets de l'hôte (chemins `fiche.fichier` relatifs à ce dossier ;
    /// le même que [`crate::Options::racine_modeles`]). L'éditeur : `batiments`.
    pub dossier_batiments: String,
    /// Dossier des modèles du décor dans les assets de l'hôte (le dossier [`crate::DOSSIER_BIBLIOTHEQUE`] de
    /// [`crate::Options::racine_decor`]). L'éditeur : `bibliotheque`.
    pub dossier_decor: String,
    /// Dossier des textures des blocs : `<dossier>/{facade,toit}/{diff,nor_gl,arm}.png`. L'éditeur : `textures`.
    pub dossier_textures: String,
    /// Ce qui est affiché.
    pub filtre: FiltreBati,
    /// Fin du décor par taille à l'écran (E-41 b) : un objet du décor disparaît quand son diamètre fait moins de ce
    /// nombre de pixels à l'écran de référence ([`crate::distances::fin_a_l_ecran`]). 0 : fin à 600 m pour tous.
    pub pixels_fin: f32,
}

impl Default for ReglagesBati {
    fn default() -> Self {
        Self {
            dossier_batiments: "batiments".into(),
            dossier_decor: crate::DOSSIER_BIBLIOTHEQUE.into(),
            dossier_textures: "textures".into(),
            filtre: FiltreBati::Tout,
            pixels_fin: PIXELS_FIN_DEFAUT,
        }
    }
}

/// État du bâti et du décor du jeu (diagnostic).
#[derive(Resource, Default)]
pub struct BatiJeu {
    /// Révision du monde dont les blocs sont faits.
    revision: Option<u64>,
    /// Génération : croît à chaque reconstruction.
    generation: u64,
    materiaux: Option<MateriauxBati>,
    /// Images en attente de mipmaps, avec le matériau à rafraîchir ensuite.
    images: Vec<(Handle<Image>, Handle<StandardMaterial>)>,
    /// Streaming (E3, `crate::flux`) : bâtiments modélisés et objets du décor, rangés par chunk à chaque
    /// révision ; les flux disent quoi créer et retirer autour de l'œil, dans le budget de l'image.
    index_bati: Index<Id>,
    flux_bati: Option<Flux<Id>>,
    index_decor: Index<Id>,
    flux_decor: Option<Flux<Id>>,
    modeles: HashMap<Id, Entity>,
    decor: HashMap<Id, Entity>,
    /// Modèles créés dont la scène n'est pas encore prête.
    en_attente: HashSet<Entity>,
    /// Catégorie d'affichage des objets du décor prêts (lue dans leur taille).
    categories: HashMap<Entity, Categorie>,
    nb_blocs: usize,
    nb_cases: usize,
}

impl BatiJeu {
    /// Bâtiments dessinés en bloc (tous ceux du filtre : un bâtiment modélisé a aussi son bloc lointain).
    pub fn nb_blocs(&self) -> usize {
        self.nb_blocs
    }

    /// Cases du bâti en blocs (deux maillages au plus par case et par sorte : toits, murs).
    pub fn nb_cases(&self) -> usize {
        self.nb_cases
    }

    /// Modèles de bâtiments créés autour de l'œil.
    pub fn nb_modeles_bati(&self) -> usize {
        self.modeles.len()
    }

    /// Racine du modèle du bâtiment `id`, s'il est créé (autour de l'œil). La racine porte aussi
    /// [`ModeleBatiment`] ; ses nœuds portent [`NoeudModele`] quand la scène est prête.
    pub fn modele(&self, id: Id) -> Option<Entity> {
        self.modeles.get(&id).copied()
    }

    /// Modèles du décor créés autour de l'œil.
    pub fn nb_modeles_decor(&self) -> usize {
        self.decor.len()
    }

    /// Objets du décor prêts, par catégorie d'affichage (diagnostic des mesures E-41).
    pub fn decor_par_categorie(&self) -> BTreeMap<Categorie, usize> {
        let mut n = BTreeMap::new();
        for c in self.categories.values() {
            *n.entry(*c).or_default() += 1;
        }
        n
    }

    /// Blocs faits, aucune création ni retrait en attente, et scènes de tous les modèles créés prêtes.
    pub fn pret(&self) -> bool {
        let vide = |f: &Option<Flux<Id>>| f.as_ref().is_none_or(|f| f.en_attente() == (0, 0));
        self.revision.is_some()
            && self.en_attente.is_empty()
            && vide(&self.flux_bati)
            && vide(&self.flux_decor)
    }

    /// Créations et retraits de modèles en attente (bâti + décor), pour le diagnostic et les mesures.
    pub fn en_file(&self) -> (usize, usize) {
        [&self.flux_bati, &self.flux_decor]
            .into_iter()
            .flatten()
            .map(Flux::en_attente)
            .fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1))
    }
}

#[derive(Clone)]
struct MateriauxBati {
    toit: Handle<StandardMaterial>,
    facade: Handle<StandardMaterial>,
    /// Jupe des fondations (F2 c).
    beton: Handle<StandardMaterial>,
}

/// Entité du bâti ou du décor du jeu (retirée quand le monde ou les réglages changent).
#[derive(Component, Debug, Clone, Copy)]
pub struct PartieBati;

/// Racine d'un modèle posé : sa catégorie d'affichage, ou `None` pour un objet du décor (catégorie lue dans sa
/// taille quand la scène est prête).
#[derive(Component, Debug, Clone, Copy)]
struct ModeleMonde(Option<Categorie>);

/// Racine du modèle d'un bâtiment modélisé : son identifiant sur la carte (celui de
/// [`crate::PorteCollision::batiment`]). Pas posé sur le décor : un objet du décor porte [`ModeleDecor`].
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ModeleBatiment(pub Id);

/// Racine du modèle d'un objet du décor posé : son identifiant sur la carte (clé de [`crate::Monde::decor`]). Ses
/// nœuds portent [`NoeudModele`] quand la scène est prête. Pas posé sur un bâtiment.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ModeleDecor(pub Id);

/// Identité sur la carte de la racine d'un modèle posé ([`poser`]).
#[derive(Debug, Clone, Copy)]
enum IdentitePose {
    /// Bâtiment : la racine reçoit [`ModeleBatiment`].
    Batiment(Id),
    /// Objet du décor : la racine reçoit [`ModeleDecor`].
    Decor(Id),
}

/// Entité d'un nœud du `.glb` d'un modèle posé (bâtiment ou décor) : son indice `nodes[k]` dans le fichier (celui
/// de [`crate::PorteCollision::indice_noeud`]). Posé quand la scène est prête, sur les entités de nœud seulement
/// (pas sur les primitives de maillage ni sur les lumières).
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct NoeudModele(pub usize);

/// Asset `Gltf` d'un modèle posé, gardé tant que le modèle vit : Bevy peut recréer l'instance de scène (un
/// `AssetEvent::Modified` du `WorldAsset` qui passe l'anti-rebond de `bevy_world_serialization` détruit puis recrée
/// les entités et émet une nouvelle [`WorldInstanceReady`]) ; les entités neuves doivent être numérotées aussi.
/// Le `Gltf` est partagé par toutes les poses du même fichier, et la scène tient déjà ses maillages et matériaux.
#[derive(Component)]
struct SourceGltf(Handle<Gltf>);

/// Bâti et décor du jeu, lus dans [`MondeCharge`] (monde construit avec [`crate::Options::racine_modeles`] et
/// [`crate::Options::racine_decor`] pour les modèles ; sans elles, des blocs seulement). L'hôte ajoute aussi
/// `mcf_meteo::McfMateriauMeteoPlugin` (les modèles portent `mcf_meteo::ObjetMeteo`, comme dans l'éditeur) et
/// [`super::McfTerrainPlugin`]`<MondeCharge>` (l'œil du terrain place les modèles).
pub struct McfBatiPlugin;

impl Plugin for McfBatiPlugin {
    fn build(&self, app: &mut App) {
        if !app.is_plugin_added::<McfMipmapsModelesPlugin>() {
            app.add_plugins(McfMipmapsModelesPlugin);
        }
        if !app.is_plugin_added::<McfLodAutoPlugin>() {
            app.add_plugins(McfLodAutoPlugin);
        }
        if !app.is_plugin_added::<McfFusionPlugin>() {
            app.add_plugins(McfFusionPlugin);
        }
        // Lueur de la ville au-dessus des quartiers (E10, étape 2) : zones tirées du bâti de `MondeCharge`.
        if !app.is_plugin_added::<super::McfLueurPlugin>() {
            app.add_plugins(super::McfLueurPlugin);
        }
        app.init_resource::<ReglagesBati>()
            .init_resource::<BatiJeu>()
            .add_systems(
                Update,
                (
                    dossiers_mipmaps.run_if(resource_changed::<ReglagesBati>),
                    materiaux,
                    completer_mipmaps,
                    construire,
                    synchroniser,
                )
                    .chain()
                    .after(TerrainSet),
            );
    }
}

/// Textures des modèles du bâti et du décor : mipmaps (E-41 c, [`McfMipmapsModelesPlugin`]).
fn dossiers_mipmaps(reglages: Res<ReglagesBati>, mut dossiers: ResMut<DossiersModeles>) {
    let d = DossiersModeles(vec![
        reglages.dossier_batiments.clone(),
        reglages.dossier_decor.clone(),
    ]);
    if *dossiers != d {
        *dossiers = d;
    }
}

/// Matériaux texturés des blocs (ceux de l'éditeur : façade répétée tous les 3 m, toit tous les 4 m).
fn materiaux(
    assets: Res<AssetServer>,
    reglages: Res<ReglagesBati>,
    mut etat: ResMut<BatiJeu>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    if etat.materiaux.is_some() {
        return;
    }
    let mut attente = Vec::new();
    let mut faire = |role: &str, repetition_m: f32| -> Handle<StandardMaterial> {
        // Règle des maillages locaux : la répétition divise 60 m (`super::repetition_valide`).
        debug_assert!(
            super::repetition_valide(repetition_m),
            "{role} : répétition de {repetition_m} m"
        );
        let image = |carte: &str, srgb: bool| -> Handle<Image> {
            assets
                .load_builder()
                .with_settings(move |s: &mut ImageLoaderSettings| {
                    s.is_srgb = srgb;
                    s.sampler = echantillonneur_repete();
                })
                .load(format!("{}/{role}/{carte}.png", reglages.dossier_textures))
        };
        let (diff, nor, arm) = (image("diff", true), image("nor_gl", false), image("arm", false));
        let mat = materials.add(StandardMaterial {
            base_color: Color::WHITE,
            base_color_texture: Some(diff.clone()),
            normal_map_texture: Some(nor.clone()),
            // ARM = occlusion (R), rugosité (G), métal (B) : la convention glTF que suit Bevy.
            metallic_roughness_texture: Some(arm.clone()),
            occlusion_texture: Some(arm.clone()),
            perceptual_roughness: 1.0,
            metallic: 0.0,
            uv_transform: Affine2::from_scale(Vec2::splat(1.0 / repetition_m)),
            ..default()
        });
        for i in [diff, nor, arm] {
            attente.push((i, mat.clone()));
        }
        mat
    };
    let facade = faire("facade", 3.0);
    let toit = faire("toit", 4.0);
    // Béton coulé des fondations (`<dossier_textures>/fondation`, Concrete Wall 009), répété tous les 3 m comme la
    // façade.
    let beton = faire("fondation", 3.0);
    etat.images = attente;
    etat.materiaux = Some(MateriauxBati { toit, facade, beton });
}

/// Échantillonneur des textures des matériaux du bâti et du béton : répété, linéaire, anisotrope.
pub fn echantillonneur_repete() -> ImageSampler {
    ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        mipmap_filter: ImageFilterMode::Linear,
        anisotropy_clamp: 8,
        ..default()
    })
}

/// Copie **propre au matériau** de l'image source chargée `source` : échantillonneur répété, envoyée au GPU
/// (`RenderAssetUsages::RENDER_WORLD`, sans garder une deuxième copie CPU), mipmaps ajoutées si elle n'en a pas. `None` : pas de données, ou format autre
/// que RGBA 8 bits.
///
/// Pourquoi une copie : Bevy partage une image par chemin, avec les réglages du **premier** chargement. La peinture
/// du sol charge les mêmes fichiers (`textures/sol/beton`…) en `MAIN_WORLD` seulement, pour ses tableaux de
/// textures. Si elle passe la première, le béton recevait une image jamais envoyée au GPU : matériau jamais prêt,
/// jupes, talus et escaliers jamais dessinés, sans aucun message (défaut vu à l'écran le 2026-12-13). La copie
/// rend aussi la source intacte (pas de mipmaps ajoutées en place sous les tableaux de la peinture).
pub fn image_de_materiau(source: &Image) -> Option<Image> {
    let srgb = match source.texture_descriptor.format {
        TextureFormat::Rgba8UnormSrgb => true,
        TextureFormat::Rgba8Unorm => false,
        _ => return None,
    };
    let data = source.data.as_ref()?;
    let mut copie = source.clone();
    copie.sampler = echantillonneur_repete();
    copie.asset_usage = RenderAssetUsages::RENDER_WORLD;
    if copie.texture_descriptor.mip_level_count == 1
        && let Some((chaine, niveaux)) = mipmaps(data, source.width(), source.height(), srgb)
    {
        copie.data = Some(chaine);
        copie.texture_descriptor.mip_level_count = niveaux;
    }
    Some(copie)
}

/// Relie les images en attente (source chargée, matériau) : chaque matériau reçoit sa copie ([`image_de_materiau`])
/// à la place de la source, dans tous ses emplacements de texture. Garde les paires dont la source n'est pas encore
/// chargée. Format refusé : avertissement (préfixe `contexte`), le matériau garde la source.
pub fn relier_images_materiaux(
    attente: &mut Vec<(Handle<Image>, Handle<StandardMaterial>)>,
    images: &mut Assets<Image>,
    materials: &mut Assets<StandardMaterial>,
    contexte: &str,
) {
    attente.retain(|(h, mat)| {
        let Some(source) = images.get(h) else {
            return true;
        };
        let Some(copie) = image_de_materiau(source) else {
            warn!(
                "{contexte} : texture {:?} au format {:?}, gardée telle quelle",
                h.path(),
                source.texture_descriptor.format
            );
            return false;
        };
        let nouvelle = images.add(copie);
        if let Some(mut m) = materials.get_mut(mat) {
            let m = &mut *m;
            for t in [
                &mut m.base_color_texture,
                &mut m.normal_map_texture,
                &mut m.metallic_roughness_texture,
                &mut m.occlusion_texture,
            ] {
                if t.as_ref().is_some_and(|x| x.id() == h.id()) {
                    *t = Some(nouvelle.clone());
                }
            }
        }
        false
    });
}

/// Donne à chaque matériau du bâti sa copie des images chargées ([`relier_images_materiaux`]).
fn completer_mipmaps(
    mut etat: ResMut<BatiJeu>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    if etat.images.is_empty() {
        return;
    }
    relier_images_materiaux(&mut etat.images, &mut images, &mut materials, "bâti");
}

/// Tampon de maillage à couleurs par sommet (toits ou murs d'une case).
#[derive(Default)]
struct TamponBloc {
    /// Repère local des sommets (`docs/origine-rendu.md`, étape 1). Par défaut : repère du monde.
    repere: RepereMaillage,
    pos: Vec<[f32; 3]>,
    nor: Vec<[f32; 3]>,
    col: Vec<[f32; 4]>,
    /// Coordonnées de texture en mètres.
    uv: Vec<[f32; 2]>,
    tan: Vec<[f32; 4]>,
    idx: Vec<u32>,
}

impl TamponBloc {
    /// Tampon vide dont les sommets sont relatifs à `repere`.
    fn dans(repere: RepereMaillage) -> Self {
        Self {
            repere,
            ..Default::default()
        }
    }

    /// Toit : plaquage vu du dessus, comme l'éditeur.
    fn toit(&mut self, m: &Maillage, couleur: [f32; 4]) {
        let base = self.pos.len() as u32;
        let repere = self.repere;
        self.pos.extend(m.positions.iter().map(|p| repere.local(*p)));
        let normales: Vec<[f32; 3]> = if m.normales.len() == m.positions.len() {
            m.normales.iter().map(|n| n.map(|c| c as f32)).collect()
        } else {
            vec![[0.0, 1.0, 0.0]; m.positions.len()]
        };
        self.tan
            .extend(normales.iter().map(|n| tangente_sol(Vec3::from_array(*n))));
        self.nor.extend(normales);
        self.uv
            .extend(m.positions.iter().map(|p| repere.uv_local([p[0], p[2]])));
        self.col.extend(std::iter::repeat_n(couleur, m.positions.len()));
        self.idx.extend(m.indices.iter().map(|i| i + base));
    }

    /// Mur déjà dans le repère du tampon, deux triangles orientés vers sa normale.
    fn mur(&mut self, mur: &MurBloc, couleur: [f32; 4]) {
        for k in [[0, 1, 2], [0, 2, 3]] {
            let p = k.map(|i| mur.coins[i]);
            let base = self.pos.len() as u32;
            let direct = (p[1] - p[0]).cross(p[2] - p[0]).dot(mur.normale) >= 0.0;
            for i in k {
                self.pos.push(mur.coins[i].to_array());
                self.nor.push(mur.normale.to_array());
                self.uv.push(mur.uv[i].to_array());
                self.tan.push(mur.tangente);
                self.col.push(couleur);
            }
            if direct {
                self.idx.extend([base, base + 1, base + 2]);
            } else {
                self.idx.extend([base, base + 2, base + 1]);
            }
        }
    }

    /// Jupe, talus (entaillé), escaliers ou rampes d'une fondation : triangles quelconques (pas seulement des
    /// quadrilatères depuis F5 b), une tangente par sommet tirée des coordonnées de texture ([`tangentes_par_uv`]).
    fn jupe(&mut self, j: &Jupe) {
        let base = self.pos.len() as u32;
        self.tan
            .extend(tangentes_par_uv(&j.positions, &j.normales, &j.uv, &j.indices));
        let repere = self.repere;
        self.pos
            .extend(j.positions.iter().map(|p| repere.local(p.map(f64::from))));
        self.nor.extend_from_slice(&j.normales);
        self.uv.extend_from_slice(&j.uv);
        self.col.extend(std::iter::repeat_n([1.0; 4], j.positions.len()));
        self.idx.extend(j.indices.iter().map(|i| i + base));
    }

    fn vide(&self) -> bool {
        self.idx.is_empty()
    }

    fn maillage(self) -> Mesh {
        Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.pos)
            .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, self.nor)
            .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, self.col)
            .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, self.uv)
            .with_inserted_attribute(Mesh::ATTRIBUTE_TANGENT, self.tan)
            .with_inserted_indices(Indices::U32(self.idx))
    }
}

/// Case du bâti en blocs qui contient `p`.
fn case_de(p: P2) -> (i64, i64) {
    (
        (p[0] / MORCEAU_BATI_M).floor() as i64,
        (p[1] / MORCEAU_BATI_M).floor() as i64,
    )
}

/// Refait les blocs (une fois par monde ou par changement des réglages) et retire tous les modèles.
fn construire(
    mut commands: Commands,
    monde: Option<Res<MondeCharge>>,
    reglages: Res<ReglagesBati>,
    mut etat: ResMut<BatiJeu>,
    mut meshes: ResMut<Assets<Mesh>>,
    parties: Query<Entity, With<PartieBati>>,
) {
    let Some(monde) = monde else {
        return;
    };
    let Some(mats) = etat.materiaux.clone() else {
        return;
    };
    let m = &monde.0;
    if etat.revision == Some(m.revision()) && !reglages.is_changed() {
        return;
    }
    for e in &parties {
        commands.entity(e).despawn();
    }
    etat.modeles.clear();
    etat.decor.clear();
    etat.en_attente.clear();
    etat.categories.clear();
    etat.generation += 1;
    etat.revision = Some(m.revision());
    // Index du streaming : candidats seulement (filtre, modèle, fiche `-col`, fichier connu), un parcours par
    // révision au lieu d'un à chaque changement de case de l'œil.
    etat.index_bati = Index::construire(
        m.batiments()
            .iter()
            .filter(|(_, b)| reglages.filtre.batiment(b) && m.en_modele(b))
            .filter(|(_, b)| b.modele.as_ref().is_some_and(|p| m.fiche(&p.fiche).is_some()))
            .map(|(id, b)| (*id, b.centre())),
    );
    etat.index_decor = if reglages.filtre.decor() {
        Index::construire(
            m.decor()
                .iter()
                .filter(|(_, o)| m.fichier_decor(&o.modele).is_some())
                .map(|(id, o)| (*id, o.position)),
        )
    } else {
        Index::default()
    };
    etat.flux_bati = Some(Flux::nouveau(f64::from(PORTEE_MODELE_M)));
    etat.flux_decor = Some(Flux::nouveau(f64::from(PORTEE_DECOR_M)));
    // E-42 : un avertissement par fiche sans `-col` fixe, à chaque monde chargé.
    for fiche in m.fiches_en_bloc() {
        warn!(
            "bâti : la fiche {fiche:?} n'a aucun maillage -col fixe : ses bâtiments sont dessinés en bloc plein"
        );
    }
    let relief = m.terrain();
    let mut cases: BTreeMap<(i64, i64), Vec<(Id, &Batiment)>> = BTreeMap::new();
    for (id, b) in m.batiments().iter().filter(|(_, b)| reglages.filtre.batiment(b)) {
        cases.entry(case_de(b.centre())).or_default().push((*id, b));
    }
    // Bâtiment modélisé : de près le modèle, de loin son bloc (fondu entre les deux), comme l'éditeur.
    let portee = VisibilityRange {
        start_margin: 0.0..0.0,
        end_margin: (PORTEE_BLOC_M - FONDU_BLOC_M)..PORTEE_BLOC_M,
        use_aabb: true,
    };
    let portee_lod = VisibilityRange {
        start_margin: (PORTEE_MODELE_M - FONDU_MODELE_M)..PORTEE_MODELE_M,
        ..portee.clone()
    };
    // Jupe des fondations (F2 c) : avec le modèle, jusqu'à sa portée (au-delà, le bloc la couvre).
    let portee_jupe = VisibilityRange {
        start_margin: 0.0..0.0,
        end_margin: (PORTEE_MODELE_M - FONDU_MODELE_M)..PORTEE_MODELE_M,
        use_aabb: true,
    };
    // Portes de chaque bâtiment (coordonnées du monde) : escaliers (F3) et rampes (F4) des fondations.
    let mut portes_par_batiment: BTreeMap<Id, Vec<&crate::PorteCollision>> = BTreeMap::new();
    for p in m.portes() {
        portes_par_batiment.entry(p.batiment).or_default().push(p);
    }
    let (mut nb_blocs, nb_cases) = (0usize, cases.len());
    for ((cx, cz), liste) in cases {
        // Repère local de la case : son centre (exact en `f32` : multiple de 256 m), à la hauteur du terrain.
        let coin = [cx as f64 * MORCEAU_BATI_M, cz as f64 * MORCEAU_BATI_M];
        let y = relief.hauteur([coin[0] + MORCEAU_BATI_M * 0.5, coin[1] + MORCEAU_BATI_M * 0.5]);
        let repere = RepereMaillage::autour(
            [coin[0], y, coin[1]],
            [coin[0] + MORCEAU_BATI_M, y, coin[1] + MORCEAU_BATI_M],
        );
        let transform = Transform::from_translation(repere.translation());
        let tampon = || TamponBloc::dans(repere);
        let mut lots = [(tampon(), tampon()), (tampon(), tampon())];
        let mut jupes = tampon();
        for (id, b) in liste {
            let assise = m.assise(id);
            let Some(g) = bloc_murs_locaux(b, assise, relief, repere) else {
                continue;
            };
            // Même règle que l'index des collisions : sans bibliothèque, un bâtiment modélisé est un bloc plein
            // (dessiné sans fondu, avec sa collision de bloc).
            let modele = m.en_modele(b);
            // Bâtiment modélisé avec fondation : jupe ou talus du terrain final à la dalle, escaliers et rampes aux
            // portes (même géométrie que sa collision).
            if modele && let Some(a) = assise {
                let portes = || portes_par_batiment.get(&id).into_iter().flatten().copied();
                let terrain = |p: P2| relief.hauteur(p);
                // Portes extérieures de la fiche (porte en retrait de plus de 2 m), comme la collision.
                let ext = b
                    .modele
                    .as_ref()
                    .and_then(|mp| m.fiche(&mp.fiche))
                    .map_or(&[][..], |f| f.portes_exterieures.as_slice());
                let e = if b.fondation.is_some_and(|f| f.escaliers) {
                    escaliers_ext(&a.empreinte, a.y0, portes(), ext, terrain)
                } else {
                    None
                };
                // Rampes aux portes de garage (F4) : montantes et amont creusées (F4 b), comme la collision.
                let r = if b.fondation.is_some_and(|f| f.rampes) {
                    rampes_ext(&a.empreinte, a.y0, portes(), ext, terrain, m.couloirs(id))
                } else {
                    None
                };
                // Talus entaillé sous les escaliers et les rampes (F5 b).
                let entailles = passages(e.as_ref(), r.as_ref());
                if let Some(j) = socle(&a.empreinte, a.y0, b.fondation.as_ref(), terrain, &entailles) {
                    jupes.jupe(&j);
                }
                for maillage in e.iter().map(|e| &e.maillage).chain(r.iter().map(|r| &r.maillage)) {
                    jupes.jupe(maillage);
                }
            }
            let (toits, murs) = &mut lots[usize::from(modele)];
            toits.toit(&g.toit, lin_f([200.0 / 255.0, 198.0 / 255.0, 194.0 / 255.0]));
            let teinte = teinte_facade(b.famille);
            for mur in &g.murs {
                murs.mur(mur, teinte);
            }
            nb_blocs += 1;
        }
        for (modele, (toits, murs)) in lots.into_iter().enumerate() {
            for (lot, mat) in [(toits, &mats.toit), (murs, &mats.facade)] {
                if lot.vide() {
                    continue;
                }
                let mesh = lot.maillage();
                let portee = if modele == 1 {
                    portee_lod.clone()
                } else {
                    portee.clone()
                };
                commands.spawn((
                    PartieBati,
                    Mesh3d(meshes.add(mesh)),
                    MeshMaterial3d(mat.clone()),
                    transform,
                    portee,
                ));
            }
        }
        if !jupes.vide() {
            let mesh = jupes.maillage();
            commands.spawn((
                PartieBati,
                Mesh3d(meshes.add(mesh)),
                MeshMaterial3d(mats.beton.clone()),
                transform,
                portee_jupe.clone(),
            ));
        }
    }
    etat.nb_blocs = nb_blocs;
    etat.nb_cases = nb_cases;
}

/// Créations de modèles au plus par image (bâti et décor ensemble) : départ de la spec `streaming-bati.md`.
pub const CREATIONS_PAR_IMAGE: usize = 32;
/// Temps du fil principal au plus par image pour créer et retirer des modèles (ms).
pub const BUDGET_IMAGE_MS: f64 = 1.0;
/// Retraits au plus par image (un retrait coûte peu, mais 10 000 d'un coup gèlent une image).
pub const RETRAITS_PAR_IMAGE: usize = 256;

/// Crée et retire les modèles autour de l'œil du terrain avec [`Flux`] : le plus proche d'abord, dans le budget
/// de l'image ([`CREATIONS_PAR_IMAGE`], [`BUDGET_IMAGE_MS`], [`RETRAITS_PAR_IMAGE`]) ; le reste attend l'image
/// suivante. Un œil plus haut que la portée d'une catégorie retire tous ses modèles.
fn synchroniser(
    mut commands: Commands,
    assets: Res<AssetServer>,
    monde: Option<Res<MondeCharge>>,
    reglages: Res<ReglagesBati>,
    terrain: Res<TerrainRendu>,
    mut etat: ResMut<BatiJeu>,
) {
    let Some(monde) = monde else {
        return;
    };
    let m = &monde.0;
    if etat.revision != Some(m.revision()) {
        return;
    }
    let (sol, hauteur) = terrain
        .oeil
        .as_ref()
        .map_or((Vec3::ZERO, f32::INFINITY), |o| (o.sol, o.hauteur));
    let oeil = |portee: f32| (hauteur < portee).then_some([f64::from(sol.x), f64::from(sol.z)]);
    let relief = m.terrain();
    let etat = &mut *etat;
    let (Some(flux_bati), Some(flux_decor)) = (etat.flux_bati.as_mut(), etat.flux_decor.as_mut()) else {
        return;
    };
    flux_bati.mettre_a_jour(&etat.index_bati, oeil(PORTEE_MODELE_M));
    flux_decor.mettre_a_jour(&etat.index_decor, oeil(PORTEE_DECOR_M));

    for (flux, modeles) in [
        (&mut *flux_bati, &mut etat.modeles),
        (&mut *flux_decor, &mut etat.decor),
    ] {
        for _ in 0..RETRAITS_PAR_IMAGE {
            let Some(id) = flux.prochain_retrait() else { break };
            if let Some(e) = modeles.remove(&id) {
                etat.en_attente.remove(&e);
                etat.categories.remove(&e);
                commands.entity(e).despawn();
            }
        }
    }

    let debut = std::time::Instant::now();
    let mut crees = 0;
    while crees < CREATIONS_PAR_IMAGE && debut.elapsed().as_secs_f64() * 1000.0 < BUDGET_IMAGE_MS {
        // Bâtiments d'abord (plus gros à l'écran), puis le décor.
        if let Some(id) = flux_bati.prochain() {
            let pose = m.batiments().get(&id).and_then(|b| {
                let fiche = m.fiche(&b.modele.as_ref()?.fiche)?;
                let dalle = dalle_modele(b, m.assise(id), relief);
                Some((placement_batiment_dalle(fiche, b, dalle)?, &fiche.fichier))
            });
            // Bâtiment sans pose possible (fiche invalide) : marqué vivant sans entité, il ne revient pas en file.
            let Some((t, fichier)) = pose else { continue };
            let chemin = chemin_modele(&reglages.dossier_batiments, fichier);
            let e = poser(
                &mut commands,
                &assets,
                chemin,
                t,
                ModeleMonde(Some(Categorie::Batiment)),
                IdentitePose::Batiment(id),
            );
            etat.modeles.insert(id, e);
            etat.en_attente.insert(e);
        } else if let Some(id) = flux_decor.prochain() {
            let Some((o, fichier)) = m
                .decor()
                .get(&id)
                .and_then(|o| Some((o, m.fichier_decor(&o.modele)?)))
            else {
                continue;
            };
            let t = placement_decor(o, relief.hauteur(o.position));
            let chemin = chemin_modele(&reglages.dossier_decor, fichier);
            let e = poser(
                &mut commands,
                &assets,
                chemin,
                t,
                ModeleMonde(None),
                IdentitePose::Decor(id),
            );
            etat.decor.insert(id, e);
            etat.en_attente.insert(e);
        } else {
            break;
        }
        crees += 1;
    }
}

/// Chemin d'asset du modèle `fichier` (chemin vérifié sur le disque) dans le dossier `dossier` des assets de l'hôte.
/// Construit comme un chemin de fichier, **sans analyse du texte** : un `#` ou un `://` dans le nom reste dans le
/// nom (une chaîne passée à `AssetServer::load` serait coupée en source, chemin et étiquette, et Bevy chargerait un
/// autre fichier que celui vérifié).
pub fn chemin_modele(dossier: &str, fichier: &str) -> AssetPath<'static> {
    AssetPath::from_path_buf(PathBuf::from(format!("{dossier}/{fichier}")))
}

/// Crée la racine d'un modèle (scène 0 du `.glb` `chemin`, dans les assets de l'hôte) ; `identite` : bâtiment de la
/// carte ([`ModeleBatiment`]) ou objet du décor ([`ModeleDecor`]).
fn poser(
    commands: &mut Commands,
    assets: &AssetServer,
    chemin: AssetPath<'static>,
    t: Transform,
    modele: ModeleMonde,
    identite: IdentitePose,
) -> Entity {
    // Scène posée par `McfFusionPlugin` quand le `.glb` est chargé (sous-maillages fusionnés par matériau, E3).
    let a_fusionner = ModeleAFusionner::charger(assets, chemin);
    let mut e = commands.spawn((
        PartieBati,
        modele,
        SourceGltf(a_fusionner.gltf().clone()),
        a_fusionner,
        // Mouillé, neige sur le dessus, givre : matériaux du modèle convertis par mcf_meteo.
        mcf_meteo::ObjetMeteo,
        // Vitres allumées la nuit (mcf_ambiance, sans effet si `McfAmbiancePlugin` n'est pas ajouté).
        mcf_ambiance::fenetres::AdopterFenetres,
        t,
    ));
    match identite {
        IdentitePose::Batiment(id) => e.insert(ModeleBatiment(id)),
        IdentitePose::Decor(id) => e.insert(ModeleDecor(id)),
    };
    e.observe(preparer).observe(numeroter).id()
}

/// Apparie les nœuds du `.glb` sous la racine d'un modèle posé. Le chargeur glTF de Bevy
/// (`bevy_gltf/src/loader/mod.rs`, « world_root ») met les nœuds racines du fichier SOUS une entité de scène
/// nommée d'après la scène (« Scene », « Scene0 »…), elle-même enfant de la racine posée : l'appariement part donc
/// de chaque enfant de la racine. Repli : nœuds directement sous la racine (arbre sans entité de scène).
fn apparier_scene<E: Copy>(
    racine: E,
    noeuds: &HashMap<usize, NoeudLu>,
    fils: &impl Fn(E) -> Vec<E>,
    nom: &impl Fn(E, &str) -> bool,
) -> Vec<(E, usize)> {
    let mut paires: Vec<(E, usize)> = fils(racine)
        .into_iter()
        .flat_map(|scene| apparier(scene, noeuds, fils, nom))
        .collect();
    if paires.is_empty() {
        paires = apparier(racine, noeuds, fils, nom);
    }
    paires
}

/// Nœud du `.glb` pour l'appariement : nom (celui que Bevy donne à l'entité) et enfants, dans l'ordre du fichier.
struct NoeudLu {
    nom: String,
    enfants: Vec<usize>,
}

/// Apparie les nœuds du `.glb` (`noeuds` : indice → nœud) et les entités de la scène sous `racine` : à chaque niveau,
/// un nœud prend la première entité sœur libre de même nom (Bevy crée les entités dans l'ordre du fichier ; deux
/// sœurs de même nom restent dans leur ordre). Racines de la scène : nœuds qui ne sont l'enfant d'aucun autre, par
/// indice croissant. `fils` rend les entités de nœud d'une entité (primitives et lumières écartées). Rend
/// (entité, indice) ; un nœud sans entité est ignoré.
fn apparier<E: Copy>(
    racine: E,
    noeuds: &HashMap<usize, NoeudLu>,
    fils: &impl Fn(E) -> Vec<E>,
    nom: &impl Fn(E, &str) -> bool,
) -> Vec<(E, usize)> {
    let enfants: HashSet<usize> = noeuds.values().flat_map(|n| n.enfants.iter().copied()).collect();
    let mut racines: Vec<usize> = noeuds.keys().copied().filter(|k| !enfants.contains(k)).collect();
    racines.sort_unstable();
    let mut paires = Vec::new();
    let mut pile = vec![(racine, racines)];
    while let Some((e, indices)) = pile.pop() {
        let sous = fils(e);
        let mut pris = vec![false; sous.len()];
        for k in indices {
            let Some(n) = noeuds.get(&k) else {
                continue;
            };
            let Some(j) = (0..sous.len()).find(|&j| !pris[j] && nom(sous[j], &n.nom)) else {
                continue;
            };
            pris[j] = true;
            paires.push((sous[j], k));
            pile.push((sous[j], n.enfants.clone()));
        }
    }
    paires
}

/// Scène d'un modèle prête : [`NoeudModele`] sur chaque entité de nœud ([`apparier_scene`]), à CHAQUE
/// [`WorldInstanceReady`] : la première instance et chaque instance recréée par Bevy (voir [`SourceGltf`]).
#[allow(clippy::type_complexity)]
fn numeroter(
    pret: On<WorldInstanceReady>,
    mut commands: Commands,
    sources: Query<&SourceGltf>,
    gltfs: Res<Assets<Gltf>>,
    noeuds_gltf: Res<Assets<GltfNode>>,
    enfants: Query<&Children>,
    noms: Query<&Name>,
    autres: Query<
        (),
        Or<(
            With<Mesh3d>,
            With<PointLight>,
            With<SpotLight>,
            With<DirectionalLight>,
        )>,
    >,
) {
    let racine = pret.event_target();
    let Ok(source) = sources.get(racine) else {
        return;
    };
    // `SourceGltf` reste sur la racine : une instance recréée par Bevy repasse ici (voir [`SourceGltf`]).
    let Some(gltf) = gltfs.get(&source.0) else {
        warn!("bâti : modèle prêt sans son asset glTF, nœuds non numérotés");
        return;
    };
    let noeuds: HashMap<usize, NoeudLu> = gltf
        .nodes
        .iter()
        .filter_map(|h| noeuds_gltf.get(h))
        .map(|n| {
            let enfants = n
                .children
                .iter()
                .filter_map(|c| noeuds_gltf.get(c))
                .map(|c| c.index)
                .collect();
            (
                n.index,
                NoeudLu {
                    nom: n.name.clone(),
                    enfants,
                },
            )
        })
        .collect();
    let fils = |e: Entity| -> Vec<Entity> {
        enfants
            .get(e)
            .map(|c| c.iter().filter(|f| !autres.contains(*f)).collect())
            .unwrap_or_default()
    };
    let nom = |e: Entity, n: &str| noms.get(e).is_ok_and(|x| x.as_str() == n);
    let paires = apparier_scene(racine, &noeuds, &fils, &nom);
    if paires.is_empty() && !noeuds.is_empty() {
        warn!(
            "bâti : aucun nœud du modèle reconnu sous sa racine ({} nœuds dans le glTF)",
            noeuds.len()
        );
    }
    for (e, k) in paires {
        commands.entity(e).insert(NoeudModele(k));
    }
}

/// Pose de l'entité `e` dans le repère de la racine : produit des poses locales, de `e` jusqu'à la racine (exclue).
/// `None` : `e` ou l'un de ses parents est un maillage de collision (`-col` dans le nom), ou la chaîne est coupée.
fn pose_dans_racine(
    e: Entity,
    racine: Entity,
    noms: &Query<&Name>,
    poses: &Query<(&Transform, Option<&ChildOf>)>,
) -> Option<Affine3A> {
    let mut pose = Affine3A::IDENTITY;
    let mut n = e;
    while n != racine {
        if noms.get(n).is_ok_and(|x| x.as_str().contains("-col")) {
            return None;
        }
        let (t, parent) = poses.get(n).ok()?;
        pose = t.compute_affine() * pose;
        n = parent?.parent();
    }
    Some(pose)
}

/// Rayon (m) de la sphère qui englobe les maillages visibles d'un modèle (repère de sa racine, échelle de la racine
/// comprise), sans les maillages de collision `-col`. `None` : aucun maillage chargé.
fn rayon_modele(
    racine: Entity,
    enfants: &Query<&Children>,
    noms: &Query<&Name>,
    poses: &Query<(&Transform, Option<&ChildOf>)>,
    maillages: &Query<&Mesh3d>,
    meshes: &Assets<Mesh>,
) -> Option<f32> {
    let (mut min, mut max) = (Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY));
    for e in enfants.iter_descendants(racine) {
        let Some(aabb) = maillages
            .get(e)
            .ok()
            .and_then(|m| meshes.get(m))
            .and_then(|m| m.get_aabb())
        else {
            continue;
        };
        let Some(pose) = pose_dans_racine(e, racine, noms, poses) else {
            continue;
        };
        let (c, h) = (Vec3::from(aabb.center), Vec3::from(aabb.half_extents));
        for coin in 0..8u8 {
            let s = Vec3::new(
                if coin & 1 == 0 { -1.0 } else { 1.0 },
                if coin & 2 == 0 { -1.0 } else { 1.0 },
                if coin & 4 == 0 { -1.0 } else { 1.0 },
            );
            let p = pose.transform_point3(c + h * s);
            min = min.min(p);
            max = max.max(p);
        }
    }
    let echelle = poses
        .get(racine)
        .map_or(1.0, |(t, _)| t.scale.abs().max_element());
    (min.x <= max.x).then(|| (max - min).length() * 0.5 * echelle)
}

/// Scène d'un modèle prête : portée de visibilité sur toute la hiérarchie (bandes des niveaux de détail faits main
/// s'il en a, distances de sa catégorie ; décor : fin par taille à l'écran), maillages de collision `-col` cachés.
/// Sans niveaux faits main : une [`DemandeLod`] sur chaque maillage visible (LOD automatiques, E-41 b).
#[allow(clippy::too_many_arguments)]
fn preparer(
    pret: On<WorldInstanceReady>,
    mut commands: Commands,
    racines: Query<&ModeleMonde>,
    enfants: Query<&Children>,
    noms: Query<&Name>,
    poses: Query<(&Transform, Option<&ChildOf>)>,
    maillages: Query<&Mesh3d>,
    meshes: Res<Assets<Mesh>>,
    reglages: Res<ReglagesBati>,
    reglages_lod: Res<ReglagesLod>,
    mut etat: ResMut<BatiJeu>,
) {
    let racine = pret.event_target();
    etat.en_attente.remove(&racine);
    let Ok(modele) = racines.get(racine) else {
        return;
    };
    let mut d = match modele.0 {
        Some(c) => c.distances(),
        None => {
            let rayon =
                rayon_modele(racine, &enfants, &noms, &poses, &maillages, &meshes).unwrap_or(f32::NAN);
            let categorie = Categorie::du_decor(rayon);
            etat.categories.insert(racine, categorie);
            // Décor : fin par taille à l'écran (seuils de LOD de la catégorie).
            let (fin, fondu) = fin_a_l_ecran(rayon, reglages.pixels_fin);
            Distances {
                fin,
                fondu,
                ..categorie.distances()
            }
        }
    };
    // Fin courte (petit objet) : seuils de LOD ramenés sous la fin, pour des bandes valides.
    d.seuils_lod[1] = d.seuils_lod[1].min(d.fin - d.fondu);
    d.seuils_lod[0] = d.seuils_lod[0].min(0.5 * d.seuils_lod[1]);
    let fin = VisibilityRange {
        start_margin: 0.0..0.0,
        end_margin: (d.fin - d.fondu)..d.fin,
        use_aabb: false,
    };
    let mut lods = Vec::new();
    let mut avec_maillage = Vec::new();
    for e in enfants.iter_descendants(racine) {
        let mut ec = commands.entity(e);
        ec.insert(fin.clone());
        let nom = noms.get(e).ok().map(Name::as_str);
        if nom.is_some_and(|n| n.contains("-col")) {
            ec.insert(Visibility::Hidden);
        }
        if let Some(n) = nom.and_then(niveau_lod) {
            lods.push((e, n));
        }
        if maillages.contains(e) {
            avec_maillage.push(e);
        }
    }
    let max = lods.iter().map(|(_, n)| *n).max().unwrap_or(0);
    if max == 0 {
        if !reglages_lod.actif {
            return;
        }
        // LOD automatiques : chaque maillage visible (pas de collision), avec son échelle dans le monde.
        let echelle_racine = poses
            .get(racine)
            .map_or(1.0, |(t, _)| t.scale.abs().max_element());
        for e in avec_maillage {
            let Some(pose) = pose_dans_racine(e, racine, &noms, &poses) else {
                continue;
            };
            let m = pose.matrix3;
            let echelle = echelle_racine * m.x_axis.length().max(m.y_axis.length()).max(m.z_axis.length());
            commands.entity(e).insert(DemandeLod {
                seuils: d.seuils_lod,
                fin: d.fin,
                fondu: d.fondu,
                echelle,
            });
        }
        return;
    }
    // Chaque nœud `…_LOD<n>` et ses descendants prennent la bande de leur niveau (insertion après la portée de fin :
    // elle la remplace).
    let bandes = bandes_lod(&d, max);
    for (e, n) in lods {
        let bande = bandes[usize::from(n)].clone();
        commands.entity(e).insert(bande.clone());
        for d in enfants.iter_descendants(e) {
            commands.entity(d).insert(bande.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Étape 9a de la destruction (C-2026-12-19-F1) : la racine d'un objet du décor posé porte [`ModeleDecor`], celle
    /// d'un bâtiment porte [`ModeleBatiment`], jamais les deux. Sans GPU ni fichier : seule la pose est essayée.
    #[test]
    fn racine_posee_porte_son_identite() {
        use bevy::asset::io::memory::{Dir, MemoryAssetReader};
        use bevy::asset::io::{AssetSourceBuilder, AssetSourceId};
        use bevy::ecs::system::RunSystemOnce;
        use bevy::world_serialization::WorldAsset;

        let dossier = Dir::default();
        let mut app = App::new();
        app.register_asset_source(
            AssetSourceId::Default,
            AssetSourceBuilder::new(move || {
                Box::new(MemoryAssetReader {
                    root: dossier.clone(),
                })
            }),
        )
        .add_plugins((
            bevy::app::TaskPoolPlugin::default(),
            AssetPlugin {
                watch_for_changes_override: Some(false),
                use_asset_processor_override: Some(false),
                ..default()
            },
        ))
        .init_asset::<Gltf>()
        .init_asset::<WorldAsset>();
        let (decor, batiment) = app
            .world_mut()
            .run_system_once(|mut commands: Commands, assets: Res<AssetServer>| {
                let mut poser_un = |identite: IdentitePose| {
                    poser(
                        &mut commands,
                        &assets,
                        chemin_modele("decor", "lampadaire.glb"),
                        Transform::IDENTITY,
                        ModeleMonde(None),
                        identite,
                    )
                };
                (
                    poser_un(IdentitePose::Decor(Id(7))),
                    poser_un(IdentitePose::Batiment(Id(8))),
                )
            })
            .expect("pose");
        let w = app.world();
        assert_eq!(w.get::<ModeleDecor>(decor), Some(&ModeleDecor(Id(7))));
        assert!(w.get::<ModeleBatiment>(decor).is_none());
        assert_eq!(w.get::<ModeleBatiment>(batiment), Some(&ModeleBatiment(Id(8))));
        assert!(w.get::<ModeleDecor>(batiment).is_none());
    }

    /// Source chargée comme la peinture du sol (mémoire principale seulement, échantillonneur par défaut, sans
    /// mipmaps) : le matériau reçoit sa copie, envoyée au GPU, répétée, avec mipmaps, dans tous ses emplacements ;
    /// la source reste intacte (les tableaux de la peinture la lisent). Source pas encore chargée : gardée en attente.
    /// Format refusé : retirée de l'attente, matériau inchangé.
    #[test]
    fn materiau_recoit_sa_copie_de_l_image_partagee() {
        use bevy::render::render_resource::{Extent3d, TextureDimension};
        let image = |format, pixel: &[u8]| {
            Image::new_fill(
                Extent3d {
                    width: 8,
                    height: 8,
                    depth_or_array_layers: 1,
                },
                TextureDimension::D2,
                pixel,
                format,
                RenderAssetUsages::MAIN_WORLD,
            )
        };
        let mut images = Assets::<Image>::default();
        let mut materials = Assets::<StandardMaterial>::default();
        let source = images.add(image(TextureFormat::Rgba8UnormSrgb, &[200, 150, 100, 255]));
        let refusee = images.add(image(TextureFormat::Rgba16Unorm, &[0; 8]));
        let absente: Handle<Image> = Handle::default();
        let mat = materials.add(StandardMaterial {
            base_color_texture: Some(source.clone()),
            occlusion_texture: Some(source.clone()),
            normal_map_texture: Some(refusee.clone()),
            ..default()
        });
        let mut attente = vec![
            (source.clone(), mat.clone()),
            (refusee.clone(), mat.clone()),
            (absente.clone(), mat.clone()),
        ];
        relier_images_materiaux(&mut attente, &mut images, &mut materials, "essai");
        assert_eq!(attente.len(), 1, "seule la source absente attend");
        let m = materials.get(&mat).expect("matériau");
        let copie = m.base_color_texture.clone().expect("couleur");
        assert_ne!(copie.id(), source.id());
        assert_eq!(m.occlusion_texture.as_ref().map(Handle::id), Some(copie.id()));
        assert_eq!(m.normal_map_texture.as_ref().map(Handle::id), Some(refusee.id()));
        let c = images.get(&copie).expect("copie");
        assert_eq!(c.asset_usage, RenderAssetUsages::RENDER_WORLD);
        assert!(c.texture_descriptor.mip_level_count > 1);
        assert!(matches!(
            &c.sampler,
            ImageSampler::Descriptor(d) if d.address_mode_u == ImageAddressMode::Repeat
        ));
        let s = images.get(&source).expect("source");
        assert_eq!(s.texture_descriptor.mip_level_count, 1);
        assert_eq!(s.asset_usage, RenderAssetUsages::MAIN_WORLD);
        assert_eq!(s.data.as_ref().map(Vec::len), Some(8 * 8 * 4));
    }

    /// Toit dans le repère local d'une case à 14 km (`docs/origine-rendu.md`, étape 1) : sommets et coordonnées de
    /// texture à moins de 0,02 mm du vrai point. Repère du monde (tampon par défaut) : valeurs d'avant.
    #[test]
    fn toit_dans_le_repere_local_de_sa_case() {
        let empreinte: Vec<P2> = vec![
            [13_801.37, -14_203.61],
            [13_811.37, -14_203.61],
            [13_811.37, -14_195.61],
            [13_801.37, -14_195.61],
        ];
        let toit = mcf_geo::maillage_polygone(&empreinte, |_| 37.25);
        let repere = RepereMaillage::autour([13_312.0, 30.0, -14_336.0], [13_824.0, 30.0, -13_824.0]);
        assert_eq!(repere.origine, [13_568.0, 30.0, -14_080.0]);
        let mut local = TamponBloc::dans(repere);
        local.toit(&toit, [1.0; 4]);
        let mut monde = TamponBloc::default();
        monde.toit(&toit, [1.0; 4]);
        assert_eq!(local.pos.len(), toit.positions.len());
        assert_eq!(local.idx, monde.idx);
        for (k, p) in toit.positions.iter().enumerate() {
            let sommet = local.pos[k].map(f64::from);
            for ((l, o), vrai) in sommet.into_iter().zip(repere.origine).zip(*p) {
                assert!(
                    (l + o - vrai).abs() < 2e-5,
                    "sommet {k} : {l} + {o} au lieu de {vrai}"
                );
            }
            let texture = local.uv[k].map(f64::from);
            for ((l, o), vrai) in texture.into_iter().zip(repere.uv).zip([p[0], p[2]]) {
                assert!(
                    (l + o - vrai).abs() < 2e-5,
                    "texture {k} : {l} + {o} au lieu de {vrai}"
                );
            }
            assert_eq!(monde.pos[k], p.map(|c| c as f32));
            assert_eq!(monde.uv[k], [p[0] as f32, p[2] as f32]);
        }
    }

    /// Talus entaillé sous un escalier (triangles, joues) et un triangle seul : le nombre de sommets n'est pas un
    /// multiple de 4. Le maillage du lot de fondations a autant de tangentes que de sommets (sinon Bevy le tronque
    /// et tout le béton de la case disparaît), et chaque tangente est unitaire, perpendiculaire à sa normale.
    #[test]
    fn fondations_entaillees_toutes_les_tangentes() {
        let r = vec![[0.0, 0.0], [20.0, 0.0], [20.0, 12.0], [0.0, 12.0]];
        let passage = crate::fondations::Passage {
            depart: [20.0, 6.0],
            n: [1.0, 0.0],
            t: [0.0, 1.0],
            demi_largeur: 0.7,
            dessus: vec![[0.0, 1.2, 97.7, 97.7], [1.2, 3.0, 97.4, 96.5]],
        };
        let talus = crate::fondations::talus_entaille(&r, 98.5, 45.0, |_| 96.5, &[passage]).expect("talus");
        let seul = Jupe {
            positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
            normales: vec![[0.0, 0.0, 1.0]; 3],
            uv: vec![[0.0, 0.0], [1.0, 0.0], [0.0, -1.0]],
            indices: vec![0, 1, 2],
            coupee: false,
            dessus_incomplet: false,
        };
        let mut t = TamponBloc::default();
        t.jupe(&talus);
        t.jupe(&seul);
        let n = talus.positions.len() + 3;
        assert_ne!(n % 4, 0, "le cas doit sortir des quadrilatères");
        let (nor, tan) = (t.nor.clone(), t.tan.clone());
        let m = t.maillage();
        for a in [
            Mesh::ATTRIBUTE_POSITION,
            Mesh::ATTRIBUTE_NORMAL,
            Mesh::ATTRIBUTE_COLOR,
            Mesh::ATTRIBUTE_UV_0,
            Mesh::ATTRIBUTE_TANGENT,
        ] {
            assert_eq!(m.attribute(a).map_or(0, |v| v.len()), n, "{}", a.name);
        }
        for (no, ta) in nor.iter().zip(&tan) {
            let (no, ta3) = (Vec3::from_array(*no), Vec3::new(ta[0], ta[1], ta[2]));
            assert!((ta3.length() - 1.0).abs() < 1e-4, "{ta:?}");
            assert!(no.dot(ta3).abs() < 1e-4, "{no:?} {ta:?}");
            assert!((ta[3].abs() - 1.0).abs() < 1e-6, "{ta:?}");
        }
    }

    /// Deux arbres : glTF (racines 0 et 3 ; 0 a les enfants 1 et 2, de même nom « Door ») et entités (numéros), avec
    /// une primitive « Door » écartée par `fils` et une entité sans nœud. Chaque nœud trouve son entité dans l'ordre.
    #[test]
    fn noeuds_apparies_dans_l_ordre_malgre_les_noms_en_double() {
        let n = |nom: &str, enfants: &[usize]| NoeudLu {
            nom: nom.into(),
            enfants: enfants.to_vec(),
        };
        let noeuds: HashMap<usize, NoeudLu> = [
            (0, n("Maison", &[1, 2])),
            (1, n("Door", &[])),
            (2, n("Door", &[])),
            (3, n("Lampe", &[])),
        ]
        .into();
        // Entités : 100 = racine ; 10 Maison, 30 Lampe, 99 étrangère ; sous 10 : 11 primitive « Door », 12 et 13 portes.
        let fils = |e: u32| -> Vec<u32> {
            match e {
                100 => vec![99, 10, 30],
                10 => vec![12, 13],
                _ => vec![],
            }
        };
        let nom = |e: u32, s: &str| {
            let n = match e {
                10 => "Maison",
                12 | 13 => "Door",
                30 => "Lampe",
                _ => "Autre",
            };
            n == s
        };
        let mut p = apparier(100, &noeuds, &fils, &nom);
        p.sort_unstable();
        assert_eq!(p, vec![(10, 0), (12, 1), (13, 2), (30, 3)]);
        // Sans entité de scène, `apparier_scene` se replie sur la racine : même résultat.
        let mut p = apparier_scene(100, &noeuds, &fils, &nom);
        p.sort_unstable();
        assert_eq!(p, vec![(10, 0), (12, 1), (13, 2), (30, 3)]);
    }

    /// Arbre réel de Bevy (remontée de Game sur #184) : racine posée (200) → entité de scène « Scene » (201) →
    /// nœuds racines du `.glb`. Avant la correction : 0 paire (les nœuds étaient cherchés sous la racine).
    #[test]
    fn noeuds_apparies_sous_l_entite_de_scene_de_bevy() {
        let n = |nom: &str, enfants: &[usize]| NoeudLu {
            nom: nom.into(),
            enfants: enfants.to_vec(),
        };
        let noeuds: HashMap<usize, NoeudLu> = [
            (17, n("Superette", &[2, 5])),
            (2, n("Superette_Door_01_R", &[])),
            (5, n("Superette_Door_01_L", &[])),
        ]
        .into();
        let fils = |e: u32| -> Vec<u32> {
            match e {
                200 => vec![201],
                201 => vec![10],
                10 => vec![12, 15],
                _ => vec![],
            }
        };
        let nom = |e: u32, s: &str| {
            let n = match e {
                201 => "Scene",
                10 => "Superette",
                12 => "Superette_Door_01_R",
                15 => "Superette_Door_01_L",
                _ => "Autre",
            };
            n == s
        };
        assert!(
            apparier(200, &noeuds, &fils, &nom).is_empty(),
            "cause de la remontée"
        );
        let mut p = apparier_scene(200, &noeuds, &fils, &nom);
        p.sort_unstable();
        assert_eq!(p, vec![(10, 17), (12, 2), (15, 5)]);
    }

    /// App sans GPU (vrai chargeur glTF) avec la supérette posée (`MCF_MODELES_JEU`) : (app, racine posée).
    fn app_superette() -> (App, Entity) {
        use bevy::ecs::system::RunSystemOnce;
        use bevy::render::RenderPlugin;
        use bevy::render::settings::WgpuSettings;
        let Some(racine) = std::env::var_os("MCF_MODELES_JEU") else {
            panic!("MCF_MODELES_JEU absent");
        };
        let mut app = App::new();
        app.add_plugins(
            DefaultPlugins
                .set(AssetPlugin {
                    file_path: racine.to_string_lossy().into_owned(),
                    ..default()
                })
                .set(RenderPlugin {
                    render_creation: WgpuSettings {
                        backends: None,
                        ..default()
                    }
                    .into(),
                    ..default()
                })
                .set(WindowPlugin {
                    primary_window: None,
                    exit_condition: bevy::window::ExitCondition::DontExit,
                    ..default()
                })
                .disable::<bevy::winit::WinitPlugin>(),
        );
        // Ressources lues par l'observateur `preparer` (posées d'habitude par `McfBatiPlugin`).
        app.init_resource::<ReglagesBati>()
            .init_resource::<ReglagesLod>()
            .init_resource::<BatiJeu>();
        // Scène posée par la fusion (E3), comme dans `McfBatiPlugin`.
        app.add_plugins(McfFusionPlugin);
        app.finish();
        app.cleanup();
        let racine = app
            .world_mut()
            .run_system_once(|mut commands: Commands, assets: Res<AssetServer>| {
                poser(
                    &mut commands,
                    &assets,
                    chemin_modele("11_Batiments/Superette", "Superette.glb"),
                    Transform::IDENTITY,
                    ModeleMonde(None),
                    IdentitePose::Batiment(Id(1)),
                )
            })
            .expect("pose");
        (app, racine)
    }

    /// Vrai modèle (E3) : la scène posée passe par la fusion (un fichier), et la porte `Superette_Door_01_R` garde un
    /// maillage sous elle (elle bouge toujours d'un bloc). La supérette est déjà exportée avec un maillage par
    /// matériau : la fusion n'y crée rien (bilan 0, vu le 2026-12-15) ; le bilan est affiché, pas exigé.
    /// `MCF_MODELES_JEU=<racine du catalogue des bâtiments> cargo test -p mcf_monde --lib -- --ignored fusion_reelle`.
    #[test]
    #[ignore = "besoin du modèle Superette.glb (MCF_MODELES_JEU)"]
    fn fusion_reelle_de_la_superette() {
        use super::super::fusion::BilanFusion;
        let (mut app, racine) = app_superette();
        let mut porte = None;
        for _ in 0..3000 {
            app.update();
            let mut q = app.world_mut().query::<(Entity, &Name, &NoeudModele)>();
            porte = q
                .iter(app.world())
                .find(|(_, n, _)| n.as_str() == "Superette_Door_01_R")
                .map(|(e, ..)| e);
            if porte.is_some() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let porte = porte.expect("porte numérotée");
        let bilan = *app.world().resource::<BilanFusion>();
        assert_eq!(bilan.fichiers, 1, "{bilan:?}");
        let mut enfants = app.world_mut().query::<&Children>();
        let mut maillages = app.world_mut().query_filtered::<(), With<Mesh3d>>();
        let descendants = |e: Entity, app: &App, enfants: &mut QueryState<&Children>| -> Vec<Entity> {
            let mut pile = vec![e];
            let mut tous = Vec::new();
            while let Some(x) = pile.pop() {
                if let Ok(c) = enfants.get(app.world(), x) {
                    pile.extend(c.iter());
                    tous.extend(c.iter());
                }
            }
            tous
        };
        let sous_porte = descendants(porte, &app, &mut enfants)
            .into_iter()
            .filter(|e| maillages.get(app.world(), *e).is_ok())
            .count();
        assert!(sous_porte >= 1, "porte sans maillage après fusion");
        let total = descendants(racine, &app, &mut enfants)
            .into_iter()
            .filter(|e| maillages.get(app.world(), *e).is_ok())
            .count();
        eprintln!("supérette : {bilan:?}, {total} entités maillées après fusion, {sous_porte} sous la porte");
    }

    /// Vrai modèle, vrai chargeur glTF de Bevy (sans GPU) : la supérette posée reçoit ses [`NoeudModele`], et la
    /// porte `Superette_Door_01_R` porte l'indice de son nœud dans le fichier. Ignoré par défaut :
    /// `MCF_MODELES_JEU=<racine du catalogue des bâtiments> cargo test -p mcf_monde --lib -- --ignored noeuds_reels`.
    #[test]
    #[ignore = "besoin du modèle Superette.glb (MCF_MODELES_JEU)"]
    fn noeuds_reels_de_la_superette() {
        let (mut app, racine) = app_superette();
        let mut q = app.world_mut().query::<(&NoeudModele, &Name)>();
        for _ in 0..3000 {
            app.update();
            if q.iter(app.world()).next().is_some() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let noeuds: Vec<(usize, String)> = q
            .iter(app.world())
            .map(|(n, nom)| (n.0, nom.as_str().to_owned()))
            .collect();
        assert!(!noeuds.is_empty(), "aucun NoeudModele sous {racine:?}");
        let porte = noeuds
            .iter()
            .find(|(_, nom)| nom == "Superette_Door_01_R")
            .expect("porte Superette_Door_01_R numérotée");
        // L'indice doit désigner le nœud de même nom dans le fichier.
        let gltf = app
            .world()
            .resource::<AssetServer>()
            .get_handle::<Gltf>(chemin_modele("11_Batiments/Superette", "Superette.glb"))
            .expect("handle du glTF");
        let gltfs = app.world().resource::<Assets<Gltf>>();
        let noeuds_gltf = app.world().resource::<Assets<GltfNode>>();
        let nom_fichier = gltfs
            .get(&gltf)
            .and_then(|g| g.nodes.get(porte.0))
            .and_then(|h| noeuds_gltf.get(h))
            .map(|n| n.name.clone());
        assert_eq!(nom_fichier.as_deref(), Some("Superette_Door_01_R"));
        eprintln!(
            "supérette : {} nœuds numérotés, Superette_Door_01_R = nodes[{}]",
            noeuds.len(),
            porte.0
        );
    }

    /// Remontée de Game (2026-12-11) : Bevy recrée parfois l'instance de scène (`AssetEvent::Modified` du
    /// `WorldAsset` plus de 3 images après son chargement). Les entités neuves doivent recevoir leur [`NoeudModele`]
    /// aussi. Ici, la recréation est provoquée (`get_mut` + `DerefMut`). Ignoré par défaut :
    /// `MCF_MODELES_JEU=<racine du catalogue des bâtiments> cargo test -p mcf_monde --lib -- --ignored noeuds_reels`.
    #[test]
    #[ignore = "besoin du modèle Superette.glb (MCF_MODELES_JEU)"]
    fn noeuds_reels_apres_recreation_de_la_scene() {
        use bevy::world_serialization::{WorldAsset, WorldAssetRoot};
        let (mut app, racine) = app_superette();
        let mut portes = app
            .world_mut()
            .query_filtered::<(Entity, &Name), With<NoeudModele>>();
        let porte_numerotee = |app: &App, q: &mut QueryState<(Entity, &'static Name), With<NoeudModele>>| {
            q.iter(app.world())
                .find(|(_, nom)| nom.as_str() == "Superette_Door_01_R")
                .map(|(e, _)| e)
        };
        let mut premiere = None;
        for _ in 0..3000 {
            app.update();
            premiere = porte_numerotee(&app, &mut portes);
            if premiere.is_some() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let premiere = premiere.expect("première instance : porte numérotée");
        // Plus de 3 images après le chargement : la modification passe l'anti-rebond de Bevy.
        for _ in 0..10 {
            app.update();
        }
        let scene = app
            .world()
            .get::<WorldAssetRoot>(racine)
            .expect("racine posée")
            .0
            .id();
        {
            let mut scenes = app.world_mut().resource_mut::<Assets<WorldAsset>>();
            let mut s = scenes.get_mut(scene).expect("scène chargée");
            let _: &mut WorldAsset = &mut s;
        }
        let mut seconde = None;
        for _ in 0..300 {
            app.update();
            seconde = porte_numerotee(&app, &mut portes).filter(|e| *e != premiere);
            if seconde.is_some() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(
            app.world().get_entity(premiere).is_err(),
            "la scène n'a pas été recréée (ancienne porte {premiere:?} encore vivante) : essai sans valeur"
        );
        let seconde = seconde.expect("instance recréée : porte Superette_Door_01_R sans NoeudModele");
        eprintln!("supérette recréée : porte {premiere:?} → {seconde:?}, numérotée");
    }
    use std::path::Path;

    #[test]
    fn chemin_de_modele_sans_analyse_du_texte() {
        let p = chemin_modele("bibliotheque", "arbres/chene#Mesh0.glb");
        assert_eq!(p.path(), Path::new("bibliotheque/arbres/chene#Mesh0.glb"));
        assert!(p.label().is_none(), "le # reste dans le nom du fichier");
        assert!(matches!(p.source(), bevy::asset::io::AssetSourceId::Default));
        let p = GltfAssetLabel::Scene(0).from_asset(chemin_modele("batiments", "a b/maison.glb"));
        assert_eq!(p.path(), Path::new("batiments/a b/maison.glb"));
        assert_eq!(p.label(), Some("Scene0"));
    }

    #[test]
    fn niveaux_lus_dans_les_noms() {
        assert_eq!(niveau_lod("maison_plein_pied_LOD0"), Some(0));
        assert_eq!(niveau_lod("maison_LOD1"), Some(1));
        assert_eq!(niveau_lod("maison_lod2.001"), Some(2));
        assert_eq!(niveau_lod("Mur_LOD4"), Some(4));
        assert_eq!(niveau_lod("Mur_LOD5"), None, "au-delà de MAX_LOD");
        assert_eq!(niveau_lod("maison"), None);
        assert_eq!(niveau_lod("maison_LOD"), None);
        assert_eq!(niveau_lod("maison_LOD1x"), None);
        assert_eq!(niveau_lod("maison_LOD123"), None);
    }

    #[test]
    fn bandes_contigues_avec_fondu_croise() {
        let d = Categorie::Batiment.distances();
        let b = bandes_lod(&d, 2);
        assert_eq!(b.len(), 3);
        assert_eq!(b[0].start_margin, 0.0..0.0);
        // Seuils du budget : LOD1 à 80 m, LOD2 à 200 m ; fondu croisé de 10 % de la plus courte bande voisine.
        assert_eq!(b[0].end_margin, 72.0..88.0);
        assert_eq!(b[1].start_margin, 72.0..88.0);
        assert_eq!(b[1].end_margin, 188.0..212.0);
        assert_eq!(b[2].end_margin, 1200.0..1400.0);
        for c in Categorie::TOUTES {
            for max in 0..=MAX_LOD {
                let b = bandes_lod(&c.distances(), max);
                assert_eq!(b.len(), usize::from(max) + 1);
                // Le niveau suivant entre pendant que le précédent sort : mêmes marges.
                for w in b.windows(2) {
                    assert_eq!(w[0].end_margin, w[1].start_margin, "{c:?} {max}");
                }
                assert_eq!(b[max as usize].end_margin.end, c.distances().fin);
                for r in &b {
                    assert!(r.start_margin.start <= r.start_margin.end);
                    assert!(
                        r.start_margin.end <= r.end_margin.start,
                        "{c:?} {max} : {:?} {:?}",
                        r.start_margin,
                        r.end_margin
                    );
                    assert!(r.end_margin.start <= r.end_margin.end);
                }
            }
        }
        // Un seul niveau : la portée de fin, avec son fondu.
        let b = bandes_lod(&Categorie::Structure.distances(), 0);
        assert_eq!(b.len(), 1);
        assert_eq!(b[0].end_margin, 520.0..600.0);
        let b = bandes_lod(&Categorie::Petit.distances(), 0);
        assert_eq!(b[0].end_margin, 520.0..600.0);
    }

    #[test]
    fn rayon_du_modele_sans_collisions_et_avec_l_echelle() {
        use bevy::ecs::system::RunSystemOnce;
        let mut world = World::new();
        let mut meshes = Assets::<Mesh>::default();
        let cube = meshes.add(Cuboid::new(1.0, 1.0, 1.0));
        let gros = meshes.add(Cuboid::new(100.0, 100.0, 100.0));
        world.insert_resource(meshes);
        // Racine à l'échelle 2 ; un nœud décalé de 3 m en X porte un cube de 1 m ; un nœud `-col` porte un cube de
        // 100 m, ignoré.
        let racine = world.spawn(Transform::from_scale(Vec3::splat(2.0))).id();
        let noeud = world
            .spawn((Transform::from_xyz(3.0, 0.0, 0.0), ChildOf(racine)))
            .id();
        world.spawn((Transform::IDENTITY, Mesh3d(cube), ChildOf(noeud)));
        let col = world
            .spawn((Name::new("mur-col"), Transform::IDENTITY, ChildOf(racine)))
            .id();
        world.spawn((Transform::IDENTITY, Mesh3d(gros), ChildOf(col)));
        let r = world
            .run_system_once(
                move |enfants: Query<&Children>,
                      noms: Query<&Name>,
                      poses: Query<(&Transform, Option<&ChildOf>)>,
                      maillages: Query<&Mesh3d>,
                      meshes: Res<Assets<Mesh>>| {
                    rayon_modele(racine, &enfants, &noms, &poses, &maillages, &meshes)
                },
            )
            .expect("système");
        // Boîte du cube : 1 m de côté (le décalage ne change pas sa taille) → demi-diagonale √3 / 2, × 2.
        let attendu = 3f32.sqrt();
        assert!(r.is_some_and(|r| (r - attendu).abs() < 1e-4), "{r:?}");
        assert_eq!(Categorie::du_decor(attendu), Categorie::Mobilier);
        // Sans maillage : pas de rayon (catégorie prudente ensuite).
        let vide = world.spawn(Transform::IDENTITY).id();
        let r = world
            .run_system_once(
                move |enfants: Query<&Children>,
                      noms: Query<&Name>,
                      poses: Query<(&Transform, Option<&ChildOf>)>,
                      maillages: Query<&Mesh3d>,
                      meshes: Res<Assets<Mesh>>| {
                    rayon_modele(vide, &enfants, &noms, &poses, &maillages, &meshes)
                },
            )
            .expect("système");
        assert_eq!(r, None);
    }

    #[test]
    fn filtre_des_mesures() {
        let mut b = mcf_carte::carte_de_test::construire()
            .expect("carte")
            .batiments
            .into_values()
            .next()
            .expect("bâtiment");
        b.modele = None;
        assert!(FiltreBati::Tout.batiment(&b));
        assert!(!FiltreBati::Aucun.batiment(&b));
        let panics = FiltreBati::Fiches(vec!["panics".into()]);
        assert!(!panics.batiment(&b), "bâtiment sans modèle");
        b.modele = Some(ModelePose {
            enseigne: None,
            fiche: "panics_maison_surelevee".into(),
            cap_deg: 0.0,
            tangage_deg: 0.0,
            roulis_deg: 0.0,
        });
        assert!(panics.batiment(&b));
        assert!(!panics.decor());
        assert!(FiltreBati::Tout.decor());
    }

    #[test]
    fn placement_du_modele_au_centre_de_l_empreinte() {
        let mut b = mcf_carte::carte_de_test::construire()
            .expect("carte")
            .batiments
            .into_values()
            .next()
            .expect("bâtiment");
        b.decalage_y_m = 1.5;
        b.modele = Some(ModelePose {
            enseigne: None,
            fiche: "boite".into(),
            cap_deg: 90.0,
            tangage_deg: 0.0,
            roulis_deg: 0.0,
        });
        let fiche: Fiche = serde_json::from_str(
            r#"{"id":"boite","nom":"Boîte","famille":"residentiel","fichier":"boite.glb","largeur_m":2.0,
            "profondeur_m":2.0,"hauteur_m":3.0,"centre_m":[1.0,0.0]}"#,
        )
        .expect("fiche");
        let t = placement_batiment(&fiche, &b, 10.0).expect("placement");
        let c = b.centre();
        // Le centre du modèle (1, 0, 0 dans son repère) tombe sur le centre de l'empreinte, à 10 + 1,5 m.
        let centre_modele = t.transform_point(Vec3::new(1.0, 0.0, 0.0));
        assert!((centre_modele - Vec3::new(c[0] as f32, 11.5, c[1] as f32)).length() < 1e-3);
        b.modele = None;
        assert!(placement_batiment(&fiche, &b, 10.0).is_none());
    }

    #[test]
    fn murs_au_bord_de_la_carte_sans_arrondi_du_coin() {
        let terrain = Relief {
            nx: 3,
            nz: 3,
            resolution: 10.0,
            origine: [14000., -14000.],
            h: vec![0.0; 9],
        };
        let mut b = mcf_carte::carte_de_test::construire()
            .expect("carte")
            .batiments
            .into_values()
            .next()
            .expect("bloc");
        b.empreinte = vec![
            [14000.1234, -13999.8765],
            [14010.1234, -13999.8765],
            [14010.1234, -13989.8765],
        ];
        let r = RepereMaillage::autour([14000., 0., -14000.], [14020., 0., -13980.]);
        let g = bloc_murs_locaux(&b, None, &terrain, r).expect("bloc");
        let mut tampon = TamponBloc::dans(r);
        for (i, mur) in g.murs.iter().enumerate() {
            tampon.mur(mur, [1.0; 4]);
            let p = tampon.pos[6 * i];
            assert!((r.origine[0] + f64::from(p[0]) - b.empreinte[i][0]).abs() < 2e-6);
            assert!((r.origine[2] + f64::from(p[2]) - b.empreinte[i][1]).abs() < 2e-6);
        }
    }

    /// F2 c : un bâtiment avec fondation a son toit et sa dalle au `y0` de l'assise, murs jusque sous le terrain.
    #[test]
    fn fondation_bloc_et_dalle_au_y0() {
        // Pente de 0,1 vers +X : 0, 1, 2 m aux colonnes x = 0, 10, 20.
        let t = Relief {
            nx: 3,
            nz: 3,
            resolution: 10.0,
            origine: [0.0, 0.0],
            h: vec![0.0, 1.0, 2.0, 0.0, 1.0, 2.0, 0.0, 1.0, 2.0],
        };
        let mut b = mcf_carte::carte_de_test::construire()
            .expect("carte")
            .batiments
            .into_values()
            .next()
            .expect("bâtiment");
        b.empreinte = vec![[5.0, 5.0], [15.0, 5.0], [15.0, 15.0], [5.0, 15.0]];
        b.decalage_y_m = 0.0;
        b.modele = None;
        let a = Assise {
            y0: 4.0,
            empreinte: b.empreinte.clone(),
        };
        let g = geometrie_bloc_assise(&b, Some(&a), &t).expect("bloc");
        let haut = 4.0 + b.hauteur();
        assert!(g.toit.positions.iter().all(|p| (p[1] - haut).abs() < 1e-9));
        // Pied des murs : sous le point le plus bas de l'empreinte (0,5 m) moins 0,3 m.
        assert!(g.murs.iter().all(|m| m.coins[0].y <= 0.2 + 1e-5));
        // Sans assise : la règle actuelle, inchangée.
        let sans = geometrie_bloc_assise(&b, None, &t).expect("bloc");
        assert_eq!(
            sans.toit.positions,
            geometrie_bloc(&b, &t).expect("bloc").toit.positions
        );
        assert_eq!(dalle_modele(&b, Some(&a), &t), 4.0);
        assert_eq!(dalle_modele(&b, None, &t), t.hauteur(b.centre()));
    }

    /// Règle du moteur (2026-12-15) : un plugin du moteur tourne sans panique dans une appli sans rendu ni glTF
    /// (`MinimalPlugins` + `AssetPlugin`), comme les tests du jeu et un serveur. Même appli que le test du jeu
    /// `bati_en_bloc_dessine_et_visible_sans_textures` : sans caméra ni bibliothèque de modèles, les deux
    /// bâtiments sont des blocs, et le bâti est prêt.
    #[test]
    fn appli_minimale_sans_rendu_ni_gltf() {
        use std::sync::Arc;

        use mcf_carte::{Carte, Manifeste, Origine};

        use crate::{Monde, Options};

        let mut c = Carte::nouvelle(Manifeste::nouveau("bati", 512.0)).expect("carte");
        let modele = ModelePose {
            enseigne: None,
            fiche: "boite_test".into(),
            cap_deg: 0.0,
            tangage_deg: 0.0,
            roulis_deg: 0.0,
        };
        for (x, modele) in [(100.0, None), (140.0, Some(modele))] {
            let b = Batiment {
                empreinte: vec![[x, 100.0], [x + 10.0, 100.0], [x + 10.0, 110.0], [x, 110.0]],
                niveaux: 2,
                hauteur_niveau_m: 3.0,
                famille: Famille::Residentiel,
                origine: Origine::Manuel,
                verrou: false,
                affectation: None,
                modele,
                decalage_y_m: 0.0,
                fondation: None,
            };
            c.modifier("Poser un bâtiment", |tx| {
                tx.poser_batiment(Id::nouveau(), b);
                Ok(())
            })
            .expect("bâtiment");
        }
        let monde = Monde::depuis_carte(&mut c, &Options::default()).expect("monde");

        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Mesh>()
            .init_asset::<StandardMaterial>()
            .init_asset::<Image>()
            .insert_resource(MondeCharge(Arc::new(monde)))
            .add_plugins((
                super::super::McfTerrainPlugin::<MondeCharge>::default(),
                McfBatiPlugin,
            ));
        for _ in 0..10 {
            app.update();
            let bati = app.world().resource::<BatiJeu>();
            if bati.pret() {
                assert_eq!(bati.nb_blocs(), 2, "les deux bâtiments, modélisé compris");
                assert_eq!(bati.nb_modeles_bati(), 0, "aucun modèle sans bibliothèque");
                let parties = app
                    .world_mut()
                    .query_filtered::<(), (With<PartieBati>, With<MeshMaterial3d<StandardMaterial>>)>()
                    .iter(app.world())
                    .count();
                assert!(parties > 0, "blocs dessinés");
                return;
            }
        }
        panic!("bâti pas prêt après 10 images");
    }
}

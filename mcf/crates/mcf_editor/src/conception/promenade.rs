//! Promenade : un personnage du jeu marche sur la carte, pour juger l'échelle (rues, bâtiments, distances) au niveau
//! du sol. P (ou le bouton « 🚶 Se promener ») le pose au point sous la souris, sinon là où regarde la caméra 3D
//! (clic droit → « Se promener ici » : point exact, voir `depart`) ; ZQSD / WASD (touches physiques)
//! le font marcher par rapport à la caméra, Maj pour courir ; la caméra le suit (clic droit : tourner autour,
//! molette : distance). P ou Échap pour revenir à l'édition.
//!
//! Modèle : `assets/personnages/perso_joueur_std/perso_joueur_std.glb`, perso joueur v11 du jeu (livré par Tool,
//! validé le 2026-12-11), copié du jeu (`MCF-Remember-this-life/assets/personnages/perso_joueur_std/`, non
//! versionné ; seul son SHA-256 l'est, à côté). Le même modèle et les mêmes clips que le module `personnage` du jeu.
//! En mètres réels, pieds à l'origine, squelette Mixamo, clips sur place.
//!
//! Collisions : les murs d'un bâtiment modélisé sont la **coupe horizontale de ses maillages de collision** `-col`
//! (ceux que Godot importe comme collisions dans le jeu) à [`HAUTEUR_COUPE_M`] au-dessus de son sol. Les portes (et
//! volets roulants, portes coulissantes) sont celles de `mcf_monde::Monde::portes` : une seule source de vérité avec
//! le jeu (boîte orientée et mouvement lus dans le modèle, consigne de Boss du 2026-12-11). Le monde est construit à
//! l'entrée en promenade, et de nouveau si le bâti a changé. Une porte bloque selon sa boîte à son ouverture du
//! moment (pendant le mouvement aussi) ; E ouvre ou ferme la plus proche (à moins de [`PORTEE_PORTE_M`]).
//! Dans un bâtiment modélisé, les pieds se posent sur sa dalle (plus grande surface horizontale des `-col` près
//! du sol du modèle), pas sur le terrain caché dessous (retour d'Aroun, 2026-12-05). On longe donc le vrai mur, pas le rectangle englobant du modèle (débords de toit,
//! auvents, perrons). Un bloc, ou un modèle sans maillage de collision, garde son empreinte. Le personnage est un
//! disque repoussé hors de chaque mur proche : il glisse le long d'un mur quel que soit son angle et contourne les
//! coins.
//!
//! Décor (bancs, lampadaires, barrières, arbres…) : chaque modèle approché est lu une fois ; l'emprise de ses parties
//! à hauteur du corps ([`BANDE_DECOR_M`], maillages `-col` s'il en a, sinon tout le modèle) devient un rectangle
//! tourné et mis à l'échelle comme l'objet. Un objet plat (dalle, sol de place) n'a rien dans cette bande : on
//! marche dessus. La végétation basse (`mcf_carte::bibliotheque::VEGETATION_BASSE` : herbes, buissons…) se traverse.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use bevy::{
    camera::visibility::RenderLayers,
    gltf::{GltfMaterialName, GltfMesh, GltfNode},
    mesh::VertexAttributeValues,
    prelude::*,
    world_serialization::WorldInstanceReady,
};
use mcf_carte::Id;
use mcf_geo::P2;
use mcf_monde::{MouvementPorte, Obb, PorteCollision};

use super::{COUCHE_3D, Disposition, Edition, Projet, ZoneVues, camera::Orbite, outils::GizmosPlan};

/// Chemin du modèle, relatif au dossier `assets` de l'éditeur.
const MODELE: &str = "personnages/perso_joueur_std/perso_joueur_std.glb";
/// Échelle du modèle : il est déjà en mètres.
const ECHELLE: f32 = 1.0;
/// Plante des pieds sous l'origine du modèle (unités du modèle) : le générateur pose les semelles à 0.
const SEMELLE: f32 = 0.0;
/// Vitesses (m/s) des clips (`extras.vitesse_mps` des clips du GLB, `report_animations.json`) : à ces vitesses les
/// pieds ne glissent pas. Les mêmes que le jeu (`rtl_noyau::marche::MARCHE` et `COURSE`).
const MARCHE: f32 = 1.4;
const COURSE: f32 = 4.5;
/// Clips du modèle : attente, marche, course.
const CLIPS: [&str; 3] = ["idle", "walk", "running"];
/// Matériaux à trous (cornée transparente devant l'iris, cils, sourcils, cheveux) : découpe alpha, sinon yeux blancs
/// ou tri par profondeur. Liste du module `personnage` du jeu.
const MATERIAUX_DECOUPES: [&str; 4] = [
    "M_Perso_Eyes",
    "M_Perso_Eyelashes",
    "M_Perso_Eyebrows",
    "M_Perso_Hair",
];
/// Hauteur des yeux de la caméra au-dessus des pieds (m).
const REGARD: f32 = 1.4;

pub struct PromenadePlugin;

impl Plugin for PromenadePlugin {
    fn build(&self, app: &mut App) {
        mcf_vehicule::manette::installer(app);
        app.init_resource::<Promenade>().add_systems(
            Update,
            (
                basculer,
                lire_portes,
                couper_murs,
                mesurer_decor,
                marcher,
                ouvrir_portes,
                animer_portes,
            )
                .chain()
                .after(super::navires::CommandesNavigation)
                .in_set(crate::moteur::CARTE),
        );
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Allure {
    #[default]
    Arret,
    Marche,
    Course,
}

impl Allure {
    fn clip(self) -> usize {
        match self {
            Self::Arret => 0,
            Self::Marche => 1,
            Self::Course => 2,
        }
    }
}

/// État de la promenade.
#[derive(Resource, Default)]
pub struct Promenade {
    /// Support mobile et position des pieds dans son repère.
    support: Option<Entity>,
    pied_local: Vec3,
    /// Modèle en cours de chargement ou chargé.
    gltf: Option<Handle<Gltf>>,
    /// Graphe d'animation et nœuds des trois clips.
    graphe: Option<(Handle<AnimationGraph>, Vec<AnimationNodeIndex>)>,
    /// Personnage posé.
    marcheur: Option<Entity>,
    /// Position au sol (m) et cap (rad, 0 = vers +Z).
    position: P2,
    cap: f32,
    allure: Allure,
    /// Était active à l'image précédente.
    active: bool,
    /// Caméra avant la promenade (distance, tangage), rendue à la sortie.
    camera_avant: Option<(f32, f32, f32)>,
    /// Physique des bâtiments coupée (touche C) : on traverse les murs.
    sans_collisions: bool,
    /// Empreintes des bâtiments indexées, refaites quand le bâti change.
    obstacles: Option<Obstacles>,
    /// Modèles des fiches chargés pour en couper les murs.
    gltf_murs: HashMap<String, Handle<Gltf>>,
    /// Coupe de chaque fiche, dans le repère du modèle (`None` : pas de maillage de collision utilisable).
    murs: MursFiches,
    /// Portes de la carte (`mcf_monde::Monde::portes`) et leur ouverture ; `None` avant la première lecture.
    portes: Option<PortesCarte>,
    /// Modèles de décor chargés pour en mesurer l'emprise.
    gltf_decor: HashMap<String, Handle<Gltf>>,
    /// Emprise de chaque modèle de décor (repère du modèle, coins min / max en `(x, z)`) ; `None` : rien à hauteur
    /// du corps, ou modèle illisible.
    emprises_decor: HashMap<String, Option<[P2; 2]>>,
    /// Décor proche en obstacles, refait quand le décor ou les emprises connues changent.
    obstacles_decor: Option<ObstaclesDecor>,
}

impl Promenade {
    /// Même ouverture que le rendu au moment où le conducteur prend le volant.
    pub(super) fn ouverture_porte(&self, revision: u64, id: &str) -> f64 {
        let Some(portes) = self.portes.as_ref().filter(|p| p.revision == revision) else {
            return 0.0;
        };
        portes
            .liste
            .binary_search_by(|p| p.id.as_str().cmp(id))
            .ok()
            .map_or(0.0, |k| f64::from(portes.ouvertures[k].lissee()))
    }
}

/// Parties d'un modèle de décor qui arrêtent le personnage : entre ces hauteurs au-dessus de son pied (m).
pub const BANDE_DECOR_M: (f32, f32) = (0.2, 1.8);
/// Rayon autour du personnage où le décor est lu et compté comme obstacle (m).
const PORTEE_DECOR_M: f64 = 40.0;

/// Décor proche du personnage, en polygones (repère de la carte).
struct ObstaclesDecor {
    revision: u64,
    connues: usize,
    centre: P2,
    polys: Vec<Vec<P2>>,
}

impl ObstaclesDecor {
    fn de(carte: &mcf_carte::Carte, emprises: &HashMap<String, Option<[P2; 2]>>, centre: P2) -> Self {
        let polys = carte
            .decor
            .values()
            .filter(|o| mcf_geo::distance(o.position, centre) < PORTEE_DECOR_M)
            .filter_map(|o| {
                let [a, b] = (*emprises.get(&o.modele)?)?;
                let t = super::decor::placement(o, 0.0);
                let coin = |x: f64, z: f64| {
                    let q = t.transform_point(Vec3::new(x as f32, 0.0, z as f32));
                    [f64::from(q.x), f64::from(q.z)]
                };
                Some(vec![
                    coin(a[0], a[1]),
                    coin(b[0], a[1]),
                    coin(b[0], b[1]),
                    coin(a[0], b[1]),
                ])
            })
            .collect();
        Self {
            revision: carte.revisions.decor,
            connues: emprises.len(),
            centre,
            polys,
        }
    }

    /// Repousse `p` hors des objets touchés (ceux où l'on se trouvait au départ sont ignorés : on peut en sortir).
    fn repousser(&self, depart: P2, p: P2) -> P2 {
        let mut p = p;
        for _ in 0..4 {
            let mut bouge = false;
            for poly in &self.polys {
                if mcf_geo::polygone::contient(poly, depart) {
                    continue;
                }
                let n = poly.len();
                for k in 0..n {
                    let q = point_proche(p, poly[k], poly[(k + 1) % n]);
                    let (dx, dz) = (p[0] - q[0], p[1] - q[1]);
                    let d = dx.hypot(dz);
                    let dedans = mcf_geo::polygone::contient(poly, p);
                    if d >= RAYON && !dedans {
                        continue;
                    }
                    let (nx, nz) = if d > 1e-9 {
                        if dedans {
                            (-dx / d, -dz / d)
                        } else {
                            (dx / d, dz / d)
                        }
                    } else {
                        let (rx, rz) = (depart[0] - p[0], depart[1] - p[1]);
                        let r = rx.hypot(rz).max(1e-9);
                        (rx / r, rz / r)
                    };
                    let pousse = if dedans { RAYON + d } else { RAYON - d };
                    p = [p[0] + nx * pousse, p[1] + nz * pousse];
                    bouge = true;
                }
            }
            if !bouge {
                break;
            }
        }
        p
    }
}

/// Emprise `(x, z)` des parties d'un modèle chargé entre `bande` (hauteurs, repère du modèle) : maillages `-col` s'il
/// en a, sinon tous. `None` si un maillage n'est pas (encore) disponible ; `Some(None)` si rien n'est dans la bande.
fn emprise_modele(
    gltf: &Gltf,
    noeuds: &Assets<GltfNode>,
    gmeshes: &Assets<GltfMesh>,
    meshes: &Assets<Mesh>,
    bande: (f32, f32),
) -> Option<Option<[P2; 2]>> {
    let mut enfants = std::collections::HashSet::new();
    for h in &gltf.nodes {
        enfants.extend(noeuds.get(h)?.children.iter().map(|c| c.id()));
    }
    let mut pile: Vec<(Handle<GltfNode>, bevy::math::Affine3A)> = gltf
        .nodes
        .iter()
        .filter(|h| !enfants.contains(&h.id()))
        .map(|h| (h.clone(), bevy::math::Affine3A::IDENTITY))
        .collect();
    // (avec -col, sans) : min, max.
    let mut boites: [Option<(Vec3, Vec3)>; 2] = [None, None];
    while let Some((h, parent)) = pile.pop() {
        let n = noeuds.get(&h)?;
        let m = parent * n.transform.compute_affine();
        if let Some(gm) = &n.mesh {
            let k = usize::from(!n.name.contains("-col"));
            for prim in &gmeshes.get(gm)?.primitives {
                let mesh = meshes.get(&prim.mesh)?;
                let Some(VertexAttributeValues::Float32x3(pos)) = mesh.attribute(Mesh::ATTRIBUTE_POSITION)
                else {
                    continue;
                };
                for p in pos {
                    let q = m.transform_point3(Vec3::from(*p));
                    if q.y < bande.0 || q.y > bande.1 {
                        continue;
                    }
                    boites[k] = Some(match boites[k] {
                        Some((a, b)) => (a.min(q), b.max(q)),
                        None => (q, q),
                    });
                }
            }
        }
        pile.extend(n.children.iter().map(|c| (c.clone(), m)));
    }
    Some(
        boites[0]
            .or(boites[1])
            .map(|(a, b)| [[f64::from(a.x), f64::from(a.z)], [f64::from(b.x), f64::from(b.z)]]),
    )
}

/// Rayon du personnage (m).
const RAYON: f64 = 0.35;
/// Hauteur de la coupe des maillages de collision au-dessus du sol du modèle (m) : hanches du personnage, au-dessus
/// des marches et des bordures, sous les appuis de fenêtre.
pub const HAUTEUR_COUPE_M: f32 = 0.9;
/// Pas maximal d'un déplacement vérifié d'un coup (m) : moins que le rayon, on ne traverse pas un mur fin.
const PAS_MAX_M: f64 = 0.15;

/// Coupe connue de chaque fiche (repère du modèle).
type MursFiches = HashMap<String, Option<Arc<Coupe>>>;

/// Distance (m) sous laquelle E ouvre ou ferme une porte.
pub const PORTEE_PORTE_M: f64 = 1.8;

/// Axe vertical du personnage pour les portes : capsule de rayon [`RAYON`] entre ces hauteurs au-dessus des pieds
/// (m). Le bas reste au-dessus d'un seuil, le haut sous un linteau.
const CAPSULE_PORTE_M: (f64, f64) = (0.5, 1.5);

/// Coupe d'un modèle de bâtiment (repère du modèle).
#[derive(Default)]
struct Coupe {
    /// Murs fixes (sans les `-col` des portes : leur boîte vient de `mcf_monde`).
    murs: Vec<[P2; 2]>,
    /// Hauteur de la dalle du rez-de-chaussée au-dessus de l'origine du modèle (m).
    plancher: f32,
}

/// Ouverture d'une porte : actuelle et voulue (0 fermée, 1 ouverte).
#[derive(Clone, Copy, Default, Debug, PartialEq)]
struct Ouverture {
    actuelle: f32,
    voulue: f32,
}

impl Ouverture {
    /// Fraction lissée (`3u² − 2u³`) : celle de l'animation et de la boîte de collision.
    fn lissee(self) -> f32 {
        let u = self.actuelle;
        u * u * (3.0 - 2.0 * u)
    }
}

/// Portes de la carte, lues par `mcf_monde::Monde::portes` (boîte orientée fermée, mouvement). L'état (ouverture)
/// appartient à la promenade, comme au jeu.
struct PortesCarte {
    /// Révision du bâti lue.
    revision: u64,
    /// Portes, dans l'ordre de `Monde::portes`.
    liste: Vec<PorteCollision>,
    /// Ouverture de chaque porte de `liste` (même rang).
    ouvertures: Vec<Ouverture>,
    /// Fiches des bâtiments de la carte : indices (`.glb`) de leurs nœuds de porte, dont les `-col` ne sont pas des
    /// murs. Une fiche absente n'est pas sur la carte.
    noeuds_par_fiche: HashMap<String, HashSet<usize>>,
}

impl PortesCarte {
    /// Construit le monde de la carte avec les modèles des bâtiments (dossier du catalogue de l'éditeur) et en garde
    /// les portes. Rend aussi la durée de lecture, ou le refus du monde (portes vides : E n'ouvre rien).
    fn lire(carte: &mut mcf_carte::Carte) -> (Self, Result<std::time::Duration, String>) {
        let debut = std::time::Instant::now();
        let mut noeuds_par_fiche: HashMap<String, HashSet<usize>> = carte
            .batiments
            .values()
            .filter_map(|b| b.modele.as_ref())
            .map(|m| (m.fiche.clone(), HashSet::new()))
            .collect();
        let mut options = mcf_monde::Options::default();
        options.racine_modeles = Some(super::modeles::dossier());
        let resultat = mcf_monde::Monde::depuis_carte(carte, &options)
            .map(|m| m.portes().to_vec())
            .map_err(|e| e.to_string());
        let liste = resultat.as_ref().cloned().unwrap_or_default();
        for p in &liste {
            if let Some(m) = carte.batiments.get(&p.batiment).and_then(|b| b.modele.as_ref()) {
                noeuds_par_fiche
                    .entry(m.fiche.clone())
                    .or_default()
                    .insert(p.indice_noeud);
            }
        }
        let portes = Self {
            revision: carte.revisions.batiments,
            ouvertures: vec![Ouverture::default(); liste.len()],
            liste,
            noeuds_par_fiche,
        };
        (portes, resultat.map(|_| debut.elapsed()))
    }

    /// Portes dont la boîte, à leur ouverture du moment, peut toucher la zone `[min, max]` (x, z) : (rang, boîte).
    fn proches(&self, zone: [P2; 2]) -> Vec<(usize, Obb)> {
        self.liste
            .iter()
            .zip(&self.ouvertures)
            .enumerate()
            .filter_map(|(k, (p, o))| {
                let b = p.boite_a(f64::from(o.lissee()));
                let r = (b.demi[0] * b.demi[0] + b.demi[1] * b.demi[1] + b.demi[2] * b.demi[2]).sqrt();
                let c = b.centre;
                (c[0] + r >= zone[0][0]
                    && c[0] - r <= zone[1][0]
                    && c[2] + r >= zone[0][1]
                    && c[2] - r <= zone[1][1])
                    .then_some((k, b))
            })
            .collect()
    }

    /// Porte la plus proche du personnage (pieds en `pied`, repère du monde) à moins de [`PORTEE_PORTE_M`] : rang.
    /// Distance mesurée du milieu du corps à la boîte.
    fn plus_proche(&self, pied: [f64; 3]) -> Option<usize> {
        let corps = [pied[0], pied[1] + 1.0, pied[2]];
        let r = PORTEE_PORTE_M;
        self.proches([[pied[0] - r, pied[2] - r], [pied[0] + r, pied[2] + r]])
            .into_iter()
            .map(|(k, b)| {
                let q = b.point_proche(corps);
                let d = ((q[0] - corps[0]).powi(2) + (q[1] - corps[1]).powi(2) + (q[2] - corps[2]).powi(2))
                    .sqrt();
                (k, d)
            })
            .filter(|(_, d)| *d < r)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(k, _)| k)
    }
}

/// Repousse le disque du personnage (centre `p`, pieds à `y`) hors de la boîte `b` d'une porte : rend le point
/// repoussé, ou `None` sans contact. Un contact par le haut ou le bas (seuil, linteau) ne repousse pas.
fn hors_porte(b: &Obb, p: P2, y: f64) -> Option<P2> {
    let c = b.capsule(
        [p[0], y + CAPSULE_PORTE_M.0, p[1]],
        [p[0], y + CAPSULE_PORTE_M.1, p[1]],
        RAYON,
    )?;
    let (nx, nz) = (c.normale[0], c.normale[2]);
    let l = nx.hypot(nz);
    (l >= 0.2).then(|| [p[0] + nx / l * c.profondeur, p[1] + nz / l * c.profondeur])
}

/// Murs des bâtiments pour les collisions du personnage : empreintes indexées, segments de murs calculés à la
/// demande pour les bâtiments approchés.
struct Obstacles {
    revision: u64,
    /// Fiches dont les murs étaient connus à la construction (refait quand d'autres arrivent).
    murs_connus: usize,
    index: mcf_carte::grille::Grille,
    ids: Vec<Id>,
    polys: Vec<Vec<P2>>,
    /// Segments de murs (m, repère de la carte) des bâtiments déjà approchés, et s'ils viennent d'un modèle.
    segments: HashMap<u32, (bool, Vec<[P2; 2]>)>,
}

impl Obstacles {
    fn de(carte: &mcf_carte::Carte, murs_connus: usize) -> Self {
        let (ids, polys): (Vec<Id>, Vec<Vec<P2>>) = carte
            .batiments
            .iter()
            .map(|(i, b)| (*i, b.empreinte.clone()))
            .unzip();
        Self {
            revision: carte.revisions.batiments,
            murs_connus,
            index: mcf_carte::grille::Grille::de_polygones(&polys, 32.0),
            ids,
            polys,
            segments: HashMap::new(),
        }
    }

    /// Murs du bâtiment `i` : coupe de son modèle si elle existe, sinon les côtés de son empreinte.
    fn murs(
        &mut self,
        i: u32,
        carte: &mcf_carte::Carte,
        catalogue: &super::modeles::Catalogue,
        murs: &MursFiches,
    ) -> &(bool, Vec<[P2; 2]>) {
        let (ids, polys) = (&self.ids, &self.polys);
        self.segments.entry(i).or_insert_with(|| {
            let id = ids[i as usize];
            let modele = carte.batiments.get(&id).and_then(|b| {
                let m = b.modele.as_ref()?;
                let fiche = catalogue.fiche(&m.fiche)?;
                let coupe = murs.get(&m.fiche)?.as_ref()?;
                let t = super::modeles::placement(fiche, b, 0.0)?;
                let monde = |p: P2| {
                    let q = t.transform_point(Vec3::new(p[0] as f32, HAUTEUR_COUPE_M, p[1] as f32));
                    [f64::from(q.x), f64::from(q.z)]
                };
                Some(
                    coupe
                        .murs
                        .iter()
                        .map(|[a, b]| [monde(*a), monde(*b)])
                        .collect::<Vec<_>>(),
                )
            });
            match modele {
                Some(s) => (true, s),
                None => {
                    let poly = &polys[i as usize];
                    let n = poly.len();
                    (false, (0..n).map(|k| [poly[k], poly[(k + 1) % n]]).collect())
                }
            }
        })
    }

    /// Déplace le disque du personnage de `depart` vers `voulu` sans traverser de mur : à chaque petit pas, il est
    /// repoussé hors des murs et des boîtes des portes qu'il touche (il glisse le long, contourne les coins). Un bloc
    /// dans lequel on se trouve au départ est ignoré (on peut en sortir). `y` : altitude des pieds (portes).
    #[allow(clippy::too_many_arguments)]
    fn deplacer(
        &mut self,
        depart: P2,
        voulu: P2,
        y: f64,
        carte: &mcf_carte::Carte,
        catalogue: &super::modeles::Catalogue,
        murs: &MursFiches,
        portes: Option<&PortesCarte>,
    ) -> P2 {
        let total = [voulu[0] - depart[0], voulu[1] - depart[1]];
        let pas = (total[0].hypot(total[1]) / PAS_MAX_M).ceil().max(1.0) as usize;
        let marge = RAYON + PAS_MAX_M + 0.05;
        let b = [
            [depart[0].min(voulu[0]) - marge, depart[1].min(voulu[1]) - marge],
            [depart[0].max(voulu[0]) + marge, depart[1].max(voulu[1]) + marge],
        ];
        let boites: Vec<Obb> = portes
            .map(|ps| ps.proches(b).into_iter().map(|(_, o)| o).collect())
            .unwrap_or_default();
        let proches = self.index.proches(&b);
        let mut actifs = Vec::with_capacity(proches.len());
        for &i in &proches {
            let (modele, _) = *self.murs(i, carte, catalogue, murs);
            if modele || !mcf_geo::polygone::contient(&self.polys[i as usize], depart) {
                actifs.push(i);
            }
        }
        let mut p = depart;
        for _ in 0..pas {
            p = [p[0] + total[0] / pas as f64, p[1] + total[1] / pas as f64];
            // Quelques passes : repoussé par un mur, on peut en toucher un autre (coin rentrant).
            for _ in 0..4 {
                let mut bouge = false;
                for b in &boites {
                    if let Some(q) = hors_porte(b, p, y) {
                        p = q;
                        bouge = true;
                    }
                }
                for &i in &actifs {
                    let (_, segs) = self.murs(i, carte, catalogue, murs);
                    for [a, s] in segs {
                        let q = point_proche(p, *a, *s);
                        let (dx, dz) = (p[0] - q[0], p[1] - q[1]);
                        let d = dx.hypot(dz);
                        if d >= RAYON {
                            continue;
                        }
                        // Pile sur le mur : on recule vers le départ.
                        let (nx, nz) = if d > 1e-9 {
                            (dx / d, dz / d)
                        } else {
                            let (rx, rz) = (depart[0] - p[0], depart[1] - p[1]);
                            let r = rx.hypot(rz).max(1e-9);
                            (rx / r, rz / r)
                        };
                        p = [p[0] + nx * (RAYON - d), p[1] + nz * (RAYON - d)];
                        bouge = true;
                    }
                }
                if !bouge {
                    break;
                }
            }
        }
        p
    }
}

impl Obstacles {
    /// Bâtiments modélisés dont l'empreinte contient `p` ou passe à moins de `marge` : (index, id, transformation du
    /// modèle posé sur le terrain, coupe).
    fn modeles_proches<'a>(
        &self,
        p: P2,
        marge: f64,
        carte: &mut mcf_carte::Carte,
        catalogue: &super::modeles::Catalogue,
        murs: &'a MursFiches,
    ) -> Vec<(u32, Id, Transform, &'a Coupe)> {
        let b = [[p[0] - marge, p[1] - marge], [p[0] + marge, p[1] + marge]];
        let proches = self.index.proches(&b);
        let terrain = Arc::clone(&carte.derive().terrain);
        proches
            .into_iter()
            .filter_map(|i| {
                let id = self.ids[i as usize];
                let bat = carte.batiments.get(&id)?;
                let fiche = catalogue.fiche(&bat.modele.as_ref()?.fiche)?;
                let coupe = murs.get(&bat.modele.as_ref()?.fiche)?.as_deref()?;
                let dalle = super::modeles::dalle(bat, &carte.relief, &terrain);
                let t = super::modeles::placement_dalle(fiche, bat, dalle)?;
                Some((i, id, t, coupe))
            })
            .collect()
    }

    /// Altitude de la dalle du bâtiment modélisé sous `p`, s'il y en a un.
    fn plancher(
        &self,
        p: P2,
        carte: &mut mcf_carte::Carte,
        catalogue: &super::modeles::Catalogue,
        murs: &MursFiches,
    ) -> Option<f64> {
        self.modeles_proches(p, 0.0, carte, catalogue, murs)
            .into_iter()
            .find(|(i, ..)| mcf_geo::polygone::contient(&self.polys[*i as usize], p))
            .map(|(_, _, t, c)| f64::from(t.translation.y) + f64::from(c.plancher))
    }
}

/// Point du segment `[a, b]` le plus proche de `p`.
fn point_proche(p: P2, a: P2, b: P2) -> P2 {
    let d = [b[0] - a[0], b[1] - a[1]];
    let l2 = d[0] * d[0] + d[1] * d[1];
    if l2 <= f64::EPSILON {
        return a;
    }
    let t = (((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / l2).clamp(0.0, 1.0);
    [a[0] + d[0] * t, a[1] + d[1] * t]
}

/// Coupe horizontale d'un triangle à `hauteur` : segment `(x, z)` s'il la traverse.
fn coupe_triangle(tri: [Vec3; 3], hauteur: f32) -> Option<[P2; 2]> {
    let mut pts: Vec<P2> = Vec::with_capacity(2);
    for k in 0..3 {
        let (a, b) = (tri[k], tri[(k + 1) % 3]);
        if (a.y < hauteur) != (b.y < hauteur) {
            let q = a + (b - a) * ((hauteur - a.y) / (b.y - a.y));
            pts.push([f64::from(q.x), f64::from(q.z)]);
        }
    }
    (pts.len() == 2 && mcf_geo::distance(pts[0], pts[1]) > 1e-4).then(|| [pts[0], pts[1]])
}

/// Plage de hauteurs (repère du modèle) où chercher la dalle du rez-de-chaussée (m).
const PLAGE_PLANCHER_M: (f32, f32) = (-0.3, 0.8);

/// Coupe horizontale à `hauteur` (repère du modèle) des maillages de collision `-col` / `-colonly` d'un modèle chargé :
/// murs fixes et dalle du rez-de-chaussée. Les `-col` sous un nœud de `portes` (indices du `.glb`, lus par
/// `mcf_monde`) sont ceux des portes : pas des murs. `None` si un maillage n'est pas (encore) disponible ; coupe vide
/// si le modèle n'a pas de collision utilisable.
fn couper(
    gltf: &Gltf,
    noeuds: &Assets<GltfNode>,
    gmeshes: &Assets<GltfMesh>,
    meshes: &Assets<Mesh>,
    hauteur: f32,
    portes: &HashSet<usize>,
) -> Option<Coupe> {
    let mut enfants = HashSet::new();
    for h in &gltf.nodes {
        enfants.extend(noeuds.get(h)?.children.iter().map(|c| c.id()));
    }
    // (nœud, transformation du parent, sous un nœud de porte).
    let mut pile: Vec<(Handle<GltfNode>, bevy::math::Affine3A, bool)> = gltf
        .nodes
        .iter()
        .filter(|h| !enfants.contains(&h.id()))
        .map(|h| (h.clone(), bevy::math::Affine3A::IDENTITY, false))
        .collect();
    let mut coupe = Coupe::default();
    // Aire des faces horizontales tournées vers le haut, par tranche de 5 cm : la plus grande est la dalle.
    let mut aires: HashMap<i32, f32> = HashMap::new();
    while let Some((h, parent, sous_porte)) = pile.pop() {
        let n = noeuds.get(&h)?;
        let m = parent * n.transform.compute_affine();
        // Porte (ce nœud ou un parent) : sa boîte vient de `mcf_monde`. Règle B (Boss, 2026-12-10, celle de
        // `mcf_monde::glb`) : un ouvrant nommé hors d'une porte animable (« ouvrant mort », sans extras de mouvement)
        // reste traversable : une collision qu'aucun geste visible ne peut ouvrir enfermerait le personnage dehors.
        let sous_porte = sous_porte || portes.contains(&n.index);
        if n.name.contains("-col")
            && !sous_porte
            && !mcf_monde::glb::ouvrant(&n.name)
            && let Some(gm) = &n.mesh
        {
            for prim in &gmeshes.get(gm)?.primitives {
                let mesh = meshes.get(&prim.mesh)?;
                let Some(VertexAttributeValues::Float32x3(pos)) = mesh.attribute(Mesh::ATTRIBUTE_POSITION)
                else {
                    continue;
                };
                let pos: Vec<Vec3> = pos.iter().map(|p| m.transform_point3(Vec3::from(*p))).collect();
                let idx: Vec<usize> = match mesh.indices() {
                    Some(i) => i.iter().collect(),
                    None => (0..pos.len()).collect(),
                };
                for t in idx.as_chunks::<3>().0 {
                    let (Some(a), Some(b), Some(c)) = (pos.get(t[0]), pos.get(t[1]), pos.get(t[2])) else {
                        continue;
                    };
                    if let Some(s) = coupe_triangle([*a, *b, *c], hauteur) {
                        coupe.murs.push(s);
                    }
                    let normale = (*b - *a).cross(*c - *a);
                    let y = (a.y + b.y + c.y) / 3.0;
                    // Normales parfois retournées (matériaux double face) : on garde les faces horizontales.
                    if normale.y.abs() > 0.95 * normale.length()
                        && (PLAGE_PLANCHER_M.0..=PLAGE_PLANCHER_M.1).contains(&y)
                    {
                        *aires.entry((y / 0.05).round() as i32).or_default() += normale.length() * 0.5;
                    }
                }
            }
        }
        // La porte se transmet à toute la descendance.
        pile.extend(n.children.iter().map(|c| (c.clone(), m, sous_porte)));
    }
    coupe.plancher = aires
        .into_iter()
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .map_or(0.0, |(k, _)| k as f32 * 0.05);
    Some(coupe)
}

/// Pendant la promenade : charge les modèles des fiches et en coupe les murs, une fois par fiche.
#[allow(clippy::too_many_arguments)]
fn couper_murs(
    assets: Res<AssetServer>,
    catalogue: Res<super::modeles::Catalogue>,
    gltfs: Res<Assets<Gltf>>,
    noeuds: Res<Assets<GltfNode>>,
    gmeshes: Res<Assets<GltfMesh>>,
    meshes: Res<Assets<Mesh>>,
    mut promenade: ResMut<Promenade>,
) {
    if !promenade.active || promenade.sans_collisions || promenade.support.is_some() {
        return;
    }
    let p = &mut *promenade;
    // Les portes d'abord : leurs nœuds sont retirés des murs.
    let Some(portes) = p.portes.as_ref() else {
        return;
    };
    for f in &catalogue.fiches {
        // Fiche hors de la carte : rien à couper.
        let Some(noeuds_portes) = portes.noeuds_par_fiche.get(&f.id) else {
            continue;
        };
        if p.murs.contains_key(&f.id) || !catalogue.disponibles.contains(&f.id) {
            continue;
        }
        let h = p
            .gltf_murs
            .entry(f.id.clone())
            .or_insert_with(|| assets.load(format!("{}/{}", super::modeles::DOSSIER, f.fichier)));
        if assets.load_state(h.id()).is_failed() {
            warn!(
                "promenade : modèle de {} illisible, son empreinte sert de mur",
                f.id
            );
            p.murs.insert(f.id.clone(), None);
            continue;
        }
        if !assets.is_loaded_with_dependencies(h.id()) {
            continue;
        }
        let Some(g) = gltfs.get(h.id()) else { continue };
        if let Some(coupe) = couper(g, &noeuds, &gmeshes, &meshes, HAUTEUR_COUPE_M, noeuds_portes) {
            debug!(
                "promenade : {} segment(s) de mur, {} nœud(s) de porte, dalle à {} m pour {}",
                coupe.murs.len(),
                noeuds_portes.len(),
                coupe.plancher,
                f.id
            );
            let vide = coupe.murs.is_empty();
            if vide {
                warn!(
                    "promenade : {} n'a pas de maillage de collision, son empreinte sert de mur",
                    f.id
                );
            }
            p.murs.insert(f.id.clone(), (!vide).then(|| Arc::new(coupe)));
            p.gltf_murs.remove(&f.id);
        }
    }
}

/// Pendant la promenade : mesure l'emprise des modèles de décor posés près du personnage, une fois par modèle.
#[allow(clippy::too_many_arguments)]
fn mesurer_decor(
    assets: Res<AssetServer>,
    biblio: Res<super::bibliotheque::Catalogue>,
    mut modeles: ResMut<super::decor::Modeles>,
    projet: Res<Projet>,
    gltfs: Res<Assets<Gltf>>,
    noeuds: Res<Assets<GltfNode>>,
    gmeshes: Res<Assets<GltfMesh>>,
    meshes: Res<Assets<Mesh>>,
    mut promenade: ResMut<Promenade>,
) {
    if !promenade.active || promenade.sans_collisions || promenade.support.is_some() {
        return;
    }
    let p = &mut *promenade;
    let centre = p.position;
    let voulus: std::collections::BTreeSet<&str> = projet
        .carte
        .decor
        .values()
        .filter(|o| mcf_geo::distance(o.position, centre) < PORTEE_DECOR_M)
        .map(|o| o.modele.as_str())
        .filter(|m| !p.emprises_decor.contains_key(*m))
        .collect();
    for id in voulus {
        // Végétation basse (herbes, buissons…) : traversée, jamais un obstacle (règle commune avec le jeu).
        if biblio.biblio.as_ref().is_some_and(|b| b.traversable(id)) {
            p.emprises_decor.insert(id.to_owned(), None);
            continue;
        }
        let Some(chemin) = modeles.chemin(&biblio, id) else {
            // Modèle absent : l'objet n'est qu'une marque, il n'arrête rien.
            p.emprises_decor.insert(id.to_owned(), None);
            continue;
        };
        let h = p
            .gltf_decor
            .entry(id.to_owned())
            .or_insert_with(|| assets.load(chemin));
        if assets.load_state(h.id()).is_failed() {
            p.emprises_decor.insert(id.to_owned(), None);
            continue;
        }
        if !assets.is_loaded_with_dependencies(h.id()) {
            continue;
        }
        let Some(g) = gltfs.get(h.id()) else { continue };
        if let Some(e) = emprise_modele(g, &noeuds, &gmeshes, &meshes, BANDE_DECOR_M) {
            p.emprises_decor.insert(id.to_owned(), e);
            p.gltf_decor.remove(id);
        }
    }
}

/// Racine du personnage.
#[derive(Component)]
struct Marcheur;

/// Nœud visuel d'une porte, déjà animé : rang dans [`PortesCarte::liste`], pose locale fermée, transformation
/// globale de son parent et origine du nœud (pivot) dans le monde, relevées au premier geste.
#[derive(Component)]
struct PorteVisuelle {
    rang: usize,
    fermee: Transform,
    parent: bevy::math::Affine3A,
    origine: Vec3,
}

/// Déplacement (repère du monde) d'un nœud de porte à la fraction lissée `k` : le mouvement de `mcf_monde`, autour
/// de `origine` (l'origine visuelle du nœud, son pivot : la même que celle du monde aux arrondis près).
fn deplacement(m: &MouvementPorte, origine: Vec3, k: f32) -> bevy::math::Affine3A {
    use bevy::math::Affine3A;
    let v = |a: [f64; 3]| Vec3::new(a[0] as f32, a[1] as f32, a[2] as f32);
    let autour =
        |lin: Affine3A| Affine3A::from_translation(origine) * lin * Affine3A::from_translation(-origine);
    match *m {
        MouvementPorte::Rotation {
            axe,
            angle_ouvert_rad,
            ..
        } => match v(axe).try_normalize() {
            Some(a) => autour(Affine3A::from_axis_angle(a, angle_ouvert_rad as f32 * k)),
            None => Affine3A::IDENTITY,
        },
        MouvementPorte::Translation { direction, course_m } => {
            Affine3A::from_translation(v(direction) * (course_m as f32 * k))
        }
        MouvementPorte::Enroulement {
            axe, echelle_ouverte, ..
        } => match v(axe).try_normalize() {
            // Échelle `f` le long de l'axe : I + (f − 1)·a·aᵀ.
            Some(a) => {
                let f = 1.0 + (echelle_ouverte as f32 - 1.0) * k;
                let aat = Mat3::from_cols(a * a.x, a * a.y, a * a.z);
                autour(Affine3A::from_mat3(Mat3::IDENTITY + aat * (f - 1.0)))
            }
            None => Affine3A::IDENTITY,
        },
    }
}

/// Entité descendante de `racine` nommée `nom` (parcours borné).
fn descendant(racine: Entity, nom: &str, enfants: &Query<&Children>, noms: &Query<&Name>) -> Option<Entity> {
    let mut pile = vec![racine];
    let mut vus = 0;
    while let Some(e) = pile.pop() {
        vus += 1;
        if vus > 20_000 {
            return None;
        }
        if noms.get(e).is_ok_and(|n| n.as_str() == nom) {
            return Some(e);
        }
        if let Ok(c) = enfants.get(e) {
            pile.extend(c.iter());
        }
    }
    None
}

/// Pendant la promenade (à pied sur la carte) : lit les portes de la carte par `mcf_monde::Monde::portes` à l'entrée,
/// et de nouveau si le bâti a changé depuis la dernière lecture. Les portes déjà animées reviennent fermées.
fn lire_portes(
    mut commands: Commands,
    mut promenade: ResMut<Promenade>,
    mut projet: ResMut<Projet>,
    mut visuelles: Query<(Entity, &mut Transform, &PorteVisuelle)>,
) {
    let revision = projet.carte.revisions.batiments;
    if !promenade.active
        || promenade.support.is_some()
        || promenade.portes.as_ref().is_some_and(|p| p.revision == revision)
    {
        return;
    }
    let (nouvelles, resultat) = PortesCarte::lire(&mut projet.carte);
    match resultat {
        Ok(duree) => info!(
            "promenade : {} porte(s) lues par mcf_monde::Monde::portes en {:.0} ms",
            nouvelles.liste.len(),
            duree.as_secs_f64() * 1000.0
        ),
        Err(e) => {
            warn!("promenade : monde refusé, portes non lues : {e}");
            projet.echec(format!(
                "Promenade : portes non lues ({e}). E n'ouvre aucune porte."
            ));
        }
    }
    for (e, mut t, v) in &mut visuelles {
        *t = v.fermee;
        commands.entity(e).remove::<PorteVisuelle>();
    }
    let p = &mut *promenade;
    // Murs à recouper : fiches dont les nœuds de porte ont changé (ou nouvelles sur la carte).
    let ancien = p.portes.as_ref().map(|a| &a.noeuds_par_fiche);
    p.murs
        .retain(|f, _| ancien.is_some_and(|a| a.get(f) == nouvelles.noeuds_par_fiche.get(f)));
    p.obstacles = None;
    p.portes = Some(nouvelles);
}

/// Pendant la promenade : E ouvre ou ferme la porte la plus proche (boîte de collision et nœud visuel).
#[allow(clippy::too_many_arguments)]
fn ouvrir_portes(
    mut commands: Commands,
    touches: Res<ButtonInput<KeyCode>>,
    zone: Res<ZoneVues>,
    fenetres: Query<&Window>,
    instances: Res<super::modeles::Instances>,
    orbite: Res<Orbite>,
    mut promenade: ResMut<Promenade>,
    mut projet: ResMut<Projet>,
    enfants: Query<&Children>,
    noms: Query<&Name>,
    noeuds: Query<(&Transform, &GlobalTransform, Option<&ChildOf>), Without<PorteVisuelle>>,
    globaux: Query<&GlobalTransform>,
) {
    if !promenade.active
        || promenade.support.is_some()
        || zone.clavier_ui
        || !fenetres.iter().any(|f| f.focused)
        || !touches.just_pressed(KeyCode::KeyE)
    {
        return;
    }
    let pied = [
        promenade.position[0],
        f64::from(orbite.cible.y),
        promenade.position[1],
    ];
    let Some(portes) = promenade.portes.as_mut() else {
        return;
    };
    let Some(rang) = portes.plus_proche(pied) else {
        projet.info("Promenade : aucune porte à portée (E).");
        return;
    };
    let o = &mut portes.ouvertures[rang];
    o.voulue = if o.voulue > 0.5 { 0.0 } else { 1.0 };
    let porte = &portes.liste[rang];
    // Nœud visuel : relevé au premier geste (une fois animé, il garde sa pose fermée d'origine).
    let Some(entite) = instances
        .0
        .get(&porte.batiment)
        .and_then(|(racine, _)| descendant(*racine, &porte.noeud, &enfants, &noms))
    else {
        return;
    };
    let Ok((t, g, parent)) = noeuds.get(entite) else {
        return;
    };
    let parent = parent
        .and_then(|c| globaux.get(c.parent()).ok())
        .map_or(bevy::math::Affine3A::IDENTITY, |g| g.affine());
    commands.entity(entite).insert(PorteVisuelle {
        rang,
        fermee: *t,
        parent,
        origine: g.translation(),
    });
}

/// Fait avancer les portes vers leur état voulu (environ 0,7 s pour une ouverture complète) et pose leurs nœuds
/// visuels.
fn animer_portes(
    edition: Res<super::Edition>,
    temps: Res<Time>,
    mut promenade: ResMut<Promenade>,
    mut visuelles: Query<(&mut Transform, &PorteVisuelle)>,
) {
    let Some(portes) = promenade.portes.as_mut() else {
        return;
    };
    // La conduite conserve la pose de chaque porte à son démarrage.
    if edition.conduite {
        return;
    }
    let pas = temps.delta_secs() * 1.5;
    let mut bougent = HashSet::new();
    for (k, o) in portes.ouvertures.iter_mut().enumerate() {
        if o.actuelle != o.voulue {
            o.actuelle = if o.voulue > o.actuelle {
                (o.actuelle + pas).min(o.voulue)
            } else {
                (o.actuelle - pas).max(o.voulue)
            };
            bougent.insert(k);
        }
    }
    for (mut t, v) in &mut visuelles {
        if !bougent.contains(&v.rang) {
            continue;
        }
        let (Some(p), Some(o)) = (portes.liste.get(v.rang), portes.ouvertures.get(v.rang)) else {
            continue;
        };
        let monde = deplacement(&p.mouvement, v.origine, o.lissee());
        let local = v.parent.inverse() * monde * v.parent * v.fermee.compute_affine();
        *t = Transform::from_matrix(Mat4::from(local));
    }
}

fn chemin_modele() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("assets")
        .join(MODELE)
}

#[allow(clippy::too_many_arguments)]
fn basculer(
    mut commands: Commands,
    touches: Res<ButtonInput<KeyCode>>,
    zone: Res<ZoneVues>,
    assets: Res<AssetServer>,
    gltfs: Res<Assets<Gltf>>,
    mut graphes: ResMut<Assets<AnimationGraph>>,
    mut promenade: ResMut<Promenade>,
    mut edition: ResMut<Edition>,
    mut projet: ResMut<Projet>,
    mut orbite: ResMut<Orbite>,
    navigation: Res<super::navires::Navigation>,
    bateaux: Query<(&mcf_navire::pont::PontPraticable, &Transform), With<super::navires::Bateau>>,
    manettes: Query<&Gamepad, With<mcf_vehicule::ManetteActive>>,
    fenetres: Query<&Window>,
) {
    let manette = manettes.iter().next();
    if promenade.support.is_some()
        && (!edition.navigation || promenade.support.is_some_and(|e| bateaux.get(e).is_err()))
    {
        edition.promenade = false;
    }
    if !zone.clavier_ui
        && fenetres.iter().any(|f| f.focused)
        && (touches.just_pressed(KeyCode::KeyP)
            || (edition.promenade && touches.just_pressed(KeyCode::Escape))
            || (edition.navigation && manette.is_some_and(|m| m.just_pressed(GamepadButton::West)))
            || (promenade.support.is_some() && manette.is_some_and(|m| m.just_pressed(GamepadButton::East))))
    {
        edition.promenade = !edition.promenade;
    }
    // Entrée en promenade.
    if edition.promenade && !promenade.active {
        if edition.conduite {
            edition.promenade = false;
            projet.echec("Promenade : quittez d'abord la navigation (N) ou la conduite (V).");
            return;
        }
        let embarquement = if edition.navigation {
            let Some(e) = navigation.navire_pilote() else {
                edition.promenade = false;
                return;
            };
            let Ok((pont, t)) = bateaux.get(e) else {
                edition.promenade = false;
                projet.info("Pont en cours de chargement : réessayez P une fois le navire prêt.");
                return;
            };
            Some((e, pont.poste_arriere(), *t))
        } else {
            None
        };
        if !chemin_modele().is_file() {
            edition.promenade = false;
            projet.echec(format!(
                "Promenade : modèle introuvable ({}). Copiez perso_joueur_std.glb du jeu \
                 (assets/personnages/perso_joueur_std/) à cet endroit.",
                chemin_modele().display()
            ));
            return;
        }
        promenade.active = true;
        promenade.gltf.get_or_insert_with(|| assets.load(MODELE));
        let depart = super::depart::prendre(&mut edition, &orbite);
        promenade.support = embarquement.map(|(e, ..)| e);
        promenade.position = depart.position;
        orbite.lacet = depart.cap;
        let sol = projet.carte.derive().terrain.hauteur(depart.position) as f32;
        orbite.cible = depart.xz().extend(sol).xzy();
        // Le modèle regarde vers +Z : même convention que dans `marcher`.
        let avant = depart.avant();
        promenade.cap = bevy::math::ops::atan2(avant.x, avant.y);
        if let Some((_, local, t)) = embarquement {
            promenade.pied_local = local;
            let monde = t.transform_point(local);
            promenade.position = [f64::from(monde.x), f64::from(monde.z)];
            promenade.cap = std::f32::consts::FRAC_PI_2;
            orbite.cible = monde;
            let avant = t.rotation * Vec3::X;
            orbite.lacet = bevy::math::ops::atan2(-avant.x, -avant.z);
        }
        promenade.camera_avant = Some((orbite.distance, orbite.tangage, orbite.elevation));
        orbite.distance = 5.0;
        orbite.tangage = 0.3;
        orbite.elevation = REGARD;
        edition.disposition = Disposition::Perspective;
        projet.info(if promenade.support.is_some() {"Sur le pont : ZQSD / stick gauche pour marcher, Maj pour courir, P / Échap pour reprendre le poste arrière. Le navire poursuit sa route."} else {"Promenade : ZQSD pour marcher, Maj pour courir, clic droit pour tourner la caméra, P ou Échap pour sortir."});
    }
    // Sortie.
    if !edition.promenade && promenade.active {
        promenade.active = false;
        if let Some(e) = promenade.marcheur.take() {
            commands.entity(e).try_despawn();
        }
        let etait_embarque = promenade.support.take().is_some();
        if let Some((d, t, e)) = promenade.camera_avant.take()
            && (!etait_embarque || edition.navigation)
        {
            orbite.distance = d;
            orbite.tangage = t;
            orbite.elevation = e;
        }
        projet.info("Promenade terminée.");
        return;
    }
    // Personnage à poser dès que le modèle est chargé.
    if promenade.active
        && promenade.marcheur.is_none()
        && let Some(h) = &promenade.gltf
        && assets.is_loaded_with_dependencies(h)
        && let Some(gltf) = gltfs.get(h)
    {
        let Some(scene) = gltf.default_scene.clone() else {
            projet.echec("Promenade : le modèle n'a pas de scène.");
            edition.promenade = false;
            return;
        };
        if promenade.graphe.is_none() {
            let clips: Option<Vec<_>> = CLIPS
                .iter()
                .map(|n| gltf.named_animations.get(*n).cloned())
                .collect();
            let Some(clips) = clips else {
                projet.echec(format!("Promenade : clips {CLIPS:?} absents du modèle."));
                edition.promenade = false;
                return;
            };
            let (graphe, noeuds) = AnimationGraph::from_clips(clips);
            promenade.graphe = Some((graphes.add(graphe), noeuds));
        }
        let modele = commands
            .spawn((
                WorldAssetRoot(scene),
                Transform::from_xyz(0.0, SEMELLE * ECHELLE, 0.0).with_scale(Vec3::splat(ECHELLE)),
                RenderLayers::layer(COUCHE_3D),
            ))
            .observe(preparer_animations)
            .id();
        let e = commands
            .spawn((
                Marcheur,
                // Empreintes dans la neige (mcf_meteo), pieds à l'origine.
                mcf_meteo::LaisseTraces::default(),
                Transform::default(),
                Visibility::default(),
                RenderLayers::layer(COUCHE_3D),
            ))
            .add_child(modele)
            .id();
        promenade.marcheur = Some(e);
        if let Some(navire) = promenade.support {
            commands
                .entity(e)
                .insert(ChildOf(navire))
                .remove::<mcf_meteo::LaisseTraces>();
        }
        promenade.allure = Allure::Arret;
    }
}

/// Scène du modèle instanciée : couche 3D sur toute la hiérarchie (sinon la caméra 3D ne la voit pas), découpe alpha
/// des yeux et cheveux, graphe d'animation branché sur le lecteur, attente en boucle.
fn preparer_animations(
    pret: On<WorldInstanceReady>,
    mut commands: Commands,
    promenade: Res<Promenade>,
    enfants: Query<&Children>,
    mut lecteurs: Query<&mut AnimationPlayer>,
    materiaux_gltf: Query<(&GltfMaterialName, &MeshMaterial3d<StandardMaterial>)>,
    mut materiaux: ResMut<Assets<StandardMaterial>>,
) {
    let racine = pret.event_target();
    let Some((graphe, noeuds)) = &promenade.graphe else {
        return;
    };
    {
        for e in enfants.iter_descendants(racine) {
            commands.entity(e).insert(RenderLayers::layer(COUCHE_3D));
            if let Ok((nom, m)) = materiaux_gltf.get(e)
                && MATERIAUX_DECOUPES.contains(&nom.0.as_str())
                && let Some(mut mat) = materiaux.get_mut(&m.0)
                && !matches!(mat.alpha_mode, AlphaMode::Mask(_))
            {
                mat.alpha_mode = AlphaMode::Mask(0.5);
            }
            if let Ok(mut lecteur) = lecteurs.get_mut(e) {
                let mut transitions = AnimationTransitions::new();
                transitions.play(&mut lecteur, noeuds[0], Duration::ZERO).repeat();
                commands
                    .entity(e)
                    .insert((AnimationGraphHandle(graphe.clone()), transitions));
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn marcher(
    catalogue: Res<super::modeles::Catalogue>,
    touches: Res<ButtonInput<KeyCode>>,
    temps: Res<Time>,
    zone: Res<ZoneVues>,
    mut promenade: ResMut<Promenade>,
    mut projet: ResMut<Projet>,
    mut orbite: ResMut<Orbite>,
    mut racines: Query<&mut Transform, With<Marcheur>>,
    enfants: Query<&Children>,
    mut lecteurs: Query<(&mut AnimationPlayer, &mut AnimationTransitions)>,
    mut plan: Gizmos<GizmosPlan>,
    bateaux: Query<
        (&mcf_navire::pont::PontPraticable, &Transform),
        (With<super::navires::Bateau>, Without<Marcheur>),
    >,
    manettes: Query<&Gamepad, With<mcf_vehicule::ManetteActive>>,
    fenetres: Query<&Window>,
) {
    if !promenade.active {
        return;
    }
    // Direction voulue, relative à la caméra.
    let (s, c) = bevy::math::ops::sin_cos(orbite.lacet);
    let avant = Vec2::new(-s, -c);
    let droite = Vec2::new(c, -s);
    let mut d = Vec2::ZERO;
    let commandes_actives = !zone.clavier_ui && fenetres.iter().any(|f| f.focused);
    if commandes_actives {
        for (k, v) in [
            (KeyCode::KeyW, avant),
            (KeyCode::KeyS, -avant),
            (KeyCode::KeyA, -droite),
            (KeyCode::KeyD, droite),
        ] {
            if touches.pressed(k) {
                d += v;
            }
        }
        if promenade.support.is_some()
            && let Some(m) = manettes.iter().next()
        {
            let stick = m.left_stick();
            if stick.length() > 0.12 {
                d += droite * stick.x + avant * stick.y;
            }
            let camera = m.right_stick();
            if camera.length() > 0.12 {
                orbite.lacet -= camera.x * 1.8 * temps.delta_secs();
                orbite.tangage = (orbite.tangage - camera.y * 1.3 * temps.delta_secs()).clamp(0.05, 1.55);
            }
        }
    }
    if commandes_actives && promenade.support.is_none() && touches.just_pressed(KeyCode::KeyC) {
        promenade.sans_collisions = !promenade.sans_collisions;
        projet.info(if promenade.sans_collisions {
            "Promenade : physique des bâtiments coupée (C pour la remettre)."
        } else {
            "Promenade : physique des bâtiments active, on ne traverse plus les murs (C pour la couper)."
        });
    }
    let court = commandes_actives
        && (touches.pressed(KeyCode::ShiftLeft)
            || touches.pressed(KeyCode::ShiftRight)
            || (promenade.support.is_some()
                && manettes
                    .iter()
                    .next()
                    .is_some_and(|m| m.pressed(GamepadButton::LeftThumb))));
    let mut allure = match (d.length_squared() > 0.0, court) {
        (false, _) => Allure::Arret,
        (true, false) => Allure::Marche,
        (true, true) => Allure::Course,
    };
    let embarque = promenade.support.and_then(|e| bateaux.get(e).ok());
    if let Some((pont, t)) = embarque {
        if allure != Allure::Arret {
            let local = t.rotation.inverse() * Vec3::new(d.x, 0.0, d.y);
            let direction = local.xz().normalize_or_zero();
            let vitesse = if court { COURSE } else { MARCHE };
            let avant = promenade.pied_local;
            promenade.pied_local = pont.deplacer(avant, direction * vitesse * temps.delta_secs().min(0.1));
            if promenade.pied_local.distance_squared(avant) < 1e-8 {
                allure = Allure::Arret;
            } else {
                let voulu = bevy::math::ops::atan2(direction.x, direction.y);
                let ecart = (voulu - promenade.cap + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU)
                    - std::f32::consts::PI;
                promenade.cap += ecart * (temps.delta_secs() * 12.0).min(1.0);
            }
        }
    } else if allure != Allure::Arret {
        let d = d.normalize();
        let v = if allure == Allure::Course { COURSE } else { MARCHE };
        let dt = temps.delta_secs().min(0.1);
        let suivant = [
            promenade.position[0] + f64::from(d.x * v * dt),
            promenade.position[1] + f64::from(d.y * v * dt),
        ];
        // Physique des bâtiments : on ne traverse pas un mur, on glisse le long.
        let depart = promenade.position;
        let connus = promenade.murs.len();
        let arrivee = if promenade.sans_collisions {
            suivant
        } else {
            let p = &mut *promenade;
            if p.obstacles
                .as_ref()
                .is_none_or(|o| o.revision != projet.carte.revisions.batiments || o.murs_connus != connus)
            {
                p.obstacles = Some(Obstacles::de(&projet.carte, connus));
            }
            let apres_bati = match p.obstacles.as_mut() {
                Some(o) => o.deplacer(
                    depart,
                    suivant,
                    f64::from(orbite.cible.y),
                    &projet.carte,
                    &catalogue,
                    &p.murs,
                    p.portes.as_ref(),
                ),
                None => suivant,
            };
            // Décor proche : refait quand il change, qu'une emprise arrive ou qu'on s'est éloigné.
            if p.obstacles_decor.as_ref().is_none_or(|o| {
                o.revision != projet.carte.revisions.decor
                    || o.connues != p.emprises_decor.len()
                    || mcf_geo::distance(o.centre, depart) > PORTEE_DECOR_M * 0.25
            }) {
                p.obstacles_decor = Some(ObstaclesDecor::de(&projet.carte, &p.emprises_decor, depart));
            }
            match p.obstacles_decor.as_ref() {
                Some(o) => o.repousser(depart, apres_bati),
                None => apres_bati,
            }
        };
        if projet.carte.manifeste.contient(arrivee) {
            promenade.position = arrivee;
        }
        // Le modèle regarde vers +Z (glTF) : cap = angle de +Z vers la direction de marche.
        let voulu = bevy::math::ops::atan2(d.x, d.y);
        let ecart = (voulu - promenade.cap + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU)
            - std::f32::consts::PI;
        promenade.cap += ecart * (dt * 12.0).min(1.0);
    }
    let p = promenade.position;
    let pied = if let Some((_, t)) = embarque {
        t.transform_point(promenade.pied_local)
    } else {
        let mut h = hauteur_pieds(&mut projet.carte, p, f64::from(orbite.cible.y));
        // Dans un bâtiment modélisé : sur sa dalle, pas sur le terrain caché dessous.
        if !promenade.sans_collisions
            && let Some(o) = promenade.obstacles.as_ref()
            && let Some(dalle) = o.plancher(p, &mut projet.carte, &catalogue, &promenade.murs)
        {
            h = dalle;
        }
        Vec3::new(p[0] as f32, h as f32, p[1] as f32)
    };
    promenade.position = [f64::from(pied.x), f64::from(pied.z)];
    // Caméra : la cible suit le personnage (la caméra 3D remet sa hauteur au sol, `elevation` = hauteur du regard).
    orbite.cible = pied;
    orbite.elevation = REGARD;
    plan.circle(
        Isometry3d::new(
            pied.with_y(projet.carte.manifeste.altitude_max_m as f32 + 40.0),
            Quat::from_rotation_arc(Vec3::Z, Vec3::Y),
        ),
        6.0,
        Color::srgb(1.0, 0.3, 0.1),
    );
    let Some(racine) = promenade.marcheur else {
        return;
    };
    if let Ok(mut t) = racines.get_mut(racine) {
        t.translation = if embarque.is_some() {
            promenade.pied_local
        } else {
            pied
        };
        t.rotation = Quat::from_rotation_y(promenade.cap);
    }
    // Clip selon l'allure (fondu 0,2 s).
    if allure != promenade.allure
        && let Some((_, noeuds)) = &promenade.graphe
    {
        for e in enfants.iter_descendants(racine) {
            if let Ok((mut lecteur, mut transitions)) = lecteurs.get_mut(e) {
                transitions
                    .play(&mut lecteur, noeuds[allure.clip()], Duration::from_millis(200))
                    .repeat();
            }
        }
        promenade.allure = allure;
    }
}

/// Demi-pointure : les pieds se posent sur le point le plus haut du sol dans ce rayon (m), pour qu'aucun ne
/// s'enfonce dans une bosse du terrain.
const DEMI_PIED_M: f64 = 0.12;

/// Altitude où poser les pieds : le sol **affiché** (triangles du maillage, pas l'interpolation bilinéaire qui
/// passait jusqu'à plusieurs centimètres sous la surface vue), au plus haut sous les deux pieds, ou le sol
/// dans le volume praticable d'une grotte ou d'un tunnel. Une ouverture n'a plus de collision de terrain ;
/// au-dessus d'un tunnel couvert, le personnage garde le terrain, sans être téléporté sous terre.
fn hauteur_pieds(carte: &mut mcf_carte::Carte, p: P2, y: f64) -> f64 {
    let d = carte.derive();
    let t = &d.terrain;
    let mut h = t.hauteur_maillage(p);
    for (dx, dz) in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
        h = h.max(t.hauteur_maillage([p[0] + dx * DEMI_PIED_M, p[1] + dz * DEMI_PIED_M]));
    }
    let mut sous_terre: Option<f64> = None;
    for g in d.grottes.values() {
        if let Some(s) = g.sol(p)
            && let Some((ecart, _)) = g.proche(p)
            && g.voute(ecart) >= 1.8
            && y >= s - 0.6
            && y + 1.65 <= s + g.voute(ecart) + 0.15
            && (g.perce(p, h, 0.25) || y < h - 0.5)
            && sous_terre.is_none_or(|ancien| (y - s).abs() < (y - ancien).abs())
        {
            sous_terre = Some(s);
        }
    }
    if let Some(s) = sous_terre {
        return s;
    }
    h
}

#[cfg(test)]
mod tests {
    use super::*;
    use mcf_carte::{Batiment, Carte, Famille, Manifeste, Origine, batiments::empreinte_rectangle};

    #[test]
    fn entree_du_tunnel_franchissable_sans_aspirer_le_personnage_sur_le_toit() {
        let mut c = Carte::nouvelle(Manifeste::nouveau("tunnel", 256.0)).expect("carte");
        for z in 0..c.relief.nz {
            for x in 0..c.relief.nx {
                let p = c.relief.position(x, z);
                c.relief.h[z * c.relief.nx + x] = ((p[0] + 15.0) * 0.3).max(0.0) as f32;
            }
        }
        let id = c
            .creuser_grotte(
                &[[-20.0, 0.0], [30.0, 0.0]],
                mcf_carte::paysage::GenreSouterrain::Tunnel,
                (6.0, 4.0),
                None,
            )
            .expect("tunnel");
        c.modifier("Sol du tunnel", |tx| {
            tx.paysage().grottes.get_mut(&id).expect("grotte").sols = vec![0.0, 0.0];
            Ok(())
        })
        .expect("sol");
        let mut y = 0.0;
        for x in -24..=5 {
            y = hauteur_pieds(&mut c, [f64::from(x), 0.0], y);
            assert!(y.abs() < 0.01, "terrain fantôme à x={x} : {y}");
        }
        let toit = c.derive().terrain.hauteur_maillage([15.0, 0.0]);
        assert!(hauteur_pieds(&mut c, [15.0, 0.0], toit) >= toit - 0.1);
    }

    /// Carte avec un bloc de 10 × 10 m centré en (0, 0), tourné de `cap` degrés.
    fn carte(cap: f64) -> Carte {
        let mut c = Carte::nouvelle(Manifeste::nouveau("t", 512.0)).expect("carte");
        c.modifier("bloc", |tx| {
            tx.poser_batiment(
                Id::nouveau(),
                Batiment {
                    empreinte: empreinte_rectangle([0.0, 0.0], 10.0, 10.0, cap),
                    niveaux: 2,
                    hauteur_niveau_m: 3.0,
                    famille: Famille::Residentiel,
                    origine: Origine::Manuel,
                    verrou: false,
                    affectation: None,
                    modele: None,
                    decalage_y_m: 0.0,
                    fondation: None,
                },
            );
            Ok(())
        })
        .expect("pose");
        c
    }

    /// Marche `n` pas de `pas` m dans la direction `d`, comme `marcher` (pieds à y = 0).
    fn marche_portes(c: &Carte, portes: Option<&PortesCarte>, depart: P2, d: P2, pas: f64, n: usize) -> P2 {
        let cat = super::super::modeles::Catalogue::default();
        let murs = MursFiches::new();
        let mut o = Obstacles::de(c, 0);
        let mut p = depart;
        for _ in 0..n {
            p = o.deplacer(
                p,
                [p[0] + d[0] * pas, p[1] + d[1] * pas],
                0.0,
                c,
                &cat,
                &murs,
                portes,
            );
        }
        p
    }

    fn marche(c: &Carte, depart: P2, d: P2, pas: f64, n: usize) -> P2 {
        marche_portes(c, None, depart, d, pas, n)
    }

    /// Une porte de 1 m × 2 m × 4 cm dans le plan z = 0, charnière verticale en x = 0, qui s'ouvre d'un quart de
    /// tour (comme une porte de `mcf_monde::Monde::portes`).
    fn une_porte() -> PortesCarte {
        let porte = PorteCollision {
            id: "0000000000000001/Door".into(),
            batiment: Id(1),
            noeud: "Door".into(),
            indice_noeud: 3,
            obb: Obb {
                centre: [0.5, 1.0, 0.0],
                axes: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
                demi: [0.5, 1.0, 0.02],
            },
            mouvement: MouvementPorte::Rotation {
                pivot: [0.0; 3],
                axe: [0.0, 1.0, 0.0],
                angle_ouvert_rad: std::f64::consts::FRAC_PI_2,
            },
        };
        PortesCarte {
            revision: 0,
            liste: vec![porte],
            ouvertures: vec![Ouverture::default()],
            noeuds_par_fiche: HashMap::new(),
        }
    }

    /// Fermée, la porte arrête le personnage ; ouverte (quart de tour vers −Z), il passe par l'embrasure. E vise la
    /// porte à portée, pas au-delà.
    #[test]
    fn la_porte_bloque_fermee_et_laisse_passer_ouverte() {
        let c = Carte::nouvelle(Manifeste::nouveau("t", 512.0)).expect("carte");
        let mut portes = une_porte();
        // De z = 2 vers z = −4, au milieu de l'embrasure (x = 0,5) : arrêté devant la face +Z, à son rayon.
        let p = marche_portes(&c, Some(&portes), [0.5, 2.0], [0.0, -1.0], 0.06, 100);
        assert!(p[1] >= 0.02 + RAYON - 1e-3, "traverse la porte fermée : {p:?}");
        assert!(p[1] < 0.02 + RAYON + 0.05, "arrêté trop tôt : {p:?}");
        assert_eq!(portes.plus_proche([p[0], 0.0, p[1]]), Some(0));
        assert_eq!(portes.plus_proche([0.5, 0.0, 5.0]), None, "trop loin");
        // Ouverte : la boîte est le long de x = 0, de z = 0 à z = −1 ; on passe en x = 0,5.
        portes.ouvertures[0] = Ouverture {
            actuelle: 1.0,
            voulue: 1.0,
        };
        let q = marche_portes(&c, Some(&portes), [0.5, 2.0], [0.0, -1.0], 0.06, 100);
        assert!(q[1] < -3.0, "bloqué par la porte ouverte : {q:?}");
        // À mi-course (45°), la boîte est en travers : le personnage glisse le long, jamais dedans.
        portes.ouvertures[0].actuelle = 0.5;
        let boite = portes.liste[0].boite_a(0.5);
        let mut r = [0.3, 2.0];
        for _ in 0..100 {
            r = marche_portes(&c, Some(&portes), r, [0.0, -1.0], 0.06, 1);
            let contact = boite.capsule(
                [r[0], CAPSULE_PORTE_M.0, r[1]],
                [r[0], CAPSULE_PORTE_M.1, r[1]],
                RAYON,
            );
            assert!(
                contact.is_none_or(|c| c.profondeur < 1e-3),
                "dans la porte à mi-course : {r:?} {contact:?}"
            );
        }
    }

    /// Le nœud visuel suit le mouvement du monde : quart de tour autour de la charnière, puis volet et coulissante.
    #[test]
    fn deplacement_du_noeud_comme_le_monde() {
        let porte = une_porte().liste.remove(0);
        let d = deplacement(&porte.mouvement, Vec3::ZERO, 1.0);
        // Le bord libre (1, 1, 0) va en (0, 1, −1), comme `PorteCollision::boite_a`.
        assert!(
            d.transform_point3(Vec3::new(1.0, 1.0, 0.0))
                .abs_diff_eq(Vec3::new(0.0, 1.0, -1.0), 1e-5)
        );
        let b = porte.boite_a(1.0);
        let c = d.transform_point3(Vec3::new(0.5, 1.0, 0.0));
        assert!((c - Vec3::new(b.centre[0] as f32, b.centre[1] as f32, b.centre[2] as f32)).length() < 1e-5);
        let volet = MouvementPorte::Enroulement {
            origine: [0.0, 2.0, 0.0],
            axe: [0.0, -1.0, 0.0],
            echelle_ouverte: 0.1,
        };
        let d = deplacement(&volet, Vec3::new(0.0, 2.0, 0.0), 1.0);
        assert!(
            d.transform_point3(Vec3::ZERO)
                .abs_diff_eq(Vec3::new(0.0, 1.8, 0.0), 1e-5)
        );
        let glisse = MouvementPorte::Translation {
            direction: [1.0, 0.0, 0.0],
            course_m: 0.9,
        };
        let d = deplacement(&glisse, Vec3::ZERO, 0.5);
        assert!(
            d.transform_point3(Vec3::ZERO)
                .abs_diff_eq(Vec3::new(0.45, 0.0, 0.0), 1e-5)
        );
    }

    /// Un banc (rectangle de 2 × 0,6 m) arrête le personnage, qui glisse le long ; posé dedans, il peut en sortir.
    #[test]
    fn le_decor_arrete_le_personnage() {
        let banc = ObstaclesDecor {
            revision: 0,
            connues: 0,
            centre: [0.0, 0.0],
            polys: vec![vec![[-1.0, -0.3], [1.0, -0.3], [1.0, 0.3], [-1.0, 0.3]]],
        };
        let mut p = [0.2, -2.0];
        for _ in 0..40 {
            let suivant = [p[0], p[1] + 0.1];
            p = banc.repousser(p, suivant);
        }
        assert!(p[1] <= -0.3 - RAYON + 1e-6, "traverse le banc : {p:?}");
        // En biais, on glisse le long du banc.
        let mut q = [-0.5, -1.0];
        for _ in 0..40 {
            q = banc.repousser(q, [q[0] + 0.07, q[1] + 0.07]);
            assert!(
                !mcf_geo::polygone::contient(&banc.polys[0], q),
                "dans le banc : {q:?}"
            );
        }
        assert!(q[0] > 1.0, "bloqué au lieu de glisser : {q:?}");
        // Posé dans le banc : on en sort.
        assert_eq!(banc.repousser([0.0, 0.0], [0.0, 0.1]), [0.0, 0.1]);
    }

    #[test]
    fn on_contourne_un_coin_en_longeant_le_mur() {
        let c = carte(0.0);
        // Le long du mur nord (z = -5), à 40 cm, en visant un peu vers le mur : on glisse et on dépasse le coin.
        let d: P2 = [1.0, 0.08];
        let l = d[0].hypot(d[1]);
        let p = marche(&c, [-8.0, -5.4], [d[0] / l, d[1] / l], 0.06, 300);
        assert!(p[0] > 6.0, "bloqué au coin : {p:?}");
        // Jamais dans le mur.
        assert!(p[1] < -5.0 + 1e-6 || p[0] > 5.0 + RAYON - 1e-6, "{p:?}");
    }

    #[test]
    fn on_glisse_le_long_d_un_mur_en_biais() {
        let c = carte(30.0);
        // Droit sur le centre du bloc tourné : on s'arrête contre le mur, à son rayon, sans le traverser.
        let p = marche(&c, [-12.0, 0.0], [1.0, 0.0], 0.06, 300);
        let poly = &c.batiments.values().next().expect("bloc").empreinte;
        assert!(!mcf_geo::polygone::contient(poly, p), "dans le mur : {p:?}");
        let dmin = (0..4)
            .map(|k| mcf_geo::distance_segment(p, poly[k], poly[(k + 1) % 4]))
            .fold(f64::MAX, f64::min);
        assert!(dmin > RAYON - 0.02, "trop près du mur : {dmin}");
        // Le mur est en biais : on n'est pas resté planté, on a glissé de côté.
        assert!(p[1].abs() > 1.0, "pas de glissade : {p:?}");
    }

    #[test]
    fn on_sort_d_un_bloc_dans_lequel_on_est_pose() {
        let c = carte(0.0);
        let p = marche(&c, [0.0, 0.0], [1.0, 0.0], 0.06, 200);
        assert!(p[0] > 6.0, "{p:?}");
    }

    #[test]
    fn coupe_d_un_triangle_vertical() {
        let tri = [
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(2.0, 0.0, 0.0),
            Vec3::new(0.0, 2.0, 0.0),
        ];
        let s = coupe_triangle(tri, 1.0).expect("coupé");
        let xs = [s[0][0].min(s[1][0]), s[0][0].max(s[1][0])];
        assert!((xs[0] - 0.0).abs() < 1e-6 && (xs[1] - 1.0).abs() < 1e-6, "{s:?}");
        assert!(coupe_triangle(tri, 3.0).is_none());
    }
}

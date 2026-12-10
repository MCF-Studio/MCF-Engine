//! Promenade : un personnage du jeu marche sur la carte, pour juger l'échelle (rues, bâtiments, distances) au niveau
//! du sol. P (ou le bouton « 🚶 Se promener ») le pose au point sous la souris, sinon là où regarde la caméra 3D
//! (clic droit → « Se promener ici » : point exact, voir `depart`) ; ZQSD / WASD (touches physiques)
//! le font marcher par rapport à la caméra, Maj pour courir ; la caméra le suit (clic droit : tourner autour,
//! molette : distance). P ou Échap pour revenir à l'édition.
//!
//! Modèle : `assets/personnages/perso_civil_h.glb`, personnage civil v1 (fiche `mcf/docs/personnage.md`), copié du
//! jeu (non versionné : asset du jeu, généré par `MCF-Remember-this-life/tools/blender/gen_perso_mpfb_v1.py`).
//! En mètres réels (1,83 m), pieds à l'origine, squelette Mixamo, clips sur place.
//!
//! Collisions : les murs d'un bâtiment modélisé sont la **coupe horizontale de ses maillages de collision** `-col`
//! (ceux que Godot importe comme collisions dans le jeu) à [`HAUTEUR_COUPE_M`] au-dessus de son sol. Une porte (ou un
//! volet roulant, une porte coulissante) fermée bloque comme un mur ; E l'ouvre ou la ferme (la plus proche, à moins
//! de [`PORTEE_PORTE_M`]), avec le mouvement décrit dans les `extras` de son nœud ; ouverte, elle laisse passer.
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

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use bevy::{
    camera::visibility::RenderLayers,
    gltf::{GltfMesh, GltfNode},
    mesh::VertexAttributeValues,
    prelude::*,
    world_serialization::WorldInstanceReady,
};
use mcf_carte::Id;
use mcf_geo::P2;

use super::{COUCHE_3D, Disposition, Edition, Projet, ZoneVues, camera::Orbite, outils::GizmosPlan};

/// Chemin du modèle, relatif au dossier `assets` de l'éditeur.
const MODELE: &str = "personnages/perso_civil_h.glb";
/// Échelle du modèle : il est déjà en mètres.
const ECHELLE: f32 = 1.0;
/// Plante des pieds sous l'origine du modèle (unités du modèle) : le générateur pose les semelles à 0.
const SEMELLE: f32 = 0.0;
/// Vitesses (m/s) des clips, mesurées sur le pied d'appui par le générateur (`report.json`, `vitesses_m_s`) :
/// à ces vitesses les pieds ne glissent pas. La course Mixamo est un sprint.
const MARCHE: f32 = 1.79;
const COURSE: f32 = 6.18;
/// Clips du modèle : attente, marche, course.
const CLIPS: [&str; 3] = ["idle", "walk", "running"];
/// Hauteur des yeux de la caméra au-dessus des pieds (m).
const REGARD: f32 = 1.4;

pub struct PromenadePlugin;

impl Plugin for PromenadePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Promenade>().add_systems(
            Update,
            (
                basculer,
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
    /// Portes ouvertes : (bâtiment, nom du nœud de la porte).
    portes_ouvertes: std::collections::HashSet<(Id, String)>,
    /// Modèles de décor chargés pour en mesurer l'emprise.
    gltf_decor: HashMap<String, Handle<Gltf>>,
    /// Emprise de chaque modèle de décor (repère du modèle, coins min / max en `(x, z)`) ; `None` : rien à hauteur
    /// du corps, ou modèle illisible.
    emprises_decor: HashMap<String, Option<[P2; 2]>>,
    /// Décor proche en obstacles, refait quand le décor ou les emprises connues changent.
    obstacles_decor: Option<ObstaclesDecor>,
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

/// Coupe d'un modèle de bâtiment (repère du modèle).
#[derive(Default)]
struct Coupe {
    /// Murs fixes.
    murs: Vec<[P2; 2]>,
    /// Portes : nom du nœud de la porte (celui qui bouge), segments quand elle est fermée.
    portes: Vec<(String, Vec<[P2; 2]>)>,
    /// Hauteur de la dalle du rez-de-chaussée au-dessus de l'origine du modèle (m).
    plancher: f32,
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
        ouvertes: &std::collections::HashSet<(Id, String)>,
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
                let fermees = coupe
                    .portes
                    .iter()
                    .filter(|(nom, _)| !ouvertes.contains(&(id, nom.clone())))
                    .flat_map(|(_, segs)| segs);
                Some(
                    coupe
                        .murs
                        .iter()
                        .chain(fermees)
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
    /// repoussé hors des murs qu'il touche (il glisse le long, contourne les coins). Un bloc dans lequel on se trouve
    /// au départ est ignoré (on peut en sortir).
    fn deplacer(
        &mut self,
        depart: P2,
        voulu: P2,
        carte: &mcf_carte::Carte,
        catalogue: &super::modeles::Catalogue,
        murs: &MursFiches,
        ouvertes: &std::collections::HashSet<(Id, String)>,
    ) -> P2 {
        let total = [voulu[0] - depart[0], voulu[1] - depart[1]];
        let pas = (total[0].hypot(total[1]) / PAS_MAX_M).ceil().max(1.0) as usize;
        let marge = RAYON + PAS_MAX_M + 0.05;
        let b = [
            [depart[0].min(voulu[0]) - marge, depart[1].min(voulu[1]) - marge],
            [depart[0].max(voulu[0]) + marge, depart[1].max(voulu[1]) + marge],
        ];
        let proches = self.index.proches(&b);
        let mut actifs = Vec::with_capacity(proches.len());
        for &i in &proches {
            let (modele, _) = *self.murs(i, carte, catalogue, murs, ouvertes);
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
                for &i in &actifs {
                    let (_, segs) = self.murs(i, carte, catalogue, murs, ouvertes);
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
                let t = super::modeles::placement(fiche, bat, terrain.hauteur(bat.centre()))?;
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

    /// Porte la plus proche de `p` à moins de [`PORTEE_PORTE_M`] : (index du bâtiment, id, nom du nœud).
    fn porte_proche(
        &self,
        p: P2,
        carte: &mut mcf_carte::Carte,
        catalogue: &super::modeles::Catalogue,
        murs: &MursFiches,
    ) -> Option<(u32, Id, String)> {
        let mut meilleure: Option<(f64, u32, Id, String)> = None;
        for (i, id, t, coupe) in self.modeles_proches(p, PORTEE_PORTE_M + 4.0, carte, catalogue, murs) {
            for (nom, segs) in &coupe.portes {
                for [a, b] in segs {
                    let monde = |q: P2| {
                        let v = t.transform_point(Vec3::new(q[0] as f32, 0.0, q[1] as f32));
                        [f64::from(v.x), f64::from(v.z)]
                    };
                    let d = mcf_geo::distance(p, point_proche(p, monde(*a), monde(*b)));
                    if d < PORTEE_PORTE_M && meilleure.as_ref().is_none_or(|m| d < m.0) {
                        meilleure = Some((d, i, id, nom.clone()));
                    }
                }
            }
        }
        meilleure.map(|(_, i, id, nom)| (i, id, nom))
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

/// Pièce qui s'ouvre en jeu (porte, volet roulant) : un mur seulement quand elle est fermée.
fn ouvrant(nom: &str) -> bool {
    let n = nom.to_ascii_lowercase();
    ["door", "shutter", "porte", "volet"]
        .iter()
        .any(|m| n.contains(m))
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
/// murs fixes, portes à part (rangées sous le nom de leur nœud, sans `-col`), et dalle du rez-de-chaussée. `None`
/// si un maillage n'est pas (encore) disponible ; coupe vide si le modèle n'a pas de collision utilisable.
fn couper(
    gltf: &Gltf,
    noeuds: &Assets<GltfNode>,
    gmeshes: &Assets<GltfMesh>,
    meshes: &Assets<Mesh>,
    hauteur: f32,
) -> Option<Coupe> {
    let mut enfants = std::collections::HashSet::new();
    for h in &gltf.nodes {
        enfants.extend(noeuds.get(h)?.children.iter().map(|c| c.id()));
    }
    // (nœud, transformation du parent, nom du parent s'il est une porte animable : extras de mouvement lisibles).
    let mut pile: Vec<(Handle<GltfNode>, bevy::math::Affine3A, Option<String>)> = gltf
        .nodes
        .iter()
        .filter(|h| !enfants.contains(&h.id()))
        .map(|h| (h.clone(), bevy::math::Affine3A::IDENTITY, None))
        .collect();
    let mut coupe = Coupe::default();
    // Aire des faces horizontales tournées vers le haut, par tranche de 5 cm : la plus grande est la dalle.
    let mut aires: HashMap<i32, f32> = HashMap::new();
    while let Some((h, parent, porte_parente)) = pile.pop() {
        let n = noeuds.get(&h)?;
        let m = parent * n.transform.compute_affine();
        // Règle B (Boss, 2026-12-10, même règle que `mcf_monde::glb`) : ouvrant = sous une porte animable (quel que
        // soit le nom) OU nom de porte. Un ouvrant sans porte animable au-dessus (pas d'extras de mouvement :
        // immeubles du catalogue au 2026-12-10) reste traversable, comme avant : une collision qu'aucun geste visible
        // ne peut ouvrir enfermerait le personnage dehors.
        let ouvrant_mort = ouvrant(&n.name) && porte_parente.is_none();
        if n.name.contains("-col")
            && !ouvrant_mort
            && let Some(gm) = &n.mesh
        {
            let porte = porte_parente.is_some().then(|| {
                coupe
                    .portes
                    .push((porte_parente.clone().unwrap_or_default(), Vec::new()));
                coupe.portes.len() - 1
            });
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
                        match porte {
                            Some(k) => coupe.portes[k].1.push(s),
                            None => coupe.murs.push(s),
                        }
                    }
                    let normale = (*b - *a).cross(*c - *a);
                    let y = (a.y + b.y + c.y) / 3.0;
                    // Normales parfois retournées (matériaux double face) : on garde les faces horizontales.
                    if porte.is_none()
                        && normale.y.abs() > 0.95 * normale.length()
                        && (PLAGE_PLANCHER_M.0..=PLAGE_PLANCHER_M.1).contains(&y)
                    {
                        *aires.entry((y / 0.05).round() as i32).or_default() += normale.length() * 0.5;
                    }
                }
            }
        }
        // La porte se transmet à toute la descendance ; une porte animable plus bas la remplace.
        let animable = n
            .extras
            .as_ref()
            .and_then(|x| mouvement(&x.value))
            .is_some()
            .then(|| n.name.clone())
            .or(porte_parente);
        pile.extend(n.children.iter().map(|c| (c.clone(), m, animable.clone())));
    }
    coupe.portes.retain(|(_, s)| !s.is_empty());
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
    for f in &catalogue.fiches {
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
        if let Some(coupe) = couper(g, &noeuds, &gmeshes, &meshes, HAUTEUR_COUPE_M) {
            debug!(
                "promenade : {} segment(s) de mur, {} porte(s), dalle à {} m pour {}",
                coupe.murs.len(),
                coupe.portes.len(),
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

/// Mouvement d'une porte, lu dans les `extras` de son nœud (repère du nœud).
#[derive(Clone, Copy, Debug, PartialEq)]
enum Mouvement {
    /// Rotation autour de la charnière (origine du nœud), angle en radians.
    Charniere { axe: Vec3, angle: f32 },
    /// Porte coulissante : déplacement complet (m).
    Glisse { deplacement: Vec3 },
    /// Volet roulant : échelle finale le long de l'axe.
    Rideau { axe: Vec3, echelle: f32 },
}

/// Porte animée : pose fermée, mouvement, ouverture actuelle et voulue (0 fermée, 1 ouverte).
#[derive(Component)]
struct EtatPorte {
    fermee: Transform,
    mouvement: Mouvement,
    ouverture: f32,
    voulue: f32,
}

/// Axe de Blender (`"X"`, `"Y"`, `"Z"`, Z en haut) dans le repère glTF (Y en haut, Y de Blender = −Z).
fn axe_blender(a: &str) -> Option<Vec3> {
    match a {
        "X" => Some(Vec3::X),
        "Y" => Some(Vec3::NEG_Z),
        "Z" => Some(Vec3::Y),
        _ => None,
    }
}

/// Valeur brute du champ `cle` d'un objet JSON plat (`extras` d'un nœud glTF) : texte sans guillemets ou nombre.
/// Lecture bornée, sans interpréter le reste (donnée d'un modèle, non fiable).
fn champ<'a>(json: &'a str, cle: &str) -> Option<&'a str> {
    if json.len() > 4096 {
        return None;
    }
    let motif = format!("\"{cle}\"");
    let reste = json[json.find(&motif)? + motif.len()..].trim_start();
    let reste = reste.strip_prefix(':')?.trim_start();
    if let Some(texte) = reste.strip_prefix('"') {
        return Some(&texte[..texte.find('"')?]);
    }
    let fin = reste
        .find(|c: char| !(c.is_ascii_digit() || matches!(c, '-' | '+' | '.' | 'e' | 'E')))
        .unwrap_or(reste.len());
    Some(&reste[..fin])
}

/// Vecteur `[x, y, z]` du champ `cle` (axe de Blender, Z en haut), normalisé et passé dans le repère glTF.
/// `None` si absent, mal formé, non fini ou nul. Lecture bornée (donnée d'un modèle, non fiable).
fn vecteur_blender(json: &str, cle: &str) -> Option<Vec3> {
    if json.len() > 4096 {
        return None;
    }
    let motif = format!("\"{cle}\"");
    let reste = json[json.find(&motif)? + motif.len()..].trim_start();
    let reste = reste.strip_prefix(':')?.trim_start().strip_prefix('[')?;
    let mut v = [0.0_f32; 3];
    let mut morceaux = reste[..reste.find(']')?].split(',');
    for c in &mut v {
        *c = morceaux
            .next()?
            .trim()
            .parse::<f32>()
            .ok()
            .filter(|x| x.is_finite())?;
    }
    if morceaux.next().is_some() {
        return None;
    }
    // Blender (x, y, z) → glTF (x, z, −y), comme `axe_blender`.
    Vec3::new(v[0], v[2], -v[1]).try_normalize()
}

/// Mouvement d'une porte d'après les `extras` de son nœud. Contrat (`blender-asset-modeling`) : `hinge_axis` +
/// `open_angle_deg`, `move_axis` + `travel_m`, `open_mode: roll` + `roll_axis` + `open_scale`. Alias lu
/// (livraisons du Character Studio) : `type: rotation` + `axe` + `angle_ouvert_deg`, `type: translation` + `axe` +
/// `course_m` ; `axe` = lettre ou vecteur `[x, y, z]`. `None` si rien d'exploitable.
fn mouvement(extras: &str) -> Option<Mouvement> {
    let nombre = |cle: &str| champ(extras, cle)?.parse::<f32>().ok().filter(|v| v.is_finite());
    let axe_alias = || vecteur_blender(extras, "axe").or_else(|| axe_blender(champ(extras, "axe")?));
    match champ(extras, "type") {
        Some("rotation") if champ(extras, "hinge_axis").is_none() => {
            let angle = nombre("angle_ouvert_deg")?.clamp(-180.0, 180.0).to_radians();
            return Some(Mouvement::Charniere {
                axe: axe_alias()?,
                angle,
            });
        }
        Some("translation") if champ(extras, "move_axis").is_none() => {
            let course = nombre("course_m")?.clamp(-20.0, 20.0);
            return Some(Mouvement::Glisse {
                deplacement: axe_alias()? * course,
            });
        }
        _ => {}
    }
    if champ(extras, "open_mode") == Some("roll") {
        let axe = axe_blender(champ(extras, "roll_axis")?)?;
        let echelle = nombre("open_scale")?.clamp(0.01, 1.0);
        return Some(Mouvement::Rideau { axe, echelle });
    }
    if let Some(a) = champ(extras, "hinge_axis") {
        let angle = nombre("open_angle_deg")?.clamp(-180.0, 180.0).to_radians();
        return Some(Mouvement::Charniere {
            axe: axe_blender(a)?,
            angle,
        });
    }
    let axe = axe_blender(champ(extras, "move_axis")?)?;
    let course = nombre("travel_m")?.clamp(-20.0, 20.0);
    Some(Mouvement::Glisse {
        deplacement: axe * course,
    })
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

/// Pendant la promenade : E ouvre ou ferme la porte la plus proche (collision et mouvement du modèle).
#[allow(clippy::too_many_arguments)]
fn ouvrir_portes(
    mut commands: Commands,
    touches: Res<ButtonInput<KeyCode>>,
    zone: Res<ZoneVues>,
    fenetres: Query<&Window>,
    catalogue: Res<super::modeles::Catalogue>,
    instances: Res<super::modeles::Instances>,
    mut promenade: ResMut<Promenade>,
    mut projet: ResMut<Projet>,
    enfants: Query<&Children>,
    noms: Query<&Name>,
    mut noeuds: Query<(
        &Transform,
        Option<&bevy::gltf::GltfExtras>,
        Option<&mut EtatPorte>,
    )>,
) {
    if !promenade.active
        || promenade.support.is_some()
        || zone.clavier_ui
        || !fenetres.iter().any(|f| f.focused)
        || !touches.just_pressed(KeyCode::KeyE)
    {
        return;
    }
    let p = &mut *promenade;
    let Some(o) = p.obstacles.as_ref() else {
        return;
    };
    let Some((i, id, nom)) = o.porte_proche(p.position, &mut projet.carte, &catalogue, &p.murs) else {
        projet.info("Promenade : aucune porte à portée (E).");
        return;
    };
    let cle = (id, nom.clone());
    let ouverte = !p.portes_ouvertes.remove(&cle);
    if ouverte {
        p.portes_ouvertes.insert(cle);
    }
    if let Some(o) = p.obstacles.as_mut() {
        o.segments.remove(&i);
    }
    let Some(entite) = instances
        .0
        .get(&id)
        .and_then(|(racine, _)| descendant(*racine, &nom, &enfants, &noms))
    else {
        return;
    };
    let Ok((t, extras, etat)) = noeuds.get_mut(entite) else {
        return;
    };
    let voulue = if ouverte { 1.0 } else { 0.0 };
    match etat {
        Some(mut e) => e.voulue = voulue,
        None => match extras.and_then(|x| mouvement(&x.value)) {
            Some(mouvement) => {
                commands.entity(entite).insert(EtatPorte {
                    fermee: *t,
                    mouvement,
                    ouverture: 0.0,
                    voulue,
                });
            }
            None => warn!("promenade : porte {nom} sans mouvement lisible dans ses extras"),
        },
    }
}

/// Fait avancer les portes vers leur état voulu (environ 0,7 s pour une ouverture complète).
fn animer_portes(temps: Res<Time>, mut portes: Query<(&mut Transform, &mut EtatPorte)>) {
    for (mut t, mut e) in &mut portes {
        if e.ouverture == e.voulue {
            continue;
        }
        let pas = temps.delta_secs() * 1.5;
        e.ouverture = if e.voulue > e.ouverture {
            (e.ouverture + pas).min(e.voulue)
        } else {
            (e.ouverture - pas).max(e.voulue)
        };
        let k = e.ouverture * e.ouverture * (3.0 - 2.0 * e.ouverture);
        let f = e.fermee;
        *t = match e.mouvement {
            Mouvement::Charniere { axe, angle } => {
                f.with_rotation(f.rotation * Quat::from_axis_angle(axe, angle * k))
            }
            Mouvement::Glisse { deplacement } => {
                f.with_translation(f.translation + f.rotation * (deplacement * k))
            }
            Mouvement::Rideau { axe, echelle } => {
                f.with_scale(f.scale * (Vec3::ONE + axe.abs() * ((echelle - 1.0) * k)))
            }
        };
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
    manettes: Query<&Gamepad>,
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
                "Promenade : modèle introuvable ({}). Copiez perso_civil_h.glb du jeu \
                 (assets/personnages/perso_civil_h/) à cet endroit.",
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

/// Scène du modèle instanciée : couche 3D sur toute la hiérarchie (sinon la caméra 3D ne la voit pas), graphe
/// d'animation branché sur le lecteur, attente en boucle.
fn preparer_animations(
    pret: On<WorldInstanceReady>,
    mut commands: Commands,
    promenade: Res<Promenade>,
    enfants: Query<&Children>,
    mut lecteurs: Query<&mut AnimationPlayer>,
) {
    let racine = pret.event_target();
    let Some((graphe, noeuds)) = &promenade.graphe else {
        return;
    };
    {
        for e in enfants.iter_descendants(racine) {
            commands.entity(e).insert(RenderLayers::layer(COUCHE_3D));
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
    manettes: Query<&Gamepad>,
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
                    &projet.carte,
                    &catalogue,
                    &p.murs,
                    &p.portes_ouvertes,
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
                },
            );
            Ok(())
        })
        .expect("pose");
        c
    }

    /// Marche `n` pas de `pas` m dans la direction `d`, comme `marcher`.
    fn marche(c: &Carte, depart: P2, d: P2, pas: f64, n: usize) -> P2 {
        let cat = super::super::modeles::Catalogue::default();
        let murs = MursFiches::new();
        let mut o = Obstacles::de(c, 0);
        let mut p = depart;
        for _ in 0..n {
            let ouvertes = std::collections::HashSet::new();
            p = o.deplacer(
                p,
                [p[0] + d[0] * pas, p[1] + d[1] * pas],
                c,
                &cat,
                &murs,
                &ouvertes,
            );
        }
        p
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
        assert!(ouvrant("House_A_Door_01-col") && ouvrant("Superette_Shutter_02-col"));
        assert_eq!(
            mouvement(r#"{"hinge_axis": "Z", "open_angle_deg": -95, "animated": true}"#),
            Some(Mouvement::Charniere {
                axe: Vec3::Y,
                angle: (-95.0_f32).to_radians()
            })
        );
        assert_eq!(
            mouvement(r#"{"move_axis":"X","travel_m":4.0}"#),
            Some(Mouvement::Glisse {
                deplacement: Vec3::X * 4.0
            })
        );
        assert_eq!(
            mouvement(r#"{"open_mode": "roll", "roll_axis": "Z", "open_scale": 0.04}"#),
            Some(Mouvement::Rideau {
                axe: Vec3::Y,
                echelle: 0.04
            })
        );
        assert_eq!(mouvement(r#"{"animated": true}"#), None);
        assert_eq!(mouvement(r#"{"hinge_axis": "W", "open_angle_deg": 90}"#), None);
        assert!(!ouvrant("House_A_Shell-col"));
    }

    #[test]
    fn extras_alias_du_studio() {
        // Extras réels d'une maison Panics (Character Studio, 2026-12-10), objet imbriqué compris.
        assert_eq!(
            mouvement(
                r#"{"ouvrant":"Door_1","local":"la porte d'entree","animation":"Door_1_open","type":"rotation","angle_ouvert_deg":-90.0,"axe":[0.0,0.0,1.0],"a3ob_properties_object":{"is_a3_lod":1,"lod":0}}"#
            ),
            Some(Mouvement::Charniere {
                axe: Vec3::Y,
                angle: (-90.0_f32).to_radians()
            })
        );
        assert_eq!(
            mouvement(r#"{"type": "translation", "course_m": 1.105, "axe": [1.0, 0.0, 0.0]}"#),
            Some(Mouvement::Glisse {
                deplacement: Vec3::X * 1.105
            })
        );
        // Axe Y de Blender = −Z du glTF, vecteur normalisé ; lettre acceptée aussi.
        assert_eq!(
            mouvement(r#"{"type":"translation","course_m":2,"axe":[0,3,0]}"#),
            Some(Mouvement::Glisse {
                deplacement: Vec3::NEG_Z * 2.0
            })
        );
        assert_eq!(
            mouvement(r#"{"type":"rotation","angle_ouvert_deg":90,"axe":"Z"}"#),
            Some(Mouvement::Charniere {
                axe: Vec3::Y,
                angle: 90.0_f32.to_radians()
            })
        );
        // Bornes : angle et course bornés comme le contrat.
        assert_eq!(
            mouvement(r#"{"type":"translation","course_m":1e9,"axe":[1,0,0]}"#),
            Some(Mouvement::Glisse {
                deplacement: Vec3::X * 20.0
            })
        );
        // Données piégées : axe nul, mal formé, non fini, trop de composantes, angle absent.
        for faux in [
            r#"{"type":"rotation","angle_ouvert_deg":90,"axe":[0,0,0]}"#,
            r#"{"type":"rotation","angle_ouvert_deg":90,"axe":[0,0]}"#,
            r#"{"type":"rotation","angle_ouvert_deg":90,"axe":[0,0,1,0]}"#,
            r#"{"type":"rotation","angle_ouvert_deg":90,"axe":[0,NaN,1]}"#,
            r#"{"type":"rotation","angle_ouvert_deg":90,"axe":[0,0,1"#,
            r#"{"type":"rotation","axe":[0,0,1]}"#,
            r#"{"type":"rotation","angle_ouvert_deg":"inf","axe":[0,0,1]}"#,
        ] {
            assert_eq!(mouvement(faux), None, "{faux}");
        }
        // Le contrat garde la priorité si les deux formes sont présentes.
        assert_eq!(
            mouvement(
                r#"{"type":"rotation","hinge_axis":"X","open_angle_deg":45,"angle_ouvert_deg":90,"axe":[0,0,1]}"#
            ),
            Some(Mouvement::Charniere {
                axe: Vec3::X,
                angle: 45.0_f32.to_radians()
            })
        );
    }
}

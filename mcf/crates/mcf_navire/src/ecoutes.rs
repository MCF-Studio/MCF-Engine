//! Écoutes et bras générés : un cordage par coin de voile, tendu entre le coin de la toile déformée et un point
//! d'attache (pont, pavois ou bout de la vergue de dessous). Courbe de chaînette approchée par une parabole, bornée
//! (flèche limitée, jamais sous le pont) : molle quand la voile est ferlée, tendue quand elle porte.
//!
//! Le maillage `Cordages` du modèle reste tel quel (gréement dormant : haubans, étais). Il est d'un seul tenant
//! dans les modèles actuels : ses écoutes ne peuvent pas être isolées, elles restent affichées.

use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::NoFrustumCulling;
use bevy::light::NotShadowCaster;
use bevy::math::ops;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::platform::time::Instant;
use bevy::prelude::*;

use crate::carene::Carene;
use crate::toile::{EtatToile, SommetToile, ToileVoile};
use crate::voile::{TypeVoile, Voile};

/// Segments d'un cordage le long de sa longueur.
pub const SEGMENTS: usize = 16;
/// Côtés du tube d'un cordage.
pub const COTES: usize = 6;
/// Rayon d'une écoute (m).
const RAYON_ECOUTE: f32 = 0.022;
/// Rayon d'un bras (m).
const RAYON_BRAS: f32 = 0.018;

/// Rôle d'un cordage.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GenreCordage {
    /// Écoute : du point d'écoute (coin bas) vers le pont ou la vergue de dessous.
    Ecoute,
    /// Bras : du bout de la vergue (coin haut d'une voile carrée) vers le pavois arrière.
    Bras,
}

/// Point d'attache d'un cordage (repère du navire).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Attache {
    /// Point fixe du pont : bâbord (−Z) et tribord (+Z). Un foc borde son écoute du côté où le vent pousse son point
    /// d'écoute ; ailleurs les deux sont égaux.
    Fixe([Vec3; 2]),
    /// Sommet d'une autre voile (bout de la vergue de dessous) : il suit sa vergue.
    Sommet {
        /// Maillage de voile.
        voile: Entity,
        /// Indice du sommet dans ce maillage.
        sommet: u32,
    },
}

/// Un cordage généré (entité enfant du navire, sommets dans le repère du navire).
#[derive(Component, Debug, Clone)]
pub struct Cordage {
    /// Rôle.
    pub genre: GenreCordage,
    /// Navire.
    pub navire: Entity,
    /// Maillage de voile qui porte le coin.
    pub voile: Entity,
    /// Indice du sommet du coin dans ce maillage.
    pub sommet: u32,
    /// Point d'attache.
    pub attache: Attache,
    /// Hauteur sous laquelle le cordage ne descend pas (pont, repère du navire).
    pub sol: f32,
    maillage: Handle<Mesh>,
    points: [Vec3; SEGMENTS + 1],
    positions: Vec<Vec3>,
    normales: Vec<Vec3>,
    /// Dernière forme écrite (coin, attache, mou, écart) : rien n'est réécrit tant qu'elle ne change pas.
    derniere: [f32; 8],
}

impl Cordage {
    /// Cordage dont le maillage est `maillage` (fait par [`maillage_tube`]).
    pub fn nouveau(
        genre: GenreCordage,
        navire: Entity,
        voile: Entity,
        sommet: u32,
        attache: Attache,
        sol: f32,
        maillage: Handle<Mesh>,
    ) -> Self {
        let n = (SEGMENTS + 1) * COTES;
        Self {
            genre,
            navire,
            voile,
            sommet,
            attache,
            sol,
            maillage,
            points: [Vec3::ZERO; SEGMENTS + 1],
            positions: vec![Vec3::ZERO; n],
            normales: vec![Vec3::Y; n],
            derniere: [f32::NAN; 8],
        }
    }
}

/// Coût CPU des cordages générés (moyenne glissante) : courbes, tubes et écriture des maillages.
#[derive(Resource, Debug, Clone, Copy, Default, PartialEq)]
pub struct CoutCordages {
    /// Tous cordages (µs par image).
    pub total_us: f32,
    /// Cordages tendus à la dernière image.
    pub cordages: u32,
    /// Cordages réécrits à la dernière image (un cordage immobile ne coûte que la lecture de ses deux bouts).
    pub reecrits: u32,
}

fn lisse(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Coins d'une voile qui portent un cordage : indice du sommet (dans `sommets`) et rôle. Voile carrée : deux
/// écoutes (coins bas) et deux bras (bouts de la vergue) ; voile longitudinale : une écoute (point d'écoute). Un
/// coin absent du maillage (aucun sommet assez près) n'a pas de cordage.
pub fn coins(type_voile: TypeVoile, sommets: &[SommetToile]) -> Vec<(usize, GenreCordage, f32)> {
    let cibles: &[(f32, f32, GenreCordage)] = match type_voile {
        TypeVoile::Carree => &[
            (0.0, 1.0, GenreCordage::Ecoute),
            (1.0, 1.0, GenreCordage::Ecoute),
            (0.0, 0.0, GenreCordage::Bras),
            (1.0, 0.0, GenreCordage::Bras),
        ],
        TypeVoile::Longitudinale => &[(1.0, 0.0, GenreCordage::Ecoute)],
    };
    cibles
        .iter()
        .filter_map(|(u, v, genre)| {
            let (i, d) = sommets
                .iter()
                .enumerate()
                .map(|(i, s)| (i, (s.u - u).abs() + (s.v - v).abs()))
                .min_by(|a, b| a.1.total_cmp(&b.1))?;
            (d < 0.08).then_some((i, *genre, *u))
        })
        .collect()
}

/// Cordage à créer, d'après [`attaches`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NouveauCordage {
    /// Rôle.
    pub genre: GenreCordage,
    /// Maillage de voile qui porte le coin.
    pub voile: Entity,
    /// Sommet du coin dans ce maillage.
    pub sommet: u32,
    /// Point d'attache.
    pub attache: Attache,
    /// Pont sous le cordage.
    pub sol: f32,
}

/// Points d'attache des coins (`coins` : voile, maillage, sommet, rôle, position au repos dans le repère du navire),
/// calculés une fois à la construction, repère du navire (avant +X) :
/// - écoute d'une voile carrée : bout de la vergue de dessous du même mât s'il y en a une (le hunier borde sur la
///   vergue basse), sinon le pavois, un peu en arrière du coin ;
/// - bras : le pavois, nettement en arrière (il tire la vergue vers l'arrière) ;
/// - écoute d'une voile longitudinale qui pivote : le pont sous le point d'écoute, dans l'axe ;
/// - écoute d'un foc : le pont en arrière du point d'écoute, des deux bords.
///
/// `pont` : triangles du pont (hauteur sous un point) ; `coque` : sommets de la coque (largeur au pavois).
pub fn attaches(
    coins: &[(usize, Entity, u32, GenreCordage, Vec3)],
    voiles: &[Voile],
    pivote: &[bool],
    carene: &Carene,
    pont: &[[Vec3; 3]],
    coque: &[Vec3],
) -> Vec<NouveauCordage> {
    let defaut = carene.min.y + 0.75 * (carene.max.y - carene.min.y);
    let sous = |x: f32, z: f32| {
        pont.iter()
            .filter_map(|t| crate::pont::hauteur(t, Vec2::new(x, z)))
            .max_by(f32::total_cmp)
    };
    let pont_a = |x: f32, z: f32| sous(x, z).or_else(|| sous(x, 0.0)).unwrap_or(defaut);
    let demi_largeur = carene.max.z.abs().max(carene.min.z.abs()).max(0.5);
    let bord = |x: f32| {
        let y0 = pont_a(x, 0.0);
        let b = coque
            .iter()
            .filter(|s| (s.x - x).abs() < 0.75 && s.y > y0 - 0.5 && s.y < y0 + 1.5)
            .map(|s| s.z.abs())
            .fold(0.0f32, f32::max);
        if b > 0.3 { b } else { 0.8 * demi_largeur }
    };
    let (x_min, x_max) = (carene.min.x + 0.6, (carene.max.x - 0.6).max(carene.min.x + 0.7));
    let mut sortie = Vec::new();
    for &(index, voile, sommet, genre, c) in coins {
        let Some(v) = voiles.get(index) else { continue };
        if !c.is_finite() {
            continue;
        }
        let y0 = pont_a(c.x, 0.0);
        let h = (c.y - y0).max(0.5);
        let cote = if c.z < 0.0 { -1.0 } else { 1.0 };
        let fixe = |x: f32, z: f32, dessus: f32| {
            let x = x.clamp(x_min, x_max);
            let z = z.clamp(-0.95 * demi_largeur, 0.95 * demi_largeur);
            Vec3::new(x, pont_a(x, z) + dessus, z)
        };
        let (attache, sol) = match (v.type_voile, genre) {
            (TypeVoile::Carree, GenreCordage::Ecoute) => {
                // Vergue de dessous : bout de vergue (coin haut) d'une voile carrée plus basse du même mât, du
                // même bord, la plus proche.
                let dessous = coins
                    .iter()
                    .filter(|k| {
                        k.3 == GenreCordage::Bras
                            && k.0 != index
                            && voiles.get(k.0).is_some_and(|w| {
                                w.type_voile == TypeVoile::Carree && (w.pivot.x - v.pivot.x).abs() < 1.0
                            })
                            && k.4.y < c.y - 0.5
                            && k.4.z * cote > 0.0
                    })
                    .max_by(|a, b| a.4.y.total_cmp(&b.4.y));
                match dessous {
                    Some(k) => (
                        Attache::Sommet {
                            voile: k.1,
                            sommet: k.2,
                        },
                        k.4.y.min(c.y) - 0.5,
                    ),
                    None => {
                        let x = c.x - 0.25 * h;
                        let b = fixe(x, cote * 0.9 * bord(x.clamp(x_min, x_max)), 0.25);
                        (Attache::Fixe([b, b]), b.y - 0.22)
                    }
                }
            }
            (TypeVoile::Carree, GenreCordage::Bras) => {
                let x = c.x - 0.7 * h;
                let b = fixe(x, cote * 0.95 * bord(x.clamp(x_min, x_max)), 0.9);
                (Attache::Fixe([b, b]), b.y - 0.87)
            }
            (TypeVoile::Longitudinale, _) => {
                if pivote.get(index).copied().unwrap_or(false) {
                    let b = fixe(c.x, 0.0, 0.3);
                    (Attache::Fixe([b, b]), b.y - 0.27)
                } else {
                    let x = c.x - 1.2;
                    let z = 0.7 * bord(x.clamp(x_min, x_max));
                    let (babord, tribord) = (fixe(x, -z, 0.3), fixe(x, z, 0.3));
                    (Attache::Fixe([babord, tribord]), babord.y.min(tribord.y) - 0.27)
                }
            }
        };
        sortie.push(NouveauCordage {
            genre,
            voile,
            sommet,
            attache,
            sol: sol + 0.03,
        });
    }
    sortie
}

/// Points d'une courbe de cordage de `a` à `b` : chaînette approchée par une parabole de flèche
/// `d·√(3·mou/8)` (longueur `d·(1 + mou)`), réduite quand le cordage est près de la verticale, bornée à 0,4 d et 3 m,
/// jamais sous `sol`. `lateral` : écart horizontal en travers au milieu (cordage qui fouette), en m.
pub fn courbe(a: Vec3, b: Vec3, mou: f32, sol: f32, lateral: f32, sortie: &mut [Vec3]) {
    let n = sortie.len();
    if n < 2 {
        return;
    }
    let corde = b - a;
    let d = corde.length();
    let mou = if mou.is_finite() { mou.clamp(0.0, 0.5) } else { 0.0 };
    let horizontal = if d > 1e-4 { corde.xz().length() / d } else { 0.0 };
    let fleche = (d * (3.0 * mou / 8.0).sqrt() * (0.25 + 0.75 * horizontal))
        .min(0.4 * d)
        .min(3.0);
    let travers = Vec3::new(-corde.z, 0.0, corde.x).normalize_or_zero();
    let lateral = if lateral.is_finite() {
        lateral.clamp(-0.5, 0.5)
    } else {
        0.0
    };
    for (k, p) in sortie.iter_mut().enumerate() {
        let t = k as f32 / (n - 1) as f32;
        let bosse = 4.0 * t * (1.0 - t);
        let mut q = a + corde * t - Vec3::Y * (fleche * bosse) + travers * (lateral * bosse);
        if k > 0 && k < n - 1 {
            q.y = q.y.max(sol);
        }
        *p = if q.is_finite() { q } else { a };
    }
}

/// Tube de rayon `rayon` autour des `points` : `COTES` sommets par point, normales radiales.
pub fn tube(points: &[Vec3], rayon: f32, positions: &mut [Vec3], normales: &mut [Vec3]) {
    let n = points.len();
    if n < 2 || positions.len() < n * COTES || normales.len() < n * COTES {
        return;
    }
    for (k, p) in points.iter().enumerate() {
        let avant = points[k.saturating_sub(1)];
        let apres = points[(k + 1).min(n - 1)];
        let t = (apres - avant).normalize_or(Vec3::Y);
        let a = if t.y.abs() < 0.9 { Vec3::Y } else { Vec3::X };
        let n1 = t.cross(a).normalize_or(Vec3::Z);
        let n2 = t.cross(n1);
        for c in 0..COTES {
            let (s, co) = ops::sin_cos(c as f32 * core::f32::consts::TAU / COTES as f32);
            let r = n1 * co + n2 * s;
            positions[k * COTES + c] = *p + r * rayon;
            normales[k * COTES + c] = r;
        }
    }
}

/// Maillage d'un tube de `SEGMENTS` segments et `COTES` côtés (sommets réécrits à chaque image).
pub fn maillage_tube() -> Mesh {
    let n = (SEGMENTS + 1) * COTES;
    let mut indices: Vec<u16> = Vec::with_capacity(SEGMENTS * COTES * 6);
    for k in 0..SEGMENTS {
        for c in 0..COTES {
            let a = (k * COTES + c) as u16;
            let b = (k * COTES + (c + 1) % COTES) as u16;
            let a2 = a + COTES as u16;
            let b2 = b + COTES as u16;
            indices.extend_from_slice(&[a, a2, b, b, a2, b2]);
        }
    }
    let mut uv = Vec::with_capacity(n);
    for k in 0..=SEGMENTS {
        for c in 0..COTES {
            uv.push([c as f32 / COTES as f32, k as f32 / SEGMENTS as f32]);
        }
    }
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, vec![[0.0f32; 3]; n])
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0f32, 1.0, 0.0]; n])
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uv)
        .with_inserted_indices(Indices::U16(indices))
}

/// Mou d'un cordage (part de sa longueur au-delà de la corde) : une écoute est molle quand la voile est ferlée ou
/// ne porte pas, tendue quand elle porte ; un bras reste presque tendu (il tient la vergue).
pub fn mou(genre: GenreCordage, etat: &EtatToile) -> f32 {
    let etablie = lisse(0.6, 1.0, etat.deploiement);
    match genre {
        GenreCordage::Ecoute => {
            let tendue = etablie * (0.35 + 0.65 * etat.plein.clamp(0.0, 1.0));
            0.004 + 0.1 * (1.0 - tendue) + 0.02 * etat.faseyement.clamp(0.0, 1.0)
        }
        GenreCordage::Bras => 0.006 + 0.03 * (1.0 - etablie),
    }
}

/// Coin d'une voile dans le repère du navire, d'après sa toile déformée et sa position courante.
fn coin(
    voile: Entity,
    sommet: u32,
    toiles: &Query<(&ToileVoile, &EtatToile, &GlobalTransform)>,
    vers_navire: &bevy::math::Affine3A,
) -> Option<Vec3> {
    let (toile, _, gt) = toiles.get(voile).ok()?;
    let p = toile.position(sommet as usize)?;
    Some(vers_navire.transform_point3(gt.affine().transform_point3(p)))
}

/// Tend les cordages sur les coins des toiles déformées (après la propagation des transformations : les vergues
/// ont tourné, les toiles sont écrites).
pub(crate) fn tendre_cordages(
    mut cordages: Query<&mut Cordage>,
    toiles: Query<(&ToileVoile, &EtatToile, &GlobalTransform)>,
    navires: Query<&GlobalTransform, Without<ToileVoile>>,
    mut maillages: ResMut<Assets<Mesh>>,
    mut cout: ResMut<CoutCordages>,
) {
    let debut = Instant::now();
    let (mut tendus, mut reecrits) = (0u32, 0u32);
    for mut c in &mut cordages {
        let Ok(gt_navire) = navires.get(c.navire) else {
            continue;
        };
        let Ok((_, etat, _)) = toiles.get(c.voile) else {
            continue;
        };
        let vers_navire = gt_navire.affine().inverse();
        let Some(a) = coin(c.voile, c.sommet, &toiles, &vers_navire) else {
            continue;
        };
        let b = match c.attache {
            // Foc : le bord où le vent pousse le point d'écoute (pas de saut quand il passe d'un bord à l'autre).
            Attache::Fixe([babord, tribord]) => babord.lerp(tribord, lisse(-0.3, 0.3, a.z)),
            Attache::Sommet { voile, sommet } => match coin(voile, sommet, &toiles, &vers_navire) {
                Some(b) => b,
                None => continue,
            },
        };
        let mou = mou(c.genre, etat);
        // Une écoute qui fasèye fouette en travers.
        let lateral = match c.genre {
            GenreCordage::Ecoute => {
                0.04 * a.distance(b).min(10.0) * etat.faseyement.clamp(0.0, 1.0) * ops::sin(etat.phases[1])
            }
            GenreCordage::Bras => 0.0,
        };
        let rayon = match c.genre {
            GenreCordage::Ecoute => RAYON_ECOUTE,
            GenreCordage::Bras => RAYON_BRAS,
        };
        tendus += 1;
        let forme = [a.x, a.y, a.z, b.x, b.y, b.z, mou, lateral];
        if forme.iter().zip(&c.derniere).all(|(x, y)| (x - y).abs() < 1e-4) {
            continue;
        }
        let c = &mut *c;
        c.derniere = forme;
        courbe(a, b, mou, c.sol, lateral, &mut c.points);
        tube(&c.points, rayon, &mut c.positions, &mut c.normales);
        let Some(mut mesh) = maillages.get_mut(&c.maillage) else {
            continue;
        };
        if let Ok(bevy::mesh::VertexAttributeValues::Float32x3(p)) =
            mesh.try_attribute_mut(Mesh::ATTRIBUTE_POSITION)
            && p.len() == c.positions.len()
        {
            for (d, s) in p.iter_mut().zip(&c.positions) {
                *d = s.to_array();
            }
        }
        if let Ok(bevy::mesh::VertexAttributeValues::Float32x3(n)) =
            mesh.try_attribute_mut(Mesh::ATTRIBUTE_NORMAL)
            && n.len() == c.normales.len()
        {
            for (d, s) in n.iter_mut().zip(&c.normales) {
                *d = s.to_array();
            }
        }
        reecrits += 1;
    }
    let total = debut.elapsed().as_secs_f32() * 1e6;
    if tendus > 0 {
        let k = if cout.cordages == 0 { 1.0 } else { 0.05 };
        cout.total_us += (total - cout.total_us) * k;
    }
    cout.cordages = tendus;
    cout.reecrits = reecrits;
}

/// Composants d'une entité de cordage (hors [`Cordage`]) : maillage, matériau, pas d'ombre (2 cm), jamais écarté
/// par le champ de vue (sa boîte bouge avec la toile).
pub(crate) fn rendu_cordage(maillage: Handle<Mesh>) -> impl Bundle {
    (
        Mesh3d(maillage),
        Transform::IDENTITY,
        NotShadowCaster,
        NoFrustumCulling,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tendue_presque_droite_molle_elle_pend() {
        let (a, b) = (Vec3::new(0.0, 10.0, 3.0), Vec3::new(-6.0, 2.0, 3.5));
        let mut tendue = [Vec3::ZERO; SEGMENTS + 1];
        let mut molle = [Vec3::ZERO; SEGMENTS + 1];
        courbe(a, b, 0.004, 1.5, 0.0, &mut tendue);
        courbe(a, b, 0.104, 1.5, 0.0, &mut molle);
        assert_eq!((tendue[0], tendue[SEGMENTS]), (a, b));
        assert_eq!((molle[0], molle[SEGMENTS]), (a, b));
        let milieu = (a + b) * 0.5;
        let f_tendue = milieu.y - tendue[SEGMENTS / 2].y;
        let f_molle = milieu.y - molle[SEGMENTS / 2].y;
        assert!(f_tendue > 0.0 && f_tendue < 0.4, "{f_tendue}");
        assert!(
            f_molle > 3.0 * f_tendue && f_molle <= 0.4 * a.distance(b) + 1e-4,
            "{f_molle}"
        );
    }

    #[test]
    fn jamais_sous_le_pont_ni_de_valeur_folle() {
        let (a, b) = (Vec3::new(0.0, 2.2, 0.0), Vec3::new(8.0, 2.0, 0.0));
        let mut p = [Vec3::ZERO; SEGMENTS + 1];
        courbe(a, b, 0.5, 1.9, 0.0, &mut p);
        assert!(p.iter().all(|q| q.y >= 1.9 - 1e-5), "{p:?}");
        courbe(a, Vec3::NAN, f32::NAN, 1.9, f32::INFINITY, &mut p);
        assert!(p.iter().all(|q| q.is_finite()));
    }

    #[test]
    fn tube_autour_de_la_courbe() {
        let mut p = [Vec3::ZERO; SEGMENTS + 1];
        courbe(Vec3::ZERO, Vec3::new(4.0, -3.0, 1.0), 0.05, -10.0, 0.0, &mut p);
        let mut positions = vec![Vec3::ZERO; (SEGMENTS + 1) * COTES];
        let mut normales = vec![Vec3::ZERO; (SEGMENTS + 1) * COTES];
        tube(&p, 0.02, &mut positions, &mut normales);
        for (k, centre) in p.iter().enumerate() {
            for c in 0..COTES {
                let i = k * COTES + c;
                assert!((positions[i].distance(*centre) - 0.02).abs() < 1e-5);
                assert!((normales[i].length() - 1.0).abs() < 1e-4);
            }
        }
        let m = maillage_tube();
        assert_eq!(m.count_vertices(), (SEGMENTS + 1) * COTES);
    }

    fn voile(type_voile: TypeVoile, pivot_x: f32) -> Voile {
        Voile {
            nom: String::new(),
            type_voile,
            centre: Vec3::ZERO,
            pivot: Vec3::new(pivot_x, 0.0, 0.0),
            surface_m2: 20.0,
            reglage_deg: 0.0,
            gonflement: 0.0,
            faseyement: 0.0,
            cote: 1.0,
            force: Vec3::ZERO,
        }
    }

    #[test]
    fn attaches_sur_la_vergue_de_dessous_au_pavois_et_des_deux_bords_du_foc() {
        // Coque 20 × 6 × 3 m (pont à 3 m), mât à x = 0 : basse voile (vergue à 10 m) et hunier (vergue à 16 m),
        // foc à l'avant.
        let carene = Carene::boite(20.0, 6.0, 3.0, 0.5);
        let pont = [
            [
                Vec3::new(-10.0, 3.0, -3.0),
                Vec3::new(10.0, 3.0, -3.0),
                Vec3::new(10.0, 3.0, 3.0),
            ],
            [
                Vec3::new(-10.0, 3.0, -3.0),
                Vec3::new(10.0, 3.0, 3.0),
                Vec3::new(-10.0, 3.0, 3.0),
            ],
        ];
        let voiles = [
            voile(TypeVoile::Carree, 0.0),
            voile(TypeVoile::Carree, 0.0),
            voile(TypeVoile::Longitudinale, 7.0),
        ];
        let e = |i: u32| Entity::from_raw_u32(i + 1).expect("entité");
        let coins = [
            (0, e(0), 0, GenreCordage::Bras, Vec3::new(0.0, 10.0, 5.0)),
            (0, e(0), 1, GenreCordage::Ecoute, Vec3::new(0.0, 5.0, 4.0)),
            (1, e(1), 0, GenreCordage::Bras, Vec3::new(0.0, 16.0, 4.0)),
            (1, e(1), 1, GenreCordage::Ecoute, Vec3::new(0.0, 11.0, 4.5)),
            (2, e(2), 0, GenreCordage::Ecoute, Vec3::new(5.0, 4.5, 0.0)),
        ];
        let a = attaches(&coins, &voiles, &[false, false, false], &carene, &pont, &[]);
        assert_eq!(a.len(), 5);
        // Écoute du hunier : bout de la vergue basse, même bord.
        assert_eq!(
            a[3].attache,
            Attache::Sommet {
                voile: e(0),
                sommet: 0
            }
        );
        // Écoute de la basse voile : le pavois tribord, sur le pont, en arrière.
        let Attache::Fixe([b, t]) = a[1].attache else {
            panic!("{:?}", a[1].attache)
        };
        assert_eq!(b, t);
        assert!(
            b.x < 0.0 && b.z > 1.5 && b.z < 3.0 && (b.y - 3.25).abs() < 0.05,
            "{b}"
        );
        // Bras : plus en arrière que l'écoute.
        let Attache::Fixe([bras, _]) = a[0].attache else {
            panic!("{:?}", a[0].attache)
        };
        assert!(bras.x < b.x, "{bras} {b}");
        // Foc : un point de chaque bord, en arrière du point d'écoute.
        let Attache::Fixe([babord, tribord]) = a[4].attache else {
            panic!("{:?}", a[4].attache)
        };
        assert!(
            babord.z < -1.0 && tribord.z > 1.0 && babord.x < 5.0,
            "{babord} {tribord}"
        );
        assert!(
            a.iter()
                .zip(&coins)
                .all(|(c, k)| c.sol.is_finite() && c.sol < k.4.y)
        );
    }

    #[test]
    fn ecoutes_molles_ferlees_tendues_quand_la_voile_porte() {
        let ferlee = EtatToile::default();
        let porte = EtatToile {
            deploiement: 1.0,
            plein: 1.0,
            ..default()
        };
        assert!(mou(GenreCordage::Ecoute, &ferlee) > 0.09);
        assert!(mou(GenreCordage::Ecoute, &porte) < 0.006);
        assert!(mou(GenreCordage::Bras, &porte) < mou(GenreCordage::Bras, &ferlee));
    }
}

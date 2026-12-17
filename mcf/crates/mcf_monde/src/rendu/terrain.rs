//! Terrain 3D par tuiles, repris de l'éditeur (`conception/scene.rs` et `terrain_fin.rs`, 2026-12-05).
//!
//! - **Terrain grossier** : toute la carte, un morceau par tuile de [`TUILE`] échantillons, sous-échantillonné au
//!   plus à ~1024 points par côté (un point tous les 32 m sur 32 km). Refait seulement là où le terrain a changé.
//! - **Terrain fin** : tuiles en pleine résolution autour de l'œil ([`TerrainRendu::oeil`]), jusqu'à
//!   [`TerrainRendu::detail_m`], fabriquées au plus [`TUILES_PAR_IMAGE`] par image, les plus proches d'abord, et
//!   retirées quand l'œil s'éloigne. Le morceau grossier de même emprise s'efface à la même distance (fondu des
//!   portées de visibilité) : le sol vu, le sol des routes et le sol de la promenade sont le même terrain final.
//!
//! L'hôte (éditeur, client du jeu) fournit la source ([`SourceTerrain`]), signale les zones modifiées
//! ([`TerrainRendu::signaler`]) et place l'œil à chaque image. Le matériau est celui de l'hôte : l'éditeur y branche
//! ensuite la météo et le revêtement (routes, peinture) par l'emprise de chaque entité ([`EmpriseTerrain`]).

use std::{collections::HashMap, marker::PhantomData, time::Instant};

use bevy::{
    camera::visibility::{RenderLayers, VisibilityRange},
    prelude::*,
};
use mcf_carte::{paysage::GeoGrotte, relief::Relief};
use mcf_geo::P2;

use super::maillage::{TUILE, maillage_morceau_3d_local, morceaux_terrain, rect_morceau, se_touchent};

/// Distance de l'œil jusqu'à laquelle le terrain est en pleine résolution, par défaut (m).
pub const PORTEE_FIN_M: f32 = 1500.0;
/// Largeur du fondu entre fin et grossier (m).
const FONDU_M: f32 = 150.0;
/// Tuiles fines fabriquées par image au plus (le déplacement reste fluide).
pub const TUILES_PAR_IMAGE: usize = 6;

/// Portée du terrain grossier : visible au-delà du terrain fin.
pub fn portee_grossier() -> VisibilityRange {
    VisibilityRange {
        start_margin: (PORTEE_FIN_M - FONDU_M)..PORTEE_FIN_M,
        end_margin: f32::MAX / 2.0..f32::MAX,
        use_aabb: true,
    }
}

fn portee_fin() -> VisibilityRange {
    VisibilityRange {
        start_margin: 0.0..0.0,
        end_margin: (PORTEE_FIN_M - FONDU_M)..PORTEE_FIN_M,
        use_aabb: true,
    }
}

/// Terrain vu par le rendu, emprunté à la source le temps d'un système.
pub struct VueTerrain<'a> {
    /// Terrain final (routes nivelées comprises).
    pub relief: &'a Relief,
    /// Niveau de la mer (teinte du fond).
    pub eau: Option<f64>,
    /// Grottes dont l'entrée perce le terrain 3D.
    pub grottes: Vec<&'a GeoGrotte>,
}

/// Source du terrain affiché : une ressource de l'hôte. `None` quand rien n'est prêt (pas de carte, dérivés en
/// cours) : le rendu attend et garde les zones à refaire.
pub trait SourceTerrain: Resource {
    /// Terrain à afficher, ou `None` s'il n'est pas prêt.
    fn terrain(&self) -> Option<VueTerrain<'_>>;
}

/// Morceau de terrain affiché (3D grossier, 3D fin, ou Plan de l'éditeur) : premier échantillon `(x0, z0)` de sa
/// tuile.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct EmpriseTerrain(pub usize, pub usize);

/// Entité d'un morceau du terrain grossier.
#[derive(Component, Debug)]
pub struct MorceauGrossier;

/// Entité d'une tuile du terrain fin.
#[derive(Component, Debug)]
pub struct TuileFine;

/// Position de l'œil pour le terrain fin.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Oeil {
    /// Point au sol sous l'œil (m) : seuls `x` et `z` comptent.
    pub sol: Vec3,
    /// Hauteur de l'œil au-dessus du sol (m) : au-delà de [`TerrainRendu::detail_m`], aucune tuile fine n'est faite.
    pub hauteur: f32,
}

/// Ce qu'il faut refaire : tout, ou seulement ce qui touche ces rectangles.
#[derive(Debug, Clone, PartialEq)]
enum ARefaire {
    Tout,
    Zones(Vec<[P2; 2]>),
}

impl ARefaire {
    fn rien() -> Self {
        Self::Zones(Vec::new())
    }

    fn est_rien(&self) -> bool {
        matches!(self, Self::Zones(z) if z.is_empty())
    }

    fn ajouter(&mut self, zones: Option<&[[P2; 2]]>) {
        match (self, zones) {
            (Self::Tout, _) => {}
            (s, None) => *s = Self::Tout,
            (Self::Zones(v), Some(z)) => v.extend_from_slice(z),
        }
    }

    /// Le rectangle `r` touche une zone élargie de `marge` (les normales lisent les échantillons voisins).
    fn touche(&self, r: &[P2; 2], marge: f64) -> bool {
        match self {
            Self::Tout => true,
            Self::Zones(z) => z
                .iter()
                .any(|[a, b]| se_touchent(&[[a[0] - marge, a[1] - marge], [b[0] + marge, b[1] + marge]], r)),
        }
    }
}

/// Réglages et état du terrain affiché.
#[derive(Resource, Debug)]
pub struct TerrainRendu {
    /// Couches de rendu des entités du terrain (l'éditeur : sa couche 3D ; le jeu : la couche par défaut).
    pub couches: RenderLayers,
    /// Matériau du terrain. `None` : rien n'est dessiné.
    pub materiau: Option<Handle<StandardMaterial>>,
    /// Portée du terrain fin (m).
    pub detail_m: f32,
    /// Œil de la caméra. `None` : pas de terrain fin.
    pub oeil: Option<Oeil>,
    /// Remet à plus tard le terrain grossier (l'éditeur, pendant un coup de pinceau) ; les zones s'accumulent.
    pub pause_grossier: bool,
    grossier_a_refaire: ARefaire,
    fin_a_refaire: ARefaire,
    grossiers: HashMap<(usize, usize), Entity>,
    fines: HashMap<(usize, usize), Entity>,
    dernier_grossier: Option<Instant>,
}

impl Default for TerrainRendu {
    fn default() -> Self {
        Self {
            couches: RenderLayers::default(),
            materiau: None,
            detail_m: PORTEE_FIN_M,
            oeil: None,
            pause_grossier: false,
            grossier_a_refaire: ARefaire::Tout,
            fin_a_refaire: ARefaire::Tout,
            grossiers: HashMap::new(),
            fines: HashMap::new(),
            dernier_grossier: None,
        }
    }
}

impl TerrainRendu {
    /// Le terrain a changé dans ces rectangles `(min, max)` ; `None` : partout (nouvelle carte, nouveau manifeste,
    /// historique des changements perdu).
    pub fn signaler(&mut self, zones: Option<Vec<[P2; 2]>>) {
        self.grossier_a_refaire.ajouter(zones.as_deref());
        self.fin_a_refaire.ajouter(zones.as_deref());
    }

    /// Dernière reconstruction du terrain grossier.
    pub fn dernier_grossier(&self) -> Option<Instant> {
        self.dernier_grossier
    }

    /// Nombre de tuiles fines affichées.
    pub fn nb_tuiles_fines(&self) -> usize {
        self.fines.len()
    }
}

/// Ensemble des systèmes du terrain, à placer par l'hôte (après qu'il a placé l'œil et signalé les changements).
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct TerrainSet;

/// Terrain 3D lu dans la source `S`.
pub struct McfTerrainPlugin<S: SourceTerrain>(PhantomData<S>);

impl<S: SourceTerrain> Default for McfTerrainPlugin<S> {
    fn default() -> Self {
        Self(PhantomData)
    }
}

impl<S: SourceTerrain> Plugin for McfTerrainPlugin<S> {
    fn build(&self, app: &mut App) {
        app.init_resource::<TerrainRendu>().add_systems(
            Update,
            (portees, grossier::<S>, fin::<S>).chain().in_set(TerrainSet),
        );
    }
}

/// Portées de visibilité suivant [`TerrainRendu::detail_m`] (fondu de 15 %, au plus [`FONDU_M`]).
fn portees(
    rendu: Res<TerrainRendu>,
    mut portees: Query<&mut VisibilityRange, Or<(With<MorceauGrossier>, With<TuileFine>)>>,
) {
    let detail = rendu.detail_m;
    for mut p in &mut portees {
        let fondu = (detail * 0.15).min(FONDU_M);
        if p.start_margin.end > 0.0 {
            if p.start_margin.end != detail {
                p.start_margin = (detail - fondu)..detail;
            }
        } else if p.end_margin.end != detail {
            p.end_margin = (detail - fondu)..detail;
        }
    }
}

/// Terrain grossier : refait les morceaux qui touchent les zones signalées.
fn grossier<S: SourceTerrain>(
    mut commands: Commands,
    source: Option<Res<S>>,
    mut rendu: ResMut<TerrainRendu>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    if rendu.pause_grossier || rendu.grossier_a_refaire.est_rien() {
        return;
    }
    let Some(materiau) = rendu.materiau.clone() else {
        return;
    };
    let Some(source) = source else {
        return;
    };
    let Some(vue) = source.terrain() else {
        return;
    };
    let t = vue.relief;
    let a_refaire = std::mem::replace(&mut rendu.grossier_a_refaire, ARefaire::rien());
    let marge = t.resolution * 1.5;
    let rendu = &mut *rendu;
    rendu.grossiers.retain(|&(x0, z0), e| {
        let refaire = a_refaire.touche(&rect_morceau(t, x0, z0), marge);
        if refaire {
            commands.entity(*e).despawn();
        }
        !refaire
    });
    for m in morceaux_terrain(t) {
        if !a_refaire.touche(&rect_morceau(t, m.x0, m.z0), marge) {
            continue;
        }
        // Sommets calculés en `f64` dans le repère du morceau (`docs/origine-rendu.md`, étape 1).
        let (mesh, repere) = maillage_morceau_3d_local(t, &m.xs, &m.zs, vue.eau, &vue.grottes);
        let transform = Transform::from_translation(repere.translation());
        let e = commands
            .spawn((
                MorceauGrossier,
                EmpriseTerrain(m.x0, m.z0),
                Mesh3d(meshes.add(mesh)),
                MeshMaterial3d(materiau.clone()),
                transform,
                rendu.couches.clone(),
                portee_grossier(),
            ))
            .id();
        rendu.grossiers.insert((m.x0, m.z0), e);
    }
    rendu.dernier_grossier = Some(Instant::now());
}

/// Terrain fin : refait les tuiles touchées, retire les tuiles éloignées, fabrique les plus proches qui manquent.
fn fin<S: SourceTerrain>(
    mut commands: Commands,
    source: Option<Res<S>>,
    mut rendu: ResMut<TerrainRendu>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    let Some(materiau) = rendu.materiau.clone() else {
        return;
    };
    let Some(source) = source else {
        return;
    };
    let Some(vue) = source.terrain() else {
        return;
    };
    let t = vue.relief;
    if t.nx < 2 || t.nz < 2 {
        return;
    }
    let rendu = &mut *rendu;
    // Terrain modifié : seules les tuiles qui touchent les zones sont refaites, tout de suite (pas de trou le temps de
    // les reconstruire) ; « tout » les retire, elles reviennent par proximité.
    match std::mem::replace(&mut rendu.fin_a_refaire, ARefaire::rien()) {
        ARefaire::Tout => {
            for (_, e) in rendu.fines.drain() {
                commands.entity(e).despawn();
            }
        }
        zones => {
            let marge = t.resolution * 1.5;
            let a_refaire: Vec<(usize, usize)> = rendu
                .fines
                .keys()
                .copied()
                .filter(|&(i, j)| zones.touche(&rect_morceau(t, i * TUILE, j * TUILE), marge))
                .collect();
            for (i, j) in a_refaire {
                if let Some(e) = rendu.fines.remove(&(i, j)) {
                    commands.entity(e).despawn();
                }
                let e = fabriquer(&mut commands, &mut meshes, &materiau, &rendu.couches, &vue, i, j);
                rendu.fines.insert((i, j), e);
            }
        }
    }
    let Some(oeil) = rendu.oeil else {
        return;
    };
    let cote_m = TUILE as f32 * t.resolution as f32;
    let (tx, tz) = ((t.nx - 1).div_ceil(TUILE), (t.nz - 1).div_ceil(TUILE));
    // Distance horizontale de l'œil au rectangle d'une tuile.
    let distance = |i: usize, j: usize| {
        let x0 = t.origine[0] as f32 + i as f32 * cote_m;
        let z0 = t.origine[1] as f32 + j as f32 * cote_m;
        let dx = (x0 - oeil.sol.x).max(oeil.sol.x - (x0 + cote_m)).max(0.0);
        let dz = (z0 - oeil.sol.z).max(oeil.sol.z - (z0 + cote_m)).max(0.0);
        Vec2::new(dx, dz).length()
    };
    // Retirer les tuiles éloignées.
    let loin = rendu.detail_m + 600.0;
    rendu.fines.retain(|&(i, j), e| {
        let garder = distance(i, j) < loin;
        if !garder {
            commands.entity(*e).despawn();
        }
        garder
    });
    // Vue de très haut : rien de fin à montrer.
    if oeil.hauteur > rendu.detail_m {
        return;
    }
    // Fabriquer les tuiles manquantes, les plus proches d'abord.
    let pres = rendu.detail_m + 200.0;
    let rayon = (pres / cote_m).ceil() as i64 + 1;
    let (ci, cj) = (
        ((oeil.sol.x - t.origine[0] as f32) / cote_m).floor() as i64,
        ((oeil.sol.z - t.origine[1] as f32) / cote_m).floor() as i64,
    );
    let mut a_faire: Vec<(f32, usize, usize)> = Vec::new();
    for j in (cj - rayon).max(0)..=(cj + rayon).min(tz as i64 - 1) {
        for i in (ci - rayon).max(0)..=(ci + rayon).min(tx as i64 - 1) {
            let (i, j) = (i as usize, j as usize);
            let d = distance(i, j);
            if d < pres && !rendu.fines.contains_key(&(i, j)) {
                a_faire.push((d, i, j));
            }
        }
    }
    a_faire.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (_, i, j) in a_faire.into_iter().take(TUILES_PAR_IMAGE) {
        let e = fabriquer(&mut commands, &mut meshes, &materiau, &rendu.couches, &vue, i, j);
        rendu.fines.insert((i, j), e);
        debug!("terrain fin : tuile ({i}, {j}), {} en tout", rendu.fines.len());
    }
}

/// Fabrique la tuile fine `(i, j)`.
fn fabriquer(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materiau: &Handle<StandardMaterial>,
    couches: &RenderLayers,
    vue: &VueTerrain,
    i: usize,
    j: usize,
) -> Entity {
    let t = vue.relief;
    let (x0, z0) = (i * TUILE, j * TUILE);
    let xs: Vec<usize> = (x0..=(x0 + TUILE).min(t.nx - 1)).collect();
    let zs: Vec<usize> = (z0..=(z0 + TUILE).min(t.nz - 1)).collect();
    // Sommets calculés en `f64` dans le repère de la tuile (`docs/origine-rendu.md`, étape 1).
    let (mesh, repere) = maillage_morceau_3d_local(t, &xs, &zs, vue.eau, &vue.grottes);
    let transform = Transform::from_translation(repere.translation());
    commands
        .spawn((
            TuileFine,
            EmpriseTerrain(x0, z0),
            Mesh3d(meshes.add(mesh)),
            MeshMaterial3d(materiau.clone()),
            transform,
            couches.clone(),
            portee_fin(),
        ))
        .id()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zones_saccumulent_et_tout_l_emporte() {
        let mut a = ARefaire::rien();
        assert!(a.est_rien());
        a.ajouter(Some(&[[[0.0, 0.0], [1.0, 1.0]]]));
        a.ajouter(Some(&[[[10.0, 10.0], [11.0, 11.0]]]));
        assert!(a.touche(&[[10.5, 10.5], [10.6, 10.6]], 0.0));
        assert!(!a.touche(&[[5.0, 5.0], [6.0, 6.0]], 0.0));
        // La marge élargit les zones.
        assert!(a.touche(&[[2.0, 2.0], [3.0, 3.0]], 1.5));
        a.ajouter(None);
        assert_eq!(a, ARefaire::Tout);
        a.ajouter(Some(&[[[0.0, 0.0], [1.0, 1.0]]]));
        assert_eq!(a, ARefaire::Tout);
    }

    /// Source de test : un relief plat de 300 × 300 échantillons (pas de 4 m).
    #[derive(Resource)]
    struct Plat(Relief);

    impl SourceTerrain for Plat {
        fn terrain(&self) -> Option<VueTerrain<'_>> {
            Some(VueTerrain {
                relief: &self.0,
                eau: None,
                grottes: Vec::new(),
            })
        }
    }

    fn app() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Mesh>()
            .init_asset::<StandardMaterial>()
            .insert_resource(Plat(Relief {
                nx: 300,
                nz: 300,
                resolution: 4.0,
                origine: [0.0, 0.0],
                h: vec![0.0; 300 * 300],
            }))
            .add_plugins(McfTerrainPlugin::<Plat>::default());
        let m = app
            .world_mut()
            .resource_mut::<Assets<StandardMaterial>>()
            .add(StandardMaterial::default());
        app.world_mut().resource_mut::<TerrainRendu>().materiau = Some(m);
        app
    }

    fn compter<C: Component>(app: &mut App) -> usize {
        app.world_mut()
            .query_filtered::<(), With<C>>()
            .iter(app.world())
            .count()
    }

    #[test]
    fn grossier_puis_fin_autour_de_l_oeil_et_zones() {
        let mut app = app();
        app.update();
        // 299 intervalles par côté : 3 × 3 morceaux grossiers ; aucun œil : aucune tuile fine.
        assert_eq!(compter::<MorceauGrossier>(&mut app), 9);
        assert_eq!(compter::<TuileFine>(&mut app), 0);
        // Œil au coin, au sol, portée 300 m : la tuile (0, 0) seulement (les voisines sont à 512 m).
        {
            let mut r = app.world_mut().resource_mut::<TerrainRendu>();
            r.detail_m = 300.0;
            r.oeil = Some(Oeil {
                sol: Vec3::new(10.0, 0.0, 10.0),
                hauteur: 2.0,
            });
        }
        app.update();
        assert_eq!(compter::<TuileFine>(&mut app), 1);
        // Une zone dans le morceau du milieu : seul ce morceau grossier est refait, la tuile fine reste.
        let avant: Vec<Entity> = app
            .world_mut()
            .query_filtered::<Entity, With<MorceauGrossier>>()
            .iter(app.world())
            .collect();
        app.world_mut()
            .resource_mut::<TerrainRendu>()
            .signaler(Some(vec![[[700.0, 700.0], [710.0, 710.0]]]));
        app.update();
        let apres: Vec<Entity> = app
            .world_mut()
            .query_filtered::<Entity, With<MorceauGrossier>>()
            .iter(app.world())
            .collect();
        assert_eq!(apres.len(), 9);
        assert_eq!(apres.iter().filter(|e| !avant.contains(e)).count(), 1);
        assert_eq!(compter::<TuileFine>(&mut app), 1);
        // Pause : les zones attendent.
        app.world_mut().resource_mut::<TerrainRendu>().pause_grossier = true;
        app.world_mut().resource_mut::<TerrainRendu>().signaler(None);
        app.update();
        assert_eq!(
            compter::<TuileFine>(&mut app),
            1,
            "« tout » retire puis refait la tuile proche"
        );
        app.world_mut().resource_mut::<TerrainRendu>().pause_grossier = false;
        app.update();
        assert_eq!(compter::<MorceauGrossier>(&mut app), 9);
        // L'œil s'éloigne : la tuile fine est retirée.
        app.world_mut().resource_mut::<TerrainRendu>().oeil = Some(Oeil {
            sol: Vec3::new(5000.0, 0.0, 5000.0),
            hauteur: 2.0,
        });
        app.update();
        assert_eq!(compter::<TuileFine>(&mut app), 0);
        // La portée suit `detail_m`.
        let p = app
            .world_mut()
            .query_filtered::<&VisibilityRange, With<MorceauGrossier>>()
            .iter(app.world())
            .next()
            .cloned()
            .expect("un morceau");
        assert_eq!(p.start_margin, 255.0..300.0);
    }
}

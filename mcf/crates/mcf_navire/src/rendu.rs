//! Rendu des navires : voiles en tissu (gonflement selon la charge, faseyement, ondulation, ris), vergues qui
//! tournent avec le réglage, sillage d'écume (sillage central + bras de Kelvin à l'étrave) posé sur la vraie houle.

use std::collections::VecDeque;

use bevy::asset::{AssetPath, RenderAssetUsages, embedded_asset, embedded_path};
use bevy::image::{ImageAddressMode, ImageSampler, ImageSamplerDescriptor};
use bevy::light::NotShadowCaster;
use bevy::math::Affine3A;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, Extent3d, ShaderType, TextureDimension, TextureFormat};
use bevy::shader::ShaderRef;
use mcf_meteo::MateriauMeteo;

use crate::physique::{Mouvement, Navire};
use crate::voile::TypeVoile;

/// Matériau des voiles : `StandardMaterial` + déformation du tissu dans le vertex shader.
pub type MateriauVoile = ExtendedMaterial<StandardMaterial, ExtensionVoile>;

/// Uniformes d'une voile (même ordre que `ExtensionVoile` dans `voile.wesl`).
#[derive(ShaderType, Reflect, Debug, Clone, Copy, PartialEq, Default)]
pub struct UniformesVoile {
    /// Coin bas du maillage (repère du maillage).
    pub min: Vec4,
    /// Coin haut.
    pub max: Vec4,
    /// Gonflement (0 à 1).
    pub gonflement: f32,
    /// Faseyement (0 à 1).
    pub faseyement: f32,
    /// Côté gonflé (±1, le long de l'axe de la normale).
    pub cote: f32,
    /// Voilure établie (0 à 1) : au-dessous, la toile est serrée vers la vergue.
    pub voilure: f32,
    /// Axe de la normale de la voile dans le repère du maillage : 0 = x, 2 = z.
    pub axe: f32,
    /// Creux maximal (m) quand la voile est pleine.
    pub creux: f32,
    /// Déphasage propre (s), pour que deux voiles ne battent pas ensemble.
    pub phase: f32,
    /// Remplissage.
    pub _r: f32,
}

/// Extension « voile ».
#[derive(Asset, AsBindGroup, Reflect, Debug, Clone, Default)]
pub struct ExtensionVoile {
    /// Uniformes.
    #[uniform(100)]
    pub uniformes: UniformesVoile,
}

impl MaterialExtension for ExtensionVoile {
    fn vertex_shader() -> ShaderRef {
        ShaderRef::Path(AssetPath::from_path_buf(embedded_path!("voile.wesl")).with_source("embedded"))
    }

    // La déformation n'existe que dans la passe principale : ni prépasse ni ombres (elles montreraient la toile au
    // repos).
    fn enable_prepass() -> bool {
        false
    }

    fn enable_shadows() -> bool {
        false
    }
}

/// Posé sur chaque maillage de voile par la construction automatique.
#[derive(Component, Debug, Clone)]
pub struct VoileRendu {
    /// Navire.
    pub navire: Entity,
    /// Indice dans `Navire::voiles`.
    pub index: usize,
    /// Boîte du maillage (repère du maillage).
    pub min: Vec3,
    /// Boîte du maillage.
    pub max: Vec3,
    /// Type.
    pub type_voile: TypeVoile,
    /// Nœuds qui tournent avec le réglage (voile, vergue) : transformation locale d'origine, repère du parent
    /// dans celui du navire.
    pub tournants: Vec<(Entity, Transform, Affine3A)>,
    /// Axe de rotation (repère du navire, sur l'axe vertical) : mât.
    pub pivot: Vec3,
    /// Voile aurique : direction horizontale (x, z) du mât vers le centre de la voile, telle que modélisée. `None`
    /// pour un foc (il ne pivote pas).
    pub corde0: Option<Vec2>,
    /// Le matériau de voile est posé.
    pub pret: bool,
}

/// Une trace du sillage.
#[derive(Debug, Clone, Copy)]
struct Trace {
    poupe: Vec2,
    etrave: Vec2,
    direction: Vec2,
    vitesse: f32,
    age: f32,
}

/// Sillage d'un navire (posé par la construction automatique).
#[derive(Component, Debug, Default)]
pub struct Sillage {
    traces: VecDeque<Trace>,
    immersion_etrave: Option<f32>,
    repos_etrave: f32,
}

/// Choc d'une vague contre l'étrave, réutilisable pour l'audio et la caméra.
#[derive(Message, Debug, Clone, Copy)]
pub struct ImpactEtrave {
    /// Navire concerné.
    pub navire: Entity,
    /// Position de la gerbe à la surface de l'eau.
    pub position: Vec3,
    /// Direction de l'étrave dans le monde.
    pub avant: Vec3,
    /// Vitesse du navire au moment du choc.
    pub vitesse: Vec3,
    /// Intensité normalisée.
    pub force: f32,
}

fn force_impact(immersion: f32, precedente: f32, dt: f32) -> f32 {
    if !immersion.is_finite() || !precedente.is_finite() || !dt.is_finite() || dt <= 0.0 {
        return 0.0;
    }
    let entree = (immersion - precedente) / dt;
    if immersion > -0.15 && immersion < 1.8 && entree > 0.8 {
        ((entree - 0.6) / 4.0).clamp(0.0, 1.0)
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests_impacts {
    use super::force_impact;
    #[test]
    fn gerbe_sur_entree_rapide_seulement() {
        assert_eq!(force_impact(0.0, 0.0, 0.01), 0.0);
        assert_eq!(force_impact(0.0, 0.1, 0.01), 0.0);
        assert_eq!(force_impact(-2.0, -2.1, 0.01), 0.0);
        assert_eq!(force_impact(3.0, 2.8, 0.01), 0.0);
        assert_eq!(force_impact(f32::NAN, 0.0, 0.01), 0.0);
        let doux = force_impact(0.02, 0.0, 0.02);
        let fort = force_impact(0.1, 0.0, 0.02);
        assert!(doux > 0.0 && fort > doux && fort <= 1.0);
    }
}

fn detecter_impacts(
    temps: Res<Time<Fixed>>,
    mut navires: Query<(Entity, &Navire, &Transform, &Mouvement, &mut Sillage)>,
    mut impacts: MessageWriter<ImpactEtrave>,
) {
    let dt = temps.delta_secs().max(0.001);
    for (entite, n, t, m, mut s) in &mut navires {
        s.repos_etrave = (s.repos_etrave - dt).max(0.0);
        let Some(eau) = &n.eau_lue else { continue };
        // La grille déjà lue par la physique inclut la mer FFT : aucun sondage supplémentaire.
        let x = n.carene.max.x * 0.9;
        let p = t.transform_point(Vec3::new(
            x,
            n.carene.min.y + (n.carene.max.y - n.carene.min.y) * 0.55,
            0.0,
        ));
        let h = eau.hauteur(x, 0.0);
        let immersion = h - p.y;
        let precedent = s.immersion_etrave.replace(immersion);
        let Some(precedent) = precedent else { continue };
        let force = force_impact(immersion, precedent, dt);
        if force > 0.0 && s.repos_etrave == 0.0 {
            impacts.write(ImpactEtrave {
                navire: entite,
                position: Vec3::new(p.x, h + 0.05, p.z),
                avant: t.rotation * Vec3::X,
                vitesse: m.vitesse,
                force,
            });
            s.repos_etrave = 0.28;
        }
    }
}

fn projeter_etrave(
    mut impacts: MessageReader<ImpactEtrave>,
    mut embruns: Option<ResMut<mcf_meteo::embruns::Embruns>>,
    cameras: Query<&GlobalTransform, With<mcf_meteo::CameraMeteo>>,
) {
    let Some(embruns) = embruns.as_deref_mut() else {
        return;
    };
    for i in impacts.read() {
        if !cameras
            .iter()
            .any(|c| c.translation().distance_squared(i.position) < (180.0 * 180.0))
        {
            continue;
        }
        let lateral = Vec3::new(-i.avant.z, 0.0, i.avant.x).normalize_or_zero();
        for k in 0..10 {
            let cote = if k % 2 == 0 { -1.0 } else { 1.0 };
            let g = k as f32 / 10.0;
            embruns.ajouter(mcf_meteo::embruns::Bouffee {
                position: i.position + lateral * cote * (0.25 + g * 0.6),
                vitesse: i.vitesse * 0.35
                    + lateral * cote * (1.0 + i.force * 3.0)
                    + Vec3::Y * (1.8 + i.force * 3.5 + g),
                age: 0.0,
                vie: 0.6 + g * 0.35,
                taille: 0.18 + i.force * 0.24,
                force: (0.3 + i.force * 0.7).clamp(0.0, 1.0),
                graine: g,
            });
        }
    }
}

fn mouiller_objectif(
    mut impacts: MessageReader<ImpactEtrave>,
    mut cameras: Query<(&GlobalTransform, &mut mcf_meteo::gouttes::GouttesObjectif)>,
) {
    for i in impacts.read() {
        for (c, mut gouttes) in &mut cameras {
            let vers = i.position - c.translation();
            // Seulement près du pont, face à la gerbe ; une vue aérienne reste sèche.
            if vers.length_squared() < (18.0 * 18.0)
                && vers.y > -6.0
                && c.forward().dot(vers.normalize_or_zero()) > 0.35
                && i.force > 0.2
            {
                gouttes.ajouter(i.position.x + i.position.z * 0.31, i.force);
                if i.force > 0.65 {
                    gouttes.ajouter(i.position.x * 0.77 + 3.0, i.force * 0.7);
                }
            }
        }
    }
}

/// Vitesse (m/s) à partir de laquelle le sillage est franc : 1,5 m/s ≈ 3 nœuds.
const VITESSE_SILLAGE_FRANC: f32 = 1.5;

/// Durée de vie d'une trace de sillage (s).
const VIE_SILLAGE_S: f32 = 14.0;

/// Rendu des navires. Nécessite [`crate::McfNavirePlugin`], [`mcf_meteo::McfMeteoPlugin`] et, pour le sillage sur la
/// houle, [`mcf_meteo::McfOceanPlugin`].
pub struct McfNavireRenduPlugin;

impl Plugin for McfNavireRenduPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "voile.wesl");
        app.add_plugins(MaterialPlugin::<MateriauVoile>::default())
            .add_message::<ImpactEtrave>()
            .add_systems(FixedUpdate, detecter_impacts.after(crate::SimulationNavires))
            .add_systems(Update, (projeter_etrave, mouiller_objectif))
            .add_systems(Startup, creer_ecume)
            .init_resource::<crate::pavillon::ReglagesPavillon>()
            .register_type::<crate::pavillon::ReglagesPavillon>()
            .add_systems(
                Update,
                (
                    crate::auto::construire,
                    voiles,
                    sillage.in_set(mcf_meteo::sillages::SystemeSillages::Emettre),
                    crate::pavillon::animer,
                    crate::pavillon::orienter_girouettes,
                    preparer_pont_mouille,
                    mettre_a_jour_pont_mouille,
                    dessiner_eau_pont,
                    dessiner_chutes,
                )
                    .chain(),
            );
    }
}

/// Texture d'écume : bruit de valeur fractal seuillé en filaments, répétable.
fn creer_ecume(mut commandes: Commands, mut images: ResMut<Assets<Image>>) {
    const N: usize = 128;
    let hache = |x: i32, y: i32, o: u32| {
        let mut h = (x.rem_euclid(N as i32) as u32).wrapping_mul(0x9E37_79B9)
            ^ (y.rem_euclid(N as i32) as u32).wrapping_mul(0x85EB_CA6B)
            ^ o;
        h ^= h >> 16;
        h = h.wrapping_mul(0x7feb_352d);
        h ^= h >> 15;
        (h & 0xFFFF) as f32 / 65535.0
    };
    let bruit = |x: f32, y: f32, pas: i32, o: u32| {
        let (fx, fy) = (x / pas as f32, y / pas as f32);
        let (ix, iy) = (fx.floor() as i32, fy.floor() as i32);
        let (tx, ty) = (fx - ix as f32, fy - iy as f32);
        let (sx, sy) = (tx * tx * (3.0 - 2.0 * tx), ty * ty * (3.0 - 2.0 * ty));
        let n = (N as i32) / pas;
        let v = |a: i32, b: i32| hache(a.rem_euclid(n), b.rem_euclid(n), o);
        let a = v(ix, iy) + (v(ix + 1, iy) - v(ix, iy)) * sx;
        let b = v(ix, iy + 1) + (v(ix + 1, iy + 1) - v(ix, iy + 1)) * sx;
        a + (b - a) * sy
    };
    let mut donnees = Vec::with_capacity(N * N * 4);
    for y in 0..N {
        for x in 0..N {
            let (fx, fy) = (x as f32, y as f32);
            let f = 0.5 * bruit(fx, fy, 32, 1) + 0.3 * bruit(fx, fy, 16, 2) + 0.2 * bruit(fx, fy, 8, 3);
            // Filaments : bandes autour de la valeur moyenne, plus des taches.
            let filament = 1.0 - ((f - 0.5).abs() * 6.0).min(1.0);
            let a = (0.35 + 0.65 * filament.max(((f - 0.62) * 4.0).clamp(0.0, 1.0))).clamp(0.0, 1.0);
            donnees.extend_from_slice(&[255, 255, 255, (a * 255.0) as u8]);
        }
    }
    let mut image = Image::new(
        Extent3d {
            width: N as u32,
            height: N as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        donnees,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        ..ImageSamplerDescriptor::linear()
    });
    let texture = images.add(image);
    commandes.insert_resource(TextureEcume(texture));
}

/// Voiles : matériau de tissu à la première image, puis uniformes (gonflement, faseyement, ris) et rotation des
/// vergues d'après la simulation.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn voiles(
    mut commandes: Commands,
    mut voiles: Query<(
        Entity,
        &mut VoileRendu,
        Option<&MeshMaterial3d<StandardMaterial>>,
        Option<&MeshMaterial3d<MateriauMeteo>>,
        Option<&MeshMaterial3d<MateriauVoile>>,
    )>,
    navires: Query<(&Navire, &crate::Barre)>,
    standards: Res<Assets<StandardMaterial>>,
    meteo: Option<Res<Assets<MateriauMeteo>>>,
    mut materiaux: ResMut<Assets<MateriauVoile>>,
    mut transforms: Query<&mut Transform>,
) {
    for (e, mut r, std_mat, meteo_mat, voile_mat) in &mut voiles {
        let Ok((navire, barre)) = navires.get(r.navire) else {
            continue;
        };
        let Some(v) = navire.voiles.get(r.index) else {
            continue;
        };
        let etendue = r.max - r.min;
        let axe = if r.type_voile == TypeVoile::Carree {
            0.0
        } else {
            2.0
        };
        let largeur = if r.type_voile == TypeVoile::Carree {
            etendue.z
        } else {
            etendue.x
        };
        let u = UniformesVoile {
            min: r.min.extend(0.0),
            max: r.max.extend(0.0),
            gonflement: v.gonflement,
            faseyement: v.faseyement,
            cote: v.cote,
            voilure: barre.voilure.clamp(0.0, 1.0),
            axe,
            creux: 0.13 * largeur.min(etendue.y),
            phase: r.index as f32 * 1.7,
            _r: 0.0,
        };
        if !r.pret {
            // Base : le matériau d'origine (ou météo) ; toile double face, laisse passer un peu le jour.
            let base = std_mat
                .and_then(|m| standards.get(&m.0).cloned())
                .or_else(|| meteo_mat.and_then(|m| meteo.as_ref()?.get(&m.0).map(|x| x.base.clone())));
            let Some(mut base) = base else { continue };
            base.double_sided = true;
            base.cull_mode = None;
            base.diffuse_transmission = 0.35;
            base.perceptual_roughness = base.perceptual_roughness.max(0.8);
            let h = materiaux.add(MateriauVoile {
                base,
                extension: ExtensionVoile { uniformes: u },
            });
            commandes
                .entity(e)
                .remove::<(MeshMaterial3d<StandardMaterial>, MeshMaterial3d<MateriauMeteo>)>()
                .insert((MeshMaterial3d(h), NotShadowCaster));
            r.pret = true;
            continue;
        }
        if let Some(m) = voile_mat
            && materiaux.get(&m.0).is_some_and(|x| x.extension.uniformes != u)
            && let Some(mut x) = materiaux.get_mut(&m.0)
        {
            x.extension.uniformes = u;
        }
        // Vergue et voile carrée tournent autour du mât du réglage ; voile aurique, bôme et corne tournent autour
        // de leur mât de l'angle qui amène la corde modélisée sur la corde réglée.
        let angle = match (r.type_voile, r.corde0) {
            (TypeVoile::Carree, _) => Some(v.reglage_deg.to_radians()),
            (TypeVoile::Longitudinale, Some(c0)) => {
                let d = v.reglage_deg.to_radians();
                // Corde au réglage d : vers l'arrière, écartée de d (même convention que `Voile::normale`).
                let cd = Vec2::new(-bevy::math::ops::cos(d), bevy::math::ops::sin(d));
                let phi = bevy::math::ops::atan2(c0.x * cd.y - c0.y * cd.x, c0.dot(cd));
                // `from_rotation_y(a)` tourne (x, z) de −a dans le plan (x, z).
                Some(-phi)
            }
            _ => None,
        };
        if let Some(angle) = angle {
            let p = r.pivot;
            let rot = Affine3A::from_translation(p)
                * Affine3A::from_rotation_y(angle)
                * Affine3A::from_translation(-p);
            for (t, local, parent) in &r.tournants {
                if let Ok(mut tr) = transforms.get_mut(*t) {
                    let a = parent.inverse() * rot * *parent * local.compute_affine();
                    let voulu = Transform::from_matrix(Mat4::from(a));
                    if *tr != voulu {
                        *tr = voulu;
                    }
                }
            }
        }
    }
}

/// Sillage en coordonnées monde, peint sur la vraie surface de l'océan (houle et FFT comprises).
fn sillage(
    temps: Res<Time>,
    carte: Option<ResMut<mcf_meteo::sillages::SillagesEau>>,
    mut navires: Query<(
        &Navire,
        &GlobalTransform,
        &Mouvement,
        &mut Sillage,
        Option<&InheritedVisibility>,
    )>,
) {
    let Some(mut carte) = carte else { return };
    let dt = temps.delta_secs();
    for (navire, gt, m, mut s, visibilite) in &mut navires {
        if visibilite.is_some_and(|v| !v.get()) {
            continue;
        }
        let c = &navire.carene;
        let largeur = c.max.z - c.min.z;
        let poupe = gt.transform_point(Vec3::new(c.min.x, 0.0, 0.0));
        let etrave = gt.transform_point(Vec3::new(c.max.x * 0.85, 0.0, 0.0));
        let vitesse = m.vitesse.xz().length();
        let avant = gt.affine().transform_vector3(Vec3::X);
        let direction = avant.xz().normalize_or(Vec2::X);
        for t in &mut s.traces {
            t.age += dt;
        }
        while s.traces.front().is_some_and(|t| t.age > VIE_SILLAGE_S) {
            s.traces.pop_front();
        }
        let p = poupe.xz();
        // Une téléportation ne doit pas tracer une bande à travers toute la mer.
        if s.traces.back().is_some_and(|t| t.poupe.distance(p) > 60.0) {
            s.traces.clear();
        }
        if vitesse > 0.3 && s.traces.back().is_none_or(|t| t.poupe.distance(p) > 0.5) {
            s.traces.push_back(Trace {
                poupe: p,
                etrave: etrave.xz(),
                direction,
                vitesse,
                age: 0.0,
            });
        }
        while s.traces.len() > 512 {
            s.traces.pop_front();
        }
        let opacite = |t: &Trace| {
            let vie = (1.0 - t.age / VIE_SILLAGE_S).clamp(0.0, 1.0);
            (t.vitesse / VITESSE_SILLAGE_FRANC).clamp(0.0, 1.0) * vie * vie
        };
        // Du plus récent au plus ancien : si le budget de la carte est atteint, c'est la vieille écume,
        // la moins visible, qui saute, jamais celle juste derrière la poupe.
        let centre = std::iter::once((
            p,
            largeur * 0.3,
            (vitesse / VITESSE_SILLAGE_FRANC).clamp(0.0, 1.0),
        ))
        .chain(
            s.traces
                .iter()
                .rev()
                .map(|t| (t.poupe, largeur * (0.3 + 0.12 * t.age), opacite(t))),
        );
        let mut precedent = None;
        for point in centre {
            if let Some(p) = precedent {
                carte.bande(p, point);
            }
            precedent = Some(point);
        }
        for cote in [-1.0, 1.0] {
            let bras = s.traces.iter().rev().map(|t| {
                let lateral = Vec2::new(-t.direction.y, t.direction.x) * cote;
                let ecart = largeur * 0.5 + t.age * t.vitesse * 0.35;
                (t.etrave + lateral * ecart, 0.5 + 0.12 * t.age, opacite(t) * 0.8)
            });
            let mut precedent = None;
            for point in bras {
                if let Some(p) = precedent {
                    carte.bande(p, point);
                }
                precedent = Some(point);
            }
        }
    }
}
/// Nappe d'eau embarquée d'un navire (enfant du navire, repère du navire).
#[derive(Component)]
pub struct NappePont {
    maillage: Handle<Mesh>,
    entite: Entity,
}

/// Matériau commun des nappes d'eau du pont.
#[derive(Resource)]
struct MateriauNappe(Handle<StandardMaterial>);

/// Hauteur d'eau (m) sous laquelle la case est sèche.
const SEC_M: f32 = 0.003;
/// Temps (s) que met le bois mouillé à sécher une fois l'eau partie.
const SECHAGE_S: f32 = 40.0;
/// Hauteur d'eau (m) codée au plus dans la carte d'eau du pont (`R = √(h / H)`).
const CARTE_H_MAX: f32 = 0.6;
/// Courant (m/s) codé au plus dans la carte (`0,5 + v / (2 V)`).
const CARTE_V_MAX: f32 = 2.0;

/// Pont mouillé d'un navire : carte d'eau lue par le matériau du pont (voir `materiau_meteo.wesl`, « eau locale »)
/// et humidité du bois, qui sèche lentement.
#[derive(Component)]
pub struct PontMouille {
    carte: Handle<Image>,
    humide: Vec<f32>,
    octets: Vec<u8>,
}

/// Prépare le pont mouillé une fois par navire : chaque maillage du pont reçoit sa position dans le repère du navire
/// en 2e coordonnée de texture (`UV_1`, m), et un matériau météo propre au navire qui lit sa carte d'eau. Rien ne
/// change ensuite dans le matériau (piège 5.8) : seule l'image de la carte est réécrite.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn preparer_pont_mouille(
    mut commandes: Commands,
    navires: Query<
        (
            Entity,
            &crate::eau_pont::EauPont,
            &crate::eau_pont::PiecesPont,
            &GlobalTransform,
        ),
        Without<PontMouille>,
    >,
    pieces: Query<(
        &GlobalTransform,
        &Mesh3d,
        Option<&MeshMaterial3d<MateriauMeteo>>,
        Option<&MeshMaterial3d<StandardMaterial>>,
    )>,
    mut maillages: ResMut<Assets<Mesh>>,
    mut images: ResMut<Assets<Image>>,
    standards: Res<Assets<StandardMaterial>>,
    meteo: Option<ResMut<Assets<MateriauMeteo>>>,
) {
    let Some(mut meteo) = meteo else { return };
    for (navire, eau, morceaux, gt_navire) in &navires {
        let g = &eau.grille;
        // Tous les maillages du pont et leur matériau doivent être chargés.
        let mut prets = Vec::new();
        for &e in &morceaux.0 {
            let Ok((gt, mesh, m_meteo, m_std)) = pieces.get(e) else {
                continue;
            };
            let base = match (m_meteo, m_std) {
                (Some(m), _) => meteo.get(&m.0).cloned(),
                (None, Some(m)) => standards
                    .get(&m.0)
                    .map(|s| mcf_meteo::materiau_objet(s.clone(), None)),
                _ => None,
            };
            let (Some(base), true) = (base, maillages.get(&mesh.0).is_some()) else {
                return;
            };
            prets.push((e, gt.affine(), mesh.0.clone(), base));
        }
        let mut carte = Image::new_fill(
            Extent3d {
                width: g.nx as u32,
                height: g.nz as u32,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            &[0, 0, 128, 128],
            TextureFormat::Rgba8Unorm,
            RenderAssetUsages::RENDER_WORLD,
        );
        carte.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
            address_mode_u: ImageAddressMode::ClampToEdge,
            address_mode_v: ImageAddressMode::ClampToEdge,
            ..ImageSamplerDescriptor::linear()
        });
        let carte = images.add(carte);
        let inverse = gt_navire.affine().inverse();
        let grille = Vec4::new(
            g.origine.x,
            g.origine.y,
            1.0 / (g.nx as f32 * crate::eau_pont::PAS_M),
            1.0 / (g.nz as f32 * crate::eau_pont::PAS_M),
        );
        for (e, affine, mesh, mut materiau) in prets {
            let rel = inverse * affine;
            let Some(mut copie) = maillages.get(&mesh).cloned() else {
                continue;
            };
            let Some(positions) = copie
                .attribute(Mesh::ATTRIBUTE_POSITION)
                .and_then(|a| a.as_float3())
                .map(|p| {
                    p.iter()
                        .map(|v| {
                            let q = rel.transform_point3(Vec3::from(*v));
                            [q.x, q.z]
                        })
                        .collect::<Vec<[f32; 2]>>()
                })
            else {
                continue;
            };
            // Le `StandardMaterial` de Bevy suppose `UV_0` dès que `UV_1` existe (le shader ne compile pas sinon) :
            // un pont sans texture n'en a pas, on lui donne les mêmes coordonnées (inutilisées).
            if copie.attribute(Mesh::ATTRIBUTE_UV_0).is_none() {
                copie.insert_attribute(Mesh::ATTRIBUTE_UV_0, positions.clone());
            }
            copie.insert_attribute(Mesh::ATTRIBUTE_UV_1, positions);
            materiau.extension.uniformes.eau_locale = 1.0;
            materiau.extension.uniformes.grille_eau = grille;
            materiau.extension.carte_eau = carte.clone();
            commandes
                .entity(e)
                .try_insert((Mesh3d(maillages.add(copie)), MeshMaterial3d(meteo.add(materiau))));
            commandes
                .entity(e)
                .try_remove::<MeshMaterial3d<StandardMaterial>>();
        }
        let n = g.nx * g.nz;
        commandes.entity(navire).insert(PontMouille {
            carte,
            humide: vec![0.0; n],
            octets: vec![0; n * 4],
        });
    }
}

/// Réécrit la carte d'eau du pont : hauteur, humidité du bois (sèche en [`SECHAGE_S`]), courant. Les cases hors du
/// pont prennent la valeur d'une voisine du pont, pour que le filtrage n'assèche pas le bord le long du pavois.
fn mettre_a_jour_pont_mouille(
    temps: Res<Time>,
    mut navires: Query<(&crate::eau_pont::EauPont, &mut PontMouille)>,
    mut images: ResMut<Assets<Image>>,
) {
    let dt = temps.delta_secs();
    for (eau, mut pont) in &mut navires {
        let g = &eau.grille;
        let (nx, nz) = (g.nx, g.nz);
        let pont = &mut *pont;
        let mut octets = vec![0u8; nx * nz * 4];
        for c in 0..nx * nz {
            if g.pont[c].is_none() {
                continue;
            }
            let h = eau.h[c];
            let humide = &mut pont.humide[c];
            *humide = if h > SEC_M {
                1.0
            } else {
                (*humide - dt / SECHAGE_S).max(0.0)
            };
            let v = if h > SEC_M { eau.courant(c) } else { Vec2::ZERO };
            let v = (v / (2.0 * CARTE_V_MAX) + 0.5).clamp(Vec2::ZERO, Vec2::ONE);
            let r = (h.min(CARTE_H_MAX) / CARTE_H_MAX).sqrt();
            octets[c * 4..c * 4 + 4].copy_from_slice(&[
                (r * 255.0).round() as u8,
                (*humide * 255.0).round() as u8,
                (v.x * 255.0).round() as u8,
                (v.y * 255.0).round() as u8,
            ]);
        }
        // Bord : une case hors du pont reprend sa voisine du pont (vers l'axe du navire, sinon en x).
        for k in 0..nz {
            for i in 0..nx {
                let c = i + k * nx;
                if g.pont[c].is_some() {
                    continue;
                }
                let vers_axe = if g.centre(i, k).y > 0.0 {
                    k.checked_sub(1)
                } else {
                    Some(k + 1)
                };
                let voisine = [
                    vers_axe.map(|kk| i + kk * nx),
                    (i > 0).then(|| c - 1),
                    Some(c + 1),
                ]
                .into_iter()
                .flatten()
                .find(|&v| v < nx * nz && (v / nx == k || v % nx == i) && g.pont[v].is_some());
                match voisine {
                    Some(v) => {
                        let s: [u8; 4] = [
                            octets[v * 4],
                            octets[v * 4 + 1],
                            octets[v * 4 + 2],
                            octets[v * 4 + 3],
                        ];
                        octets[c * 4..c * 4 + 4].copy_from_slice(&s);
                    }
                    None => octets[c * 4..c * 4 + 4].copy_from_slice(&[0, 0, 128, 128]),
                }
            }
        }
        // Pont sec et déjà écrit : rien à envoyer.
        if octets == pont.octets {
            continue;
        }
        if let Some(mut image) = images.get_mut(&pont.carte) {
            image.data = Some(octets.clone());
        }
        pont.octets = octets;
    }
}

/// Repli sans matériau météo : l'eau embarquée en nappe translucide au-dessus du pont, plus claire et blanche
/// (écume) là où l'eau entre par-dessus le pavois ou court vite, transparente à ses bords, arrêtée au ras du pavois
/// (bords exacts du pont). Avec un pont mouillé ([`PontMouille`]), toute l'eau, quelle que soit sa hauteur, est dans
/// le matériau du pont : une couche par-dessus se lisait comme un calque plat (essai à l'écran du 2026-12-02), la
/// nappe est retirée.
#[allow(clippy::type_complexity)]
fn dessiner_eau_pont(
    mut commandes: Commands,
    navires: Query<(
        Entity,
        &crate::eau_pont::EauPont,
        Option<&NappePont>,
        Has<PontMouille>,
    )>,
    mut maillages: ResMut<Assets<Mesh>>,
    mut materiaux: ResMut<Assets<StandardMaterial>>,
    materiau: Option<Res<MateriauNappe>>,
) {
    let materiau = match materiau {
        Some(m) => m.0.clone(),
        None => {
            let m = materiaux.add(StandardMaterial {
                base_color: Color::WHITE,
                perceptual_roughness: 0.06,
                reflectance: 0.4,
                alpha_mode: AlphaMode::Blend,
                ..default()
            });
            commandes.insert_resource(MateriauNappe(m.clone()));
            m
        }
    };
    for (e, eau, nappe, pont_mouille) in &navires {
        if pont_mouille {
            if let Some(n) = nappe {
                commandes.entity(n.entite).try_despawn();
                commandes.entity(e).remove::<NappePont>();
            }
            continue;
        }
        let g = &eau.grille;
        let (nx, nz) = (g.nx, g.nz);
        let (seuil, plein) = (SEC_M, 0.04);
        let mut positions = Vec::with_capacity(nx * nz);
        let mut couleurs = Vec::with_capacity(nx * nz);
        // Sommet présent : case du pont, ou case hors du pont juste au-delà du bord (posée sur le bord exact, avec
        // l'eau de sa voisine) ; les autres ferment les quads qui les touchent.
        let mut present = vec![false; nx * nz];
        for k in 0..nz {
            for i in 0..nx {
                let c = i + k * nx;
                let mut p = g.centre(i, k);
                let source = if g.pont[c].is_some() {
                    Some(c)
                } else {
                    let vers_axe = if p.y > 0.0 { k.checked_sub(1) } else { Some(k + 1) };
                    let v = vers_axe.filter(|kk| *kk < nz).map(|kk| i + kk * nx);
                    let (bab, tri) = g.largeur[i];
                    match v {
                        Some(v) if g.pont[v].is_some() && bab.is_finite() => {
                            p.y = if p.y > 0.0 { tri } else { bab };
                            Some(v)
                        }
                        _ => None,
                    }
                };
                let Some(s) = source else {
                    positions.push([p.x, -1000.0, p.y]);
                    couleurs.push([0.0; 4]);
                    continue;
                };
                present[c] = true;
                let h = eau.h[s];
                let y = g.pont[s].unwrap_or(0.0) + h.max(0.0) + 0.01;
                positions.push([p.x, y, p.y]);
                let ecume = (eau.entree[s] * 6.0 + eau.vitesse(s) * 0.12).clamp(0.0, 1.0);
                let eau_c = Vec3::new(0.10, 0.19, 0.21);
                let rgb = eau_c.lerp(Vec3::splat(0.92), ecume);
                let alpha = ((h - seuil) / (plein - seuil)).clamp(0.0, 1.0) * (0.78 + 0.2 * ecume);
                couleurs.push([rgb.x, rgb.y, rgb.z, alpha]);
            }
        }
        let mut indices: Vec<u32> = Vec::new();
        for k in 0..nz.saturating_sub(1) {
            for i in 0..nx.saturating_sub(1) {
                let q = [i + k * nx, i + 1 + k * nx, i + (k + 1) * nx, i + 1 + (k + 1) * nx];
                if q.iter().any(|c| !present[*c]) || q.iter().all(|c| couleurs[*c][3] <= 0.0) {
                    continue;
                }
                let [a, b, c, d] = q.map(|v| v as u32);
                indices.extend_from_slice(&[a, c, b, b, c, d]);
            }
        }
        let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
        let n = positions.len();
        mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
        mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, 1.0, 0.0]; n]);
        mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, couleurs);
        let vide = indices.is_empty();
        mesh.insert_indices(Indices::U32(if vide { vec![0, 0, 0] } else { indices }));
        if !vide {
            mesh.compute_smooth_normals();
        }
        match nappe {
            Some(n) => {
                if let Some(mut m) = maillages.get_mut(&n.maillage) {
                    *m = mesh;
                }
            }
            None => {
                let h = maillages.add(mesh);
                let entite = commandes
                    .spawn((
                        Name::new("Eau sur le pont"),
                        Mesh3d(h.clone()),
                        MeshMaterial3d(materiau.clone()),
                        Transform::IDENTITY,
                        NotShadowCaster,
                        bevy::camera::visibility::NoFrustumCulling,
                        ChildOf(e),
                    ))
                    .id();
                commandes.entity(e).insert(NappePont { maillage: h, entite });
            }
        }
    }
}

/// Maillage des chutes d'eau d'un navire (enfant du navire, repère du navire).
#[derive(Component)]
struct ChutesPont {
    maillage: Handle<Mesh>,
}

/// Matériau commun des chutes d'eau.
#[derive(Resource)]
struct MateriauChutes(Handle<StandardMaterial>);

/// Texture d'écume (filaments, répétable), partagée par le sillage et les chutes d'eau.
#[derive(Resource)]
struct TextureEcume(Handle<Image>);

/// Vitesse (m/s) à laquelle les filaments d'écume défilent le long des chutes.
const DEFILEMENT_CHUTES: f32 = 2.2;
/// Longueur (m) d'une répétition de la texture le long d'une chute.
const MOTIF_CHUTES_M: f32 = 1.4;

/// Gerbes (bouffées par seconde) pour une lame pleine d'un mètre qui passe le pavois.
const GERBES_PAR_S: f32 = 22.0;
/// Éclaboussures (bouffées par seconde) au pied d'un filet plein.
const ECLABOUSSURES_PAR_S: f32 = 5.0;

/// Nombre pseudo-aléatoire dans `[0, 1)` (xorshift).
fn hasard(etat: &mut u32) -> f32 {
    let mut x = (*etat).max(1);
    x ^= x << 13;
    x ^= x >> 17;
    x ^= x << 5;
    *etat = x;
    (x >> 8) as f32 / 16_777_216.0
}

/// Chutes d'eau (voir [`crate::chutes`]) : la lame verte qui passe le pavois et les filets des sabords de décharge,
/// en rubans translucides plus blancs en bas (l'eau s'aère en tombant) ; une gerbe d'embruns (`mcf_meteo`) jaillit
/// du pavois quand la vague embarque, et le pied des filets éclabousse la mer.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn dessiner_chutes(
    mut commandes: Commands,
    temps: Res<Time>,
    navires: Query<(
        Entity,
        &crate::eau_pont::EauPont,
        &GlobalTransform,
        Option<&Mouvement>,
        Option<&mcf_meteo::CoqueEtanche>,
        Option<&ChutesPont>,
    )>,
    mut maillages: ResMut<Assets<Mesh>>,
    mut materiaux: ResMut<Assets<StandardMaterial>>,
    materiau: Option<Res<MateriauChutes>>,
    texture: Option<Res<TextureEcume>>,
    mut embruns: Option<ResMut<mcf_meteo::Embruns>>,
    reglages_embruns: Option<Res<mcf_meteo::ReglagesEmbruns>>,
    mut alea: Local<u32>,
) {
    let materiau = match materiau {
        Some(m) => m.0.clone(),
        None => {
            let Some(texture) = texture else { return };
            let m = materiaux.add(StandardMaterial {
                base_color: Color::WHITE,
                base_color_texture: Some(texture.0.clone()),
                perceptual_roughness: 0.12,
                reflectance: 0.4,
                alpha_mode: AlphaMode::Blend,
                double_sided: true,
                cull_mode: None,
                ..default()
            });
            commandes.insert_resource(MateriauChutes(m.clone()));
            m
        }
    };
    let dt = temps.delta_secs();
    // Les filaments d'écume coulent vers le bas (dans les UV : le matériau, partagé, ne change jamais).
    let defile = (temps.elapsed_secs_wrapped() * DEFILEMENT_CHUTES / MOTIF_CHUTES_M).fract();
    let taille_embruns = reglages_embruns.as_ref().map_or(0.42, |r| r.taille);
    for (e, eau, gt, mouvement, coque, chutes) in &navires {
        let rotation = gt.to_scale_rotation_translation().1;
        let haut = rotation.inverse() * Vec3::Y;
        let lames = crate::chutes::lames(eau, haut, coque.map(|c| c.0.as_ref()));
        let mut positions = Vec::new();
        let mut normales = Vec::new();
        let mut couleurs = Vec::new();
        let mut uvs = Vec::new();
        let mut indices: Vec<u32> = Vec::new();
        for l in &lames {
            let n = l.points.len();
            if n < 2 {
                continue;
            }
            let base = positions.len() as u32;
            let mut parcouru = 0.0;
            for (k, p) in l.points.iter().enumerate() {
                if k > 0 {
                    parcouru += p.distance(l.points[k - 1]);
                }
                let s = k as f32 / (n - 1) as f32;
                let tangente =
                    (l.points[(k + 1).min(n - 1)] - l.points[k.saturating_sub(1)]).normalize_or(Vec3::NEG_Y);
                let normale = tangente.cross(Vec3::X).normalize_or(Vec3::Z);
                // La nappe s'élargit et s'aère en tombant : plus blanche, plus mince, effilée au bout.
                let demi = l.largeur * 0.5 * (1.0 + 0.35 * s);
                // Une lame qui passe le pavois est d'abord verte (eau pleine) ; un filet sort déjà blanc du sabord.
                let blanc = if l.vers_la_mer {
                    0.75 + 0.2 * s
                } else {
                    0.25 + 0.65 * s
                } * (0.7 + 0.3 * l.force);
                let rgb = Vec3::new(0.10, 0.22, 0.24).lerp(Vec3::splat(0.95), blanc);
                let alpha = (0.5 + 0.5 * l.force) * (1.0 - 0.3 * s) * (1.0 - s * s * s * s);
                // Le filet naît du sabord : départ fondu (sinon son bord haut, droit, fait un panneau).
                let alpha = if l.vers_la_mer {
                    let t = (s / 0.25).clamp(0.0, 1.0);
                    alpha * t * t * (3.0 - 2.0 * t)
                } else {
                    alpha
                };
                // Un filet est effilé sur ses bords ; les lames du pavois, jointives, sont pleines sur toute leur
                // largeur (sinon une vague qui passe sur 5 m fait des dents de scie).
                let bord = if l.vers_la_mer { alpha * 0.3 } else { alpha };
                for (cote, a) in [(-1.0, bord), (0.0, alpha), (1.0, bord)] {
                    positions.push((*p + Vec3::X * demi * cote).to_array());
                    normales.push(normale.to_array());
                    couleurs.push([rgb.x, rgb.y, rgb.z, a]);
                    uvs.push([
                        (cote + 1.0) * 0.5 * l.largeur / MOTIF_CHUTES_M,
                        parcouru / MOTIF_CHUTES_M - defile,
                    ]);
                }
            }
            for k in 0..(n as u32 - 1) {
                for j in 0..2 {
                    let a = base + k * 3 + j;
                    let (b, c, d) = (a + 1, a + 3, a + 4);
                    indices.extend_from_slice(&[a, c, b, b, c, d]);
                }
            }
            // Embruns : gerbe au pavois, éclaboussure au pied des filets.
            let Some(embruns) = embruns.as_mut() else {
                continue;
            };
            let (debut, fin) = (l.points[0], l.points[n - 1]);
            let (par_s, origine) = if l.vers_la_mer {
                (ECLABOUSSURES_PAR_S * l.force * l.largeur, fin)
            } else {
                (GERBES_PAR_S * l.force * l.largeur, debut)
            };
            let vers = (l.points[1] - debut).with_y(0.0).normalize_or(Vec3::ZERO);
            let vitesse_navire = mouvement.map_or(Vec3::ZERO, |m| m.vitesse);
            let mut attendues = par_s * dt;
            while attendues > 0.0 && hasard(&mut alea) < attendues {
                attendues -= 1.0;
                let (a, b, c, g) = (
                    hasard(&mut alea),
                    hasard(&mut alea),
                    hasard(&mut alea),
                    hasard(&mut alea),
                );
                let le_long = Vec3::X * (a - 0.5) * l.largeur;
                // Vitesse locale : la gerbe monte et part vers l'intérieur ; l'éclaboussure monte peu.
                let locale = if l.vers_la_mer {
                    haut * (0.8 + 1.2 * b) + vers * 0.6
                } else {
                    haut * (1.5 + 2.5 * b * l.force) + vers * (0.8 + 1.5 * c)
                };
                let echelle = if l.vers_la_mer { 0.4 } else { 0.7 + 0.5 * l.force };
                embruns.ajouter(mcf_meteo::embruns::Bouffee {
                    position: gt.transform_point(origine + le_long),
                    vitesse: vitesse_navire + rotation * locale,
                    age: 0.0,
                    vie: 0.4 + 0.5 * g,
                    taille: taille_embruns * echelle * (0.7 + 0.6 * a),
                    force: l.force * if l.vers_la_mer { 0.6 } else { 0.9 },
                    graine: g,
                });
            }
        }
        if indices.is_empty() {
            positions = vec![[0.0; 3]; 3];
            normales = vec![[0.0, 1.0, 0.0]; 3];
            couleurs = vec![[0.0; 4]; 3];
            uvs = vec![[0.0; 2]; 3];
            indices = vec![0, 1, 2];
        }
        let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
        mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
        mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, normales);
        mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, couleurs);
        mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uvs);
        mesh.insert_indices(Indices::U32(indices));
        match chutes {
            Some(c) => {
                if let Some(mut m) = maillages.get_mut(&c.maillage) {
                    *m = mesh;
                }
            }
            None => {
                let h = maillages.add(mesh);
                commandes.spawn((
                    Name::new("Chutes d'eau du pont"),
                    Mesh3d(h.clone()),
                    MeshMaterial3d(materiau.clone()),
                    Transform::IDENTITY,
                    NotShadowCaster,
                    bevy::camera::visibility::NoFrustumCulling,
                    ChildOf(e),
                ));
                commandes.entity(e).insert(ChutesPont { maillage: h });
            }
        }
    }
}

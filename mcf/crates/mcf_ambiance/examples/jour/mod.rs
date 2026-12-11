//! ScÃ¨nes de jour de `demo_ambiance` (C-2026-12-11-LUMIERE, Ã©tape 2) : soleil bas, rayons, brume.
//!
//! Direction artistique (Aroun, 2026-12-11) : l'environnement le plus rÃ©aliste possible, des vues de villes et de
//! paysages qui font plaisir Ã  voir. Les blocs (arbres, immeubles) sont des repÃ¨res de lumiÃ¨re, pas des modÃ¨les.
//!
//! - `aube` : lisiÃ¨re d'une forÃªt sur le versant nord d'une vallÃ©e est-ouest, lever du soleil (6Â°, est-sud-est).
//!   Rayons entre les troncs (air humide du sous-bois), nappes de brume au fond de la vallÃ©e, collines voilÃ©es.
//! - `ville` : vue large d'une ville depuis une colline, coucher du soleil (4Â°, ouest-sud-ouest). Brume de chaleur
//!   dorÃ©e, ombres des tours dans la brume, riviÃ¨re qui reflÃ¨te le ciel, montagnes derriÃ¨re.
//!
//! `--avant` : le ciel de l'Ã©diteur (atmosphÃ¨re de Bevy telle quelle, sans brume volumÃ©trique ni rayons) ; mÃªme
//! soleil, mÃªme camÃ©ra. RÃ©glages sans recompiler : `--soleil <hauteur>,<azimut>` (degrÃ©s, azimut depuis le nord),
//! `--aerosols <Ã—air pur>`, `--densite-brume <facteur>`, `--pas-brume <n>`, `--pose px,py,pz,vx,vy,vz`.

use super::{Args, Scene, bruit_valeur, tirage, transition};
use bevy::asset::RenderAssetUsages;
use bevy::light::atmosphere::ScatteringMedium;
use bevy::light::light_consts::lux;
use bevy::light::{
    Atmosphere, AtmosphereEnvironmentMapLight, CascadeShadowConfigBuilder, FogVolume, SunDisk, VolumetricFog,
    VolumetricLight,
};
use bevy::math::ops;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::pbr::AtmosphereSettings;
use bevy::prelude::*;
use mcf_ambiance::brume::{self, BrumeDerivante, ProfilBrume};

/// Soleil par dÃ©faut (hauteur, azimut en degrÃ©s) et aÃ©rosols (Ã— air pur) de chaque scÃ¨ne.
fn ciel_par_defaut(scene: Scene) -> (Vec2, f32) {
    match scene {
        // Lever Ã  l'est-sud-est, air humide du matin (visibilitÃ© â‰ˆ 35 km).
        Scene::Aube => (Vec2::new(6.0, 100.0), 25.0),
        // Coucher Ã  l'ouest-sud-ouest, brume de chaleur d'une ville (â‰ˆ 30 km ; 45 laissait l'image laiteuse).
        _ => (Vec2::new(4.0, 255.0), 30.0),
    }
}

/// VisÃ©e de chaque scÃ¨ne : azimut (depuis le nord), pente (degrÃ©s).
const VISEE_AUBE: (f32, f32) = (122.0, -6.0);
const VISEE_VILLE: (f32, f32) = (250.0, -8.0);

/// Point visÃ© depuis `depart`, Ã  l'azimut (depuis le nord, sens horaire) et Ã  la pente donnÃ©es, en degrÃ©s.
fn visee(depart: Vec3, azimut_deg: f32, pente_deg: f32) -> Vec3 {
    let (a, p) = (azimut_deg.to_radians(), pente_deg.to_radians());
    depart + 100.0 * Vec3::new(ops::sin(a) * ops::cos(p), ops::sin(p), -ops::cos(a) * ops::cos(p))
}

/// Pose et visÃ©e de chaque scÃ¨ne de jour (yeux d'un promeneur).
pub fn pose(scene: Scene) -> (Vec3, Vec3) {
    match scene {
        Scene::Aube => {
            let depart = Vec3::new(0.0, relief_aube(0.0, -260.0) + 1.7, -260.0);
            // Soleil en haut Ã  gauche derriÃ¨re les troncs, vallÃ©e brumeuse au centre et Ã  droite.
            (depart, visee(depart, VISEE_AUBE.0, VISEE_AUBE.1))
        }
        _ => {
            let depart = Vec3::new(90.0, relief_ville(90.0, -10.0) + 1.7, -10.0);
            (depart, visee(depart, VISEE_VILLE.0, VISEE_VILLE.1))
        }
    }
}

/// ClÃ©s du parcours de mesure : pan lent de part et d'autre de la visÃ©e, quelques mÃ¨tres de marche.
pub fn cles_parcours(scene: Scene) -> Vec<(f32, Vec3, Vec3)> {
    let (depart, _) = pose(scene);
    let (relief, (azimut, pente)): (fn(f32, f32) -> f32, (f32, f32)) = match scene {
        Scene::Aube => (relief_aube, VISEE_AUBE),
        _ => (relief_ville, VISEE_VILLE),
    };
    let pas = |dx: f32, dz: f32| {
        let (x, z) = (depart.x + dx, depart.z + dz);
        Vec3::new(x, relief(x, z) + 1.7, z)
    };
    let (milieu, fin) = (pas(5.0, 4.0), pas(-4.0, 6.0));
    vec![
        (0.0, depart, visee(depart, azimut, pente)),
        (0.5, milieu, visee(milieu, azimut - 25.0, pente + 2.0)),
        (1.0, fin, visee(fin, azimut + 20.0, pente)),
    ]
}

/// Composants de camÃ©ra des scÃ¨nes de jour : ciel physique, lumiÃ¨re du ciel, brume volumÃ©trique (sauf `--avant`).
pub fn camera_jour(camera: &mut EntityCommands, args: &Args) {
    camera.insert((
        Projection::Perspective(PerspectiveProjection {
            near: 0.1,
            far: 20_000.0,
            ..default()
        }),
        // 12 km au lieu de 32 : les tranches de la perspective aÃ©rienne passent de 1 km Ã  375 m (brume proche).
        AtmosphereSettings {
            aerial_view_lut_max_distance: 12_000.0,
            ..default()
        },
        AtmosphereEnvironmentMapLight::default(),
    ));
    if !args.avant {
        camera.insert(VolumetricFog {
            // PiÃ¨ge 2 de `mcf_ambiance::brume` : l'ambiante de Bevy est inutilisable dans une grande boÃ®te.
            ambient_intensity: 0.0,
            step_count: args.pas_brume,
            jitter: 0.0,
            ..default()
        });
    }
}

/// Ciel (atmosphÃ¨re) et soleil avec ses cascades d'ombre (`premiere`, `portee` en m).
fn ciel_et_soleil(
    commandes: &mut Commands,
    milieux: &mut Assets<ScatteringMedium>,
    args: &Args,
    premiere: f32,
    portee: f32,
) {
    commandes.insert_resource(GlobalAmbientLight::NONE);
    commandes.insert_resource(ClearColor(Color::BLACK));
    let (soleil, aerosols) = ciel_par_defaut(args.scene);
    let milieu = if args.avant {
        // Le ciel de l'Ã©diteur aujourd'hui.
        ScatteringMedium::earth(256, 256)
    } else {
        brume::milieu_terre(args.aerosols.unwrap_or(aerosols))
    };
    commandes.spawn((Name::new("AtmosphÃ¨re"), Atmosphere::earth(milieux.add(milieu))));
    let s = args.soleil.unwrap_or(soleil);
    let mut lumiere = commandes.spawn((
        Name::new("Soleil"),
        DirectionalLight {
            // Soleil hors atmosphÃ¨re : l'atmosphÃ¨re le filtre (jaune, orange, rouge quand il est bas).
            illuminance: lux::RAW_SUNLIGHT,
            shadow_maps_enabled: true,
            ..default()
        },
        SunDisk::EARTH,
        // PiÃ¨ge 3 de `mcf_ambiance::brume` : la brume n'est Ã©clairÃ©e que dans les cascades.
        CascadeShadowConfigBuilder {
            num_cascades: 4,
            first_cascade_far_bound: premiere,
            maximum_distance: portee,
            ..default()
        }
        .build(),
        Transform::from_rotation(brume::orientation_soleil(s.x, s.y)),
    ));
    if !args.avant {
        lumiere.insert(VolumetricLight);
    }
}

/// Nappe de brume : boÃ®te `echelle` (m) au `centre`, densitÃ© de base Ã— `--densite-brume`, lumiÃ¨re compensÃ©e
/// (piÃ¨ge 1 de `mcf_ambiance::brume`), dÃ©rive lente.
#[allow(clippy::too_many_arguments)]
fn nappe(
    commandes: &mut Commands,
    args: &Args,
    texture: &Handle<Image>,
    centre: Vec3,
    echelle: Vec3,
    rotation: Quat,
    densite: f32,
    derive: Vec2,
) {
    let mut volume = FogVolume {
        density_factor: densite * args.densite_brume,
        density_texture: Some(texture.clone()),
        // Gouttelettes d'eau : elles diffusent beaucoup, absorbent peu, surtout vers l'avant (contre-jour).
        absorption: 0.02,
        scattering: 0.30,
        scattering_asymmetry: 0.6,
        ..default()
    };
    volume.light_intensity = brume::compensation_lumiere(&volume, echelle, 0.5);
    commandes.spawn((
        Name::new("Brume"),
        volume,
        Transform {
            translation: centre,
            rotation,
            scale: echelle,
        },
        BrumeDerivante { vitesse: derive },
    ));
}

/// CoordonnÃ©es d'un axe de la grille du relief : `n` + 1 valeurs de `min` Ã  `max`, serrÃ©es autour de `centre`
/// (pas fin prÃ¨s de la camÃ©ra, large au loin).
fn axe(n: usize, min: f32, centre: f32, max: f32, puissance: f32) -> Vec<f32> {
    (0..=n)
        .map(|i| {
            let t = i as f32 / n as f32 * 2.0 - 1.0;
            let d = ops::powf(t.abs(), puissance);
            if t < 0.0 {
                centre - (centre - min) * d
            } else {
                centre + (max - centre) * d
            }
        })
        .collect()
}

/// Maillage du relief sur la grille `xs` Ã— `zs` : normales de la fonction (pas des facettes), couleur par sommet
/// (`couleur(x, h, z, normale)`, linÃ©aire).
fn maillage_relief(
    xs: &[f32],
    zs: &[f32],
    hauteur: impl Fn(f32, f32) -> f32,
    couleur: impl Fn(f32, f32, f32, Vec3) -> LinearRgba,
) -> Mesh {
    let (nx, nz) = (xs.len(), zs.len());
    let mut positions = Vec::with_capacity(nx * nz);
    let mut normales = Vec::with_capacity(nx * nz);
    let mut couleurs = Vec::with_capacity(nx * nz);
    let mut uvs = Vec::with_capacity(nx * nz);
    let e = 0.5;
    for &z in zs {
        for &x in xs {
            let h = hauteur(x, z);
            let n = Vec3::new(
                hauteur(x - e, z) - hauteur(x + e, z),
                2.0 * e,
                hauteur(x, z - e) - hauteur(x, z + e),
            )
            .normalize_or(Vec3::Y);
            positions.push([x, h, z]);
            normales.push(n.to_array());
            couleurs.push(couleur(x, h, z, n).to_f32_array());
            uvs.push([x / 8.0, z / 8.0]);
        }
    }
    let mut indices = Vec::with_capacity((nx - 1) * (nz - 1) * 6);
    for j in 0..nz - 1 {
        for i in 0..nx - 1 {
            let a = (j * nx + i) as u32;
            let (b, c) = (a + 1, a + nx as u32);
            // Sens direct vu du dessus : face vers +Y.
            indices.extend_from_slice(&[a, c, b, b, c, c + 1]);
        }
    }
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD)
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normales)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uvs)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, couleurs)
        .with_inserted_indices(Indices::U32(indices))
}

fn lin(r: f32, g: f32, b: f32) -> LinearRgba {
    Color::srgb(r, g, b).to_linear()
}

/// Sol : matÃ©riau blanc, la couleur vient des sommets.
fn materiau_sol(materiaux: &mut Assets<StandardMaterial>) -> Handle<StandardMaterial> {
    materiaux.add(StandardMaterial {
        base_color: Color::WHITE,
        perceptual_roughness: 0.92,
        ..default()
    })
}

/// Arbres en blocs (feuillus en grappes de boules, conifÃ¨res en cÃ´nes), maillages et matÃ©riaux partagÃ©s.
struct Foret {
    tronc: Handle<Mesh>,
    boule: Handle<Mesh>,
    cone: Handle<Mesh>,
    ecorce: Handle<StandardMaterial>,
    feuilles: [Handle<StandardMaterial>; 3],
    aiguilles: Handle<StandardMaterial>,
}

impl Foret {
    fn nouvelle(maillages: &mut Assets<Mesh>, materiaux: &mut Assets<StandardMaterial>) -> Self {
        let feuille = |m: &mut Assets<StandardMaterial>, r: f32, g: f32, b: f32| {
            m.add(StandardMaterial {
                base_color: Color::srgb(r, g, b),
                perceptual_roughness: 0.75,
                ..default()
            })
        };
        Self {
            tronc: maillages.add(Cylinder::new(1.0, 1.0)),
            boule: maillages.add(
                Sphere::new(1.0)
                    .mesh()
                    .ico(2)
                    .unwrap_or_else(|_| Sphere::new(1.0).mesh().build()),
            ),
            cone: maillages.add(Cone {
                radius: 1.0,
                height: 1.0,
            }),
            ecorce: materiaux.add(StandardMaterial {
                base_color: Color::srgb(0.20, 0.16, 0.12),
                perceptual_roughness: 0.9,
                ..default()
            }),
            feuilles: [
                feuille(materiaux, 0.17, 0.25, 0.08),
                feuille(materiaux, 0.22, 0.28, 0.10),
                feuille(materiaux, 0.14, 0.21, 0.09),
            ],
            aiguilles: feuille(materiaux, 0.09, 0.16, 0.09),
        }
    }

    /// Feuillu : tronc nu jusqu'Ã  mi-hauteur (le soleil bas passe dessous), houppier en 6 boules avec des trouÃ©es.
    fn feuillu(&self, commandes: &mut Commands, pied: Vec3, i: u32) {
        let hauteur = 11.0 + 6.0 * tirage(i, 51);
        let rayon = 0.2 + 0.12 * tirage(i, 52);
        commandes.spawn((
            Mesh3d(self.tronc.clone()),
            MeshMaterial3d(self.ecorce.clone()),
            Transform::from_translation(pied + Vec3::Y * (hauteur * 0.5 - 0.3))
                .with_scale(Vec3::new(rayon, hauteur, rayon)),
        ));
        for k in 0..6 {
            let n = i * 8 + k;
            let angle = tirage(n, 53) * core::f32::consts::TAU;
            let ecart = if k == 0 { 0.0 } else { 1.0 + 1.8 * tirage(n, 54) };
            let y = hauteur * (0.62 + 0.36 * tirage(n, 55));
            let r = 1.5 + 1.3 * tirage(n, 56);
            commandes.spawn((
                Mesh3d(self.boule.clone()),
                MeshMaterial3d(self.feuilles[((i + k) % 3) as usize].clone()),
                Transform::from_translation(
                    pied + Vec3::new(ecart * ops::cos(angle), y, ecart * ops::sin(angle)),
                )
                .with_scale(Vec3::new(r, r * 0.8, r)),
            ));
        }
    }

    /// ConifÃ¨re : court tronc, cÃ´ne (forÃªts lointaines, peu de triangles).
    fn conifere(&self, commandes: &mut Commands, pied: Vec3, i: u32) {
        let hauteur = 10.0 + 8.0 * tirage(i, 61);
        let rayon = hauteur * (0.2 + 0.06 * tirage(i, 62));
        commandes.spawn((
            Mesh3d(self.tronc.clone()),
            MeshMaterial3d(self.ecorce.clone()),
            Transform::from_translation(pied + Vec3::Y * hauteur * 0.12).with_scale(Vec3::new(
                0.3,
                hauteur * 0.3,
                0.3,
            )),
        ));
        commandes.spawn((
            Mesh3d(self.cone.clone()),
            MeshMaterial3d(self.aiguilles.clone()),
            Transform::from_translation(pied + Vec3::Y * (hauteur * 0.2 + hauteur * 0.4))
                .with_scale(Vec3::new(rayon, hauteur * 0.8, rayon)),
        ));
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Aube : lisiÃ¨re, vallÃ©e brumeuse
// ---------------------------------------------------------------------------------------------------------------

/// Relief de `aube` : vallÃ©e est-ouest (axe z = 0, fond plat Ã  âˆ’45 m), versants jusqu'Ã  â‰ˆ +20 m Ã  330 m de l'axe,
/// collines au-delÃ , vallÃ©e fermÃ©e loin Ã  l'est (le soleil se lÃ¨ve au-dessus) et Ã  l'ouest.
fn relief_aube(x: f32, z: f32) -> f32 {
    let versant = transition(60.0, 330.0, z.abs());
    let mut h = -45.0 + 65.0 * versant;
    // Ondulations des versants, pas du fond (la brume y reste posÃ©e Ã  plat).
    h += versant * 14.0 * (bruit_valeur(x, z, 160.0, 31) - 0.5);
    h += versant * 4.0 * (bruit_valeur(x, z, 45.0, 32) - 0.5);
    h += 120.0 * transition(500.0, 1800.0, z.abs()) * bruit_valeur(x, z, 700.0, 33);
    h += 140.0 * transition(4500.0, 7500.0, x);
    h += 100.0 * transition(600.0, 2500.0, -x);
    h
}

/// Couleur du sol de `aube` : prairie claire au fond, herbe des versants, terre sur les pentes fortes.
fn couleur_aube(_x: f32, h: f32, _z: f32, n: Vec3) -> LinearRgba {
    let prairie = lin(0.30, 0.34, 0.15);
    let herbe = lin(0.21, 0.28, 0.10);
    let terre = lin(0.30, 0.25, 0.17);
    let fond = transition(-30.0, -40.0, h);
    let pente = transition(0.25, 0.45, 1.0 - n.y);
    let c = herbe.mix(&prairie, fond);
    c.mix(&terre, pente)
}

pub fn scene_aube(
    mut commandes: Commands,
    mut maillages: ResMut<Assets<Mesh>>,
    mut materiaux: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
    mut milieux: ResMut<Assets<ScatteringMedium>>,
    args: Res<Args>,
) {
    // Cascades jusqu'Ã  2,8 km : elles couvrent les nappes de la vallÃ©e (sinon la brume y devient noire).
    ciel_et_soleil(&mut commandes, &mut milieux, &args, 25.0, 2_800.0);
    let (camera, _) = pose(Scene::Aube);
    let xs = axe(320, -3_000.0, 0.0, 9_000.0, 1.7);
    let zs = axe(240, -3_500.0, -260.0, 3_500.0, 1.7);
    let sol = materiau_sol(&mut materiaux);
    commandes.spawn((
        Name::new("Relief"),
        Mesh3d(maillages.add(maillage_relief(&xs, &zs, relief_aube, couleur_aube))),
        MeshMaterial3d(sol),
    ));

    let foret = Foret::nouvelle(&mut maillages, &mut materiaux);
    // ForÃªt de feuillus autour de la camÃ©ra (versant nord), clairiÃ¨re de 12 m, lisiÃ¨re clairsemÃ©e vers la vallÃ©e.
    let mut feuillus = 0;
    for i in 0..1_100 {
        let x = -180.0 + 400.0 * tirage(i, 21);
        let z = -430.0 + 290.0 * tirage(i, 22);
        let (dx, dz) = (x - camera.x, z - camera.z);
        if dx * dx + dz * dz < 12.0 * 12.0 {
            continue;
        }
        // LisiÃ¨re : moins d'arbres vers la vallÃ©e (z > âˆ’190), puis plus aucun.
        if tirage(i, 23) < transition(-210.0, -150.0, z) {
            continue;
        }
        // Couloir de la vue vers la vallÃ©e : quelques troncs seulement (ils dÃ©coupent les rayons).
        let axe_vue = dz - 0.29 * dx;
        if dx > 4.0 && axe_vue.abs() < 0.22 * dx + 5.0 && tirage(i, 24) < 0.8 {
            continue;
        }
        foret.feuillu(&mut commandes, Vec3::new(x, relief_aube(x, z) - 0.2, z), i);
        feuillus += 1;
    }
    // ForÃªts lointaines de conifÃ¨res : versant sud (face Ã  la camÃ©ra) et versant nord plus Ã  l'est.
    let mut coniferes = 0;
    for i in 0..2_200 {
        let (x, z) = if i % 3 == 0 {
            (300.0 + 2_400.0 * tirage(i, 25), -600.0 + 420.0 * tirage(i, 26))
        } else {
            (-800.0 + 3_400.0 * tirage(i, 25), 90.0 + 800.0 * tirage(i, 26))
        };
        let h = relief_aube(x, z);
        // Le fond de la vallÃ©e reste une prairie ; bosquets par taches (bruit).
        if h < -36.0 || bruit_valeur(x, z, 220.0, 27) < 0.42 {
            continue;
        }
        foret.conifere(&mut commandes, Vec3::new(x, h - 0.3, z), 10_000 + i);
        coniferes += 1;
    }
    info!("aube : {feuillus} feuillus, {coniferes} conifÃ¨res");

    if args.avant {
        return;
    }
    // Air humide du sous-bois : boÃ®te inclinÃ©e comme le versant (â‰ˆ 11Â°), rayons entre les troncs.
    let air = brume::texture_densite(&mut images, &ProfilBrume::air_humide());
    let pente = ops::atan((relief_aube(40.0, -390.0) - relief_aube(40.0, -130.0)) / 260.0);
    nappe(
        &mut commandes,
        &args,
        &air,
        Vec3::new(40.0, relief_aube(40.0, -260.0) + 10.0, -260.0),
        Vec3::new(340.0, 34.0, 280.0),
        Quat::from_rotation_x(pente),
        0.04,
        Vec2::new(0.004, 0.0),
    );
    // Brume de vallÃ©e : 4 boÃ®tes de 600 m (une seule boÃ®te de 2,4 km serait noire, piÃ¨ge 1), mÃªme texture
    // pÃ©riodique : raccord sans couture. Au soleil : la vallÃ©e est ouverte vers l'est.
    let vallee = brume::texture_densite(&mut images, &ProfilBrume::vallee());
    for k in 0..4 {
        nappe(
            &mut commandes,
            &args,
            &vallee,
            Vec3::new(300.0 + 600.0 * k as f32, -33.0, 0.0),
            Vec3::new(600.0, 30.0, 400.0),
            Quat::IDENTITY,
            0.012,
            Vec2::new(0.002, 0.0005),
        );
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Ville : coucher du soleil, vue large
// ---------------------------------------------------------------------------------------------------------------

/// Centre-ville (tours) et emprise de la ville.
const CENTRE_VILLE: Vec2 = Vec2::new(-1_450.0, 200.0);
/// RiviÃ¨re : axe z, demi-largeur (m).
const RIVIERE: (f32, f32) = (475.0, 42.0);

/// Relief de `ville` : plaine de la ville Ã  0 m, colline de la camÃ©ra Ã  l'est, riviÃ¨re, montagnes loin Ã  l'ouest.
fn relief_ville(x: f32, z: f32) -> f32 {
    // Promontoire de la camÃ©ra (150 m, plateau puis pente raide vers la ville) : vue plongeante au-dessus de la
    // couche de brume. La camÃ©ra se tient au rebord ouest du plateau.
    let (cx, cz) = (x - 300.0, z + 40.0);
    let mut h = 150.0 * (1.0 - transition(150.0, 420.0, ops::sqrt(cx * cx + cz * cz)));
    let hors_ville = transition(2_900.0, 3_600.0, -x).max(transition(1_500.0, 2_200.0, z.abs()));
    h += (0.3 + 0.7 * hors_ville) * 6.0 * (bruit_valeur(x, z, 260.0, 41) - 0.5);
    h += 520.0 * transition(6_500.0, 11_000.0, -x) * (0.55 + 0.45 * bruit_valeur(x, z, 1_800.0, 42));
    // Lit de la riviÃ¨re sous l'eau (eau Ã  âˆ’0,6 m).
    h -= 3.0 * (1.0 - transition(RIVIERE.1 - 8.0, RIVIERE.1 + 6.0, (z - RIVIERE.0).abs()));
    h
}

fn couleur_ville(x: f32, h: f32, z: f32, n: Vec3) -> LinearRgba {
    let herbe = lin(0.24, 0.28, 0.12);
    let ville = lin(0.33, 0.32, 0.30);
    let parc = lin(0.20, 0.27, 0.11);
    let roche = lin(0.36, 0.33, 0.30);
    let en_ville = (1.0 - transition(-380.0, -250.0, x))
        * (1.0 - transition(2_700.0, 2_900.0, -x))
        * (1.0 - transition(1_300.0, 1_500.0, z.abs()));
    let mut c = herbe.mix(&ville, en_ville);
    if en_ville > 0.5 && bruit_valeur(x, z, 140.0, 43) > 0.78 {
        c = parc;
    }
    let rocheux = transition(120.0, 260.0, h).max(transition(0.35, 0.55, 1.0 - n.y));
    c.mix(&roche, rocheux)
}

pub fn scene_ville(
    mut commandes: Commands,
    mut maillages: ResMut<Assets<Mesh>>,
    mut materiaux: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
    mut milieux: ResMut<Assets<ScatteringMedium>>,
    args: Res<Args>,
) {
    ciel_et_soleil(&mut commandes, &mut milieux, &args, 120.0, 3_500.0);
    let (camera, _) = pose(Scene::Ville);
    let xs = axe(320, -16_000.0, -1_000.0, 4_000.0, 1.6);
    let zs = axe(260, -7_000.0, 0.0, 7_000.0, 1.6);
    let sol = materiau_sol(&mut materiaux);
    commandes.spawn((
        Name::new("Relief"),
        Mesh3d(maillages.add(maillage_relief(&xs, &zs, relief_ville, couleur_ville))),
        MeshMaterial3d(sol),
    ));
    // RiviÃ¨re : eau sombre presque lisse, elle reflÃ¨te le ciel du couchant.
    commandes.spawn((
        Name::new("RiviÃ¨re"),
        Mesh3d(maillages.add(Plane3d::default().mesh().size(20_000.0, 2.0 * RIVIERE.1 + 20.0))),
        MeshMaterial3d(materiaux.add(StandardMaterial {
            base_color: Color::srgb(0.03, 0.045, 0.05),
            perceptual_roughness: 0.05,
            ..default()
        })),
        Transform::from_xyz(-6_000.0, -0.6, RIVIERE.0),
    ));

    // FaÃ§ades : pierre, brique, bÃ©ton, enduit clair, sombre ; tours en verre.
    let facade = |m: &mut Assets<StandardMaterial>, r: f32, g: f32, b: f32| {
        m.add(StandardMaterial {
            base_color: Color::srgb(r, g, b),
            perceptual_roughness: 0.85,
            ..default()
        })
    };
    let facades = [
        facade(&mut materiaux, 0.62, 0.54, 0.42),
        facade(&mut materiaux, 0.50, 0.26, 0.18),
        facade(&mut materiaux, 0.46, 0.46, 0.44),
        facade(&mut materiaux, 0.74, 0.71, 0.65),
        facade(&mut materiaux, 0.24, 0.24, 0.26),
    ];
    let verre = materiaux.add(StandardMaterial {
        base_color: Color::srgb(0.07, 0.09, 0.11),
        perceptual_roughness: 0.08,
        ..default()
    });
    let boite = maillages.add(Cuboid::new(1.0, 1.0, 1.0));
    let mut immeubles = 0;
    let (pas, rue) = (85.0, 15.0);
    let mut bloc = 0u32;
    let mut bx = -2_700.0;
    while bx < -380.0 {
        let mut bz = -1_300.0;
        while bz < 1_400.0 {
            bloc += 1;
            let centre_bloc = Vec2::new(bx + pas * 0.5, bz + pas * 0.5);
            bz += pas;
            // RiviÃ¨re et parcs : pas d'immeuble.
            if (centre_bloc.y - RIVIERE.0).abs() < RIVIERE.1 + pas * 0.5 + 5.0
                || bruit_valeur(centre_bloc.x, centre_bloc.y, 140.0, 43) > 0.78
            {
                continue;
            }
            let pres_du_centre = 1.0 - transition(150.0, 700.0, centre_bloc.distance(CENTRE_VILLE));
            let cote = (pas - rue) * 0.5;
            for lot in 0..4u32 {
                let n = bloc * 4 + lot;
                if tirage(n, 71) < 0.12 {
                    continue;
                }
                let (lx, lz) = ((lot % 2) as f32 - 0.5, (lot / 2) as f32 - 0.5);
                let largeur = cote * (0.75 + 0.22 * tirage(n, 72));
                let profondeur = cote * (0.75 + 0.22 * tirage(n, 73));
                let tour = tirage(n, 74) < 0.08 + 0.45 * pres_du_centre;
                let hauteur = if tour {
                    45.0 + 160.0 * pres_du_centre * (0.4 + 0.6 * tirage(n, 75))
                } else {
                    9.0 + 22.0 * tirage(n, 76) + 18.0 * pres_du_centre
                };
                let (x, z) = (centre_bloc.x + lx * cote, centre_bloc.y + lz * cote);
                let base = relief_ville(x, z) - 1.5;
                let materiau = if tour && hauteur > 70.0 {
                    verre.clone()
                } else {
                    facades[(tirage(n, 77) * facades.len() as f32) as usize % facades.len()].clone()
                };
                commandes.spawn((
                    Mesh3d(boite.clone()),
                    MeshMaterial3d(materiau),
                    Transform::from_xyz(x, base + hauteur * 0.5, z).with_scale(Vec3::new(
                        largeur,
                        hauteur + 1.5,
                        profondeur,
                    )),
                ));
                immeubles += 1;
            }
        }
        bx += pas;
    }
    // Quelques feuillus sur la colline : premier plan.
    let foret = Foret::nouvelle(&mut maillages, &mut materiaux);
    let mut arbres = 0;
    for i in 0..160 {
        let x = -120.0 + 420.0 * tirage(i, 81);
        let z = -320.0 + 600.0 * tirage(i, 82);
        let (dx, dz) = (x - camera.x, z - camera.z);
        // Ni sur la camÃ©ra ni dans le champ vers la ville (ouest) : seulement les cÃ´tÃ©s.
        if dx * dx + dz * dz < 25.0 * 25.0 || (dx < 0.0 && (dz - 0.42 * -dx).abs() < 0.6 * -dx + 20.0) {
            continue;
        }
        foret.feuillu(
            &mut commandes,
            Vec3::new(x, relief_ville(x, z) - 0.2, z),
            20_000 + i,
        );
        arbres += 1;
    }
    info!("ville : {immeubles} immeubles, {arbres} arbres");

    if args.avant {
        return;
    }
    // Brume de chaleur sur la ville : 2 Ã— 2 boÃ®tes de 1,3 km (une seule serait noire, piÃ¨ge 1), 100 m de haut :
    // les tours la percent, leurs ombres y tracent des rayons.
    let air = brume::texture_densite(&mut images, &ProfilBrume::air_humide());
    for (i, j) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
        nappe(
            &mut commandes,
            &args,
            &air,
            Vec3::new(
                -2_550.0 + 1_300.0 * i as f32 + 650.0,
                45.0,
                -1_400.0 + 1_400.0 * j as f32 + 700.0,
            ),
            Vec3::new(1_300.0, 100.0, 1_400.0),
            Quat::IDENTITY,
            0.003,
            Vec2::new(0.0006, 0.0),
        );
    }
}

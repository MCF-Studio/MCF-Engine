//! Ciel étoilé du cycle jour / nuit, lot 3c (`mcf/docs/ambiance.md` § Étape 3).
//!
//! Calcul pur (sans feature `rendu`) :
//! - [`etoile`] : la n-ième étoile d'un ciel tiré d'une graine (direction, éclat, teinte). Déterministe : même
//!   graine = même ciel sur toutes les machines. Les étoiles sont tirées au hasard, pas un catalogue réel.
//! - [`rotation_ciel`] : rotation du ciel autour du pôle céleste selon le temps sidéral ([`super::temps_sideral`]).
//!   Une étoile se lève à l'est, culmine au méridien et se couche à l'ouest, comme le soleil, avec un tour de plus
//!   par an.
//! - [`visibilite_etoiles`] : part visible des étoiles (0 le jour, 1 la nuit noire ; la pleine lune en cache une
//!   partie).
//! - [`ciel_degage`] : part du ciel dégagée selon la météo (0 sous la pluie ou un ciel couvert). Elle multiplie la
//!   visibilité des étoiles et l'éclat du disque de la lune (`mcf/docs/ambiance.md` § « Étape 5, partie 2d »).
//!
//! Rendu (feature `rendu`) : poser [`EtoilesDuCycle`] sur une entité (une seule suffit). Le moteur lui donne le
//! maillage et le matériau. Chaque étoile est un petit quad dessiné **à l'infini** (profondeur 0 du Z inversé) :
//! elle n'apparaît que sur le ciel, jamais devant le décor, et la caméra ne l'atteint jamais. Le shader efface les
//! étoiles près de l'horizon et dessous (air plus épais), garde au moins un pixel et demi par étoile et les fait
//! scintiller. Coût : un seul appel de dessin, masqué le jour (`Visibility::Hidden`). Pas de matériau modifié à
//! chaque image : la visibilité passe par le `MeshTag` (0 à 1 000), la rotation par le `Transform`.
//! Nuages : le ciel étoilé passe avant la composition des nuages de `mcf_meteo`
//! (`mcf_meteo::nuages::DISTANCE_TRI_NUAGES`) ; leur transmittance le masque pixel par pixel (étoiles visibles dans
//! les trous seulement). Avec une ressource `mcf_meteo::EtatMeteo`, [`ciel_degage`] voile en plus tout le ciel
//! étoilé et le `SunDisk` des [`super::rendu::LuneDuCycle`] (`DISQUE_LUNE.intensity × ciel_degage`).

use bevy::math::ops;
use bevy::math::{DMat3, DQuat, DVec3};
use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use super::lumiere::eclat_relatif_lune;
use super::{EtatCycle, HeureDuMonde, ReglagesCycle, finie_ou, temps_sideral};
use crate::melange;

/// Nombre maximal d'étoiles (4 sommets chacune) accepté par le fichier d'ambiance.
pub const NOMBRE_MAX: u32 = 20_000;

/// Réglages du ciel étoilé : section `etoiles` du fichier d'ambiance ([`crate::fichier`]).
#[derive(Resource, Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReglagesEtoiles {
    /// Nombre d'étoiles sur toute la sphère (la moitié est sous l'horizon), dans [0, [`NOMBRE_MAX`]].
    pub nombre: u32,
    /// Graine du tirage : deux graines donnent deux ciels différents.
    pub graine: u32,
    /// Diamètre apparent d'une étoile moyenne en degrés, dans [0,005, 1]. Le shader garde au moins 1,5 pixel.
    pub taille_deg: f32,
    /// Luminance affichée de l'étoile la plus brillante, dans [0, 100]. Valeur écrite après l'exposition (une
    /// étoile garde le même éclat à l'écran quelle que soit l'exposition de la nuit).
    pub eclat: f32,
    /// Amplitude du scintillement, dans [0, 1] (plus fort près de l'horizon).
    pub scintillement: f32,
    /// Hauteur du soleil (degrés) où les premières étoiles apparaissent, dans [−90, 90].
    pub hauteur_soleil_apparition_deg: f32,
    /// Hauteur du soleil (degrés) où toutes les étoiles sont visibles (nuit astronomique : −18 ; défaut −14),
    /// dans [−90, 90], plus basse que l'apparition.
    pub hauteur_soleil_pleine_deg: f32,
    /// Part des étoiles cachée par une pleine lune levée, dans [0, 1].
    pub attenuation_pleine_lune: f32,
}

impl Default for ReglagesEtoiles {
    /// 4 000 étoiles, points de 0,08°, apparition au soleil à −4°, ciel plein à −14°.
    fn default() -> Self {
        Self {
            nombre: 4_000,
            graine: 1,
            taille_deg: 0.08,
            eclat: 2.0,
            scintillement: 0.3,
            hauteur_soleil_apparition_deg: -4.0,
            hauteur_soleil_pleine_deg: -14.0,
            attenuation_pleine_lune: 0.6,
        }
    }
}

/// Une étoile du ciel.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Etoile {
    /// Direction unitaire dans le repère du ciel (équatorial) : Y = pôle céleste nord. [`rotation_ciel`] la passe
    /// dans le repère MCF.
    pub direction: Vec3,
    /// Éclat relatif dans [0,06, 1] : beaucoup d'étoiles faibles, peu de brillantes.
    pub eclat: f32,
    /// Teinte linéaire (blanche, bleutée ou chaude), chaque composante dans [0, 1].
    pub teinte: [f32; 3],
}

/// Tirage uniforme dans [0, 1) depuis un mélange 64 bits (24 bits de mantisse).
fn uniforme(x: u64) -> f32 {
    (x >> 40) as f32 / (1u64 << 24) as f32
}

/// `n`-ième étoile du ciel de graine `graine`. Directions uniformes sur la sphère.
pub fn etoile(n: u32, graine: u32) -> Etoile {
    let base = melange(u64::from(graine) << 32 | u64::from(n));
    let tirages = [
        base,
        melange(base),
        melange(base ^ 0xA5A5),
        melange(base ^ 0x5A5A_0000),
    ];
    let [y, angle, eclat, teinte] = tirages.map(uniforme);
    let y = 2.0 * y - 1.0;
    let r = (1.0 - y * y).max(0.0).sqrt();
    let angle = core::f32::consts::TAU * angle;
    let direction = Vec3::new(r * ops::cos(angle), y, -r * ops::sin(angle));
    // Puissance 6 : la moitié des étoiles sous 0,07, une sur cent au-dessus de 0,94.
    let eclat = 0.06 + 0.94 * eclat * eclat * eclat * eclat * eclat * eclat;
    let teinte = if teinte < 0.15 {
        [0.78, 0.86, 1.0]
    } else if teinte < 0.30 {
        [1.0, 0.85, 0.68]
    } else {
        [1.0, 1.0, 1.0]
    };
    Etoile {
        direction,
        eclat,
        teinte,
    }
}

/// Rotation du repère du ciel (Y = pôle céleste nord, voir [`Etoile::direction`]) vers le repère MCF (Y en haut,
/// nord = −Z, est = +X) à l'heure donnée. Une étoile d'ascension droite α et de déclinaison δ a pour direction
/// locale `(cos δ cos α, sin δ, −cos δ sin α)`.
pub fn rotation_ciel(heure: &HeureDuMonde, reglages: &ReglagesCycle) -> Quat {
    let theta = temps_sideral(heure, reglages);
    let lat = reglages.latitude();
    // Pôle céleste nord (hauteur = latitude, au nord), point de l'équateur au méridien, ouest.
    let pole = DVec3::new(0.0, lat.sin(), -lat.cos());
    let meridien = DVec3::new(0.0, lat.cos(), lat.sin());
    let ouest = DVec3::NEG_X;
    let x = theta.cos() * meridien + theta.sin() * ouest;
    let z = theta.cos() * ouest - theta.sin() * meridien;
    DQuat::from_mat3(&DMat3::from_cols(x, pole, z)).as_quat()
}

fn lisse(bas: f32, haut: f32, x: f32) -> f32 {
    if !x.is_finite() {
        return 0.0;
    }
    if haut <= bas {
        return if x >= haut { 1.0 } else { 0.0 };
    }
    let t = ((x - bas) / (haut - bas)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Part visible des étoiles dans [0, 1] : 0 quand le soleil est au-dessus de
/// [`ReglagesEtoiles::hauteur_soleil_apparition_deg`], 1 sous [`ReglagesEtoiles::hauteur_soleil_pleine_deg`] ;
/// une lune levée en efface une partie selon son éclat ([`eclat_relatif_lune`]).
pub fn visibilite_etoiles(etat: &EtatCycle, reglages: &ReglagesEtoiles) -> f32 {
    let apparition = finie_ou(reglages.hauteur_soleil_apparition_deg, -4.0);
    let pleine = finie_ou(reglages.hauteur_soleil_pleine_deg, -14.0).min(apparition);
    let nuit = 1.0 - lisse(pleine, apparition, etat.soleil.hauteur_deg);
    let lune = eclat_relatif_lune(etat.phase_lune) * lisse(-2.0, 5.0, etat.lune.hauteur_deg);
    let attenuation = finie_ou(reglages.attenuation_pleine_lune, 0.0).clamp(0.0, 1.0);
    (nuit * (1.0 - attenuation * lune)).clamp(0.0, 1.0)
}

/// Part du ciel dégagée dans [0, 1] selon la couverture nuageuse et les précipitations (chacune dans [0, 1]) :
/// 1 sous 0,5 de couverture, 0 à partir de 0,85 (ciel couvert) ou dès que les précipitations passent 0,1 (pluie,
/// neige). Entre les deux, les trous des nuages laissent passer une partie des étoiles et de la lune.
pub fn ciel_degage(couverture: f32, precipitations: f32) -> f32 {
    ((1.0 - lisse(0.5, 0.85, couverture)) * (1.0 - lisse(0.0, 0.1, precipitations))).clamp(0.0, 1.0)
}

/// Code de la visibilité dans le `MeshTag` (0 à 1 000).
pub fn code_visibilite(visibilite: f32) -> u32 {
    if visibilite.is_finite() {
        (visibilite.clamp(0.0, 1.0) * 1000.0).round() as u32
    } else {
        0
    }
}

#[cfg(feature = "rendu")]
pub use rendu::{EtoilesDuCycle, MateriauEtoiles, maillage_etoiles};

#[cfg(feature = "rendu")]
pub(crate) fn construire(app: &mut App) {
    rendu::construire(app);
}

#[cfg(feature = "rendu")]
mod rendu {
    use super::*;
    use bevy::asset::{RenderAssetUsages, embedded_asset, embedded_path};
    use bevy::camera::visibility::NoFrustumCulling;
    use bevy::light::{NotShadowCaster, NotShadowReceiver, SunDisk};
    use bevy::mesh::{Indices, MeshTag, MeshVertexBufferLayoutRef, PrimitiveTopology};
    use bevy::pbr::{MaterialPipeline, MaterialPipelineKey};
    use bevy::render::render_resource::{
        AsBindGroup, RenderPipelineDescriptor, ShaderType, SpecializedMeshPipelineError,
    };
    use bevy::shader::ShaderRef;
    use bevy::transform::TransformSystems;
    use mcf_meteo::EtatMeteo;

    use super::super::rendu::{DISQUE_LUNE, LuneDuCycle};

    /// [`ciel_degage`] de l'état météo ; 1 sans météo.
    fn degage(meteo: Option<&EtatMeteo>) -> f32 {
        meteo.map_or(1.0, |m| ciel_degage(m.couverture_nuageuse, m.precipitations))
    }

    /// Marque l'entité du ciel étoilé. Le moteur y ajoute le maillage, le matériau et le `MeshTag`, puis règle sa
    /// rotation et sa visibilité selon [`HeureDuMonde`]. Sans cette ressource, le ciel reste masqué.
    #[derive(Component, Debug, Default, Clone, Copy)]
    #[require(Transform, Visibility::Hidden)]
    pub struct EtoilesDuCycle;

    #[derive(Clone, Copy, Debug, PartialEq, ShaderType)]
    pub(super) struct UniformesEtoiles {
        /// Demi-taille angulaire d'une étoile moyenne (radians).
        demi_taille: f32,
        /// Luminance de l'étoile la plus brillante.
        eclat: f32,
        /// Amplitude du scintillement.
        scintillement: f32,
        _remplissage: f32,
    }

    /// Matériau du ciel étoilé (shader `etoiles.wesl`).
    #[derive(Asset, TypePath, AsBindGroup, Clone, Debug)]
    pub struct MateriauEtoiles {
        #[uniform(0)]
        uniformes: UniformesEtoiles,
    }

    impl MateriauEtoiles {
        fn depuis(reglages: &ReglagesEtoiles) -> Self {
            let borne = |v: f32, min: f32, max: f32, defaut: f32| {
                if v.is_finite() { v.clamp(min, max) } else { defaut }
            };
            Self {
                uniformes: UniformesEtoiles {
                    demi_taille: 0.5 * borne(reglages.taille_deg, 0.005, 1.0, 0.08).to_radians(),
                    eclat: borne(reglages.eclat, 0.0, 100.0, 2.0),
                    scintillement: borne(reglages.scintillement, 0.0, 1.0, 0.0),
                    _remplissage: 0.0,
                },
            }
        }
    }

    impl Material for MateriauEtoiles {
        fn vertex_shader() -> ShaderRef {
            chemin_shader()
        }

        fn fragment_shader() -> ShaderRef {
            chemin_shader()
        }

        fn alpha_mode(&self) -> AlphaMode {
            // Sortie d'opacité nulle : la couleur s'ajoute au ciel.
            AlphaMode::Premultiplied
        }

        fn depth_bias(&self) -> f32 {
            // Tri des objets transparents : le ciel étoilé passe en premier (le plus loin), avant la composition
            // des nuages (`mcf_meteo::nuages::DISTANCE_TRI_NUAGES`, −1e8) qui le masque, le verre par-dessus.
            -1.0e9
        }

        fn enable_prepass() -> bool {
            false
        }

        fn enable_shadows() -> bool {
            false
        }

        fn specialize(
            _pipeline: &MaterialPipeline,
            descriptor: &mut RenderPipelineDescriptor,
            layout: &MeshVertexBufferLayoutRef,
            _key: MaterialPipelineKey<Self>,
        ) -> Result<(), SpecializedMeshPipelineError> {
            descriptor.vertex.buffers = vec![layout.0.get_layout(&[
                Mesh::ATTRIBUTE_POSITION.at_shader_location(0),
                Mesh::ATTRIBUTE_UV_0.at_shader_location(1),
                Mesh::ATTRIBUTE_COLOR.at_shader_location(2),
            ])?];
            descriptor.primitive.cull_mode = None;
            Ok(())
        }
    }

    fn chemin_shader() -> ShaderRef {
        ShaderRef::Path(
            bevy::asset::AssetPath::from_path_buf(embedded_path!("etoiles.wesl")).with_source("embedded"),
        )
    }

    const COINS: [[f32; 2]; 4] = [[-1.0, -1.0], [1.0, -1.0], [-1.0, 1.0], [1.0, 1.0]];

    /// Maillage du ciel : 4 sommets par étoile (position = direction dans le repère du ciel, uv = coin du quad,
    /// couleur = teinte et éclat). Le shader déplie le quad autour de la direction.
    pub fn maillage_etoiles(reglages: &ReglagesEtoiles) -> Mesh {
        let n = reglages.nombre.min(NOMBRE_MAX);
        let capacite = n as usize * 4;
        let mut positions = Vec::with_capacity(capacite);
        let mut coins = Vec::with_capacity(capacite);
        let mut couleurs = Vec::with_capacity(capacite);
        let mut indices = Vec::with_capacity(n as usize * 6);
        for i in 0..n {
            let e = etoile(i, reglages.graine);
            let couleur = [e.teinte[0], e.teinte[1], e.teinte[2], e.eclat];
            for coin in COINS {
                positions.push(e.direction.to_array());
                coins.push(coin);
                couleurs.push(couleur);
            }
            let b = i * 4;
            indices.extend_from_slice(&[b, b + 1, b + 2, b + 1, b + 3, b + 2]);
        }
        Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD)
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
            .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, coins)
            .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, couleurs)
            .with_inserted_indices(Indices::U32(indices))
    }

    /// Maillage et matériau partagés par les entités [`EtoilesDuCycle`].
    #[derive(Resource, Debug, Clone)]
    struct PorteurEtoiles {
        maillage: Handle<Mesh>,
        materiau: Handle<MateriauEtoiles>,
    }

    pub(super) fn construire(app: &mut App) {
        embedded_asset!(app, "etoiles.wesl");
        app.add_plugins(MaterialPlugin::<MateriauEtoiles>::default())
            .init_resource::<ReglagesCycle>()
            .init_resource::<ReglagesEtoiles>()
            .add_systems(
                PostUpdate,
                (
                    (preparer, appliquer).chain().before(TransformSystems::Propagate),
                    voiler_lune.run_if(resource_exists::<EtatMeteo>),
                ),
            );
    }

    /// Disque de la lune voilé par les nuages : `DISQUE_LUNE.intensity × ciel_degage`, écrit seulement quand il
    /// change. Tourne seulement avec une météo (sans elle, le disque garde la valeur posée par l'application).
    fn voiler_lune(meteo: Res<EtatMeteo>, mut lunes: Query<&mut SunDisk, With<LuneDuCycle>>) {
        let voulue = DISQUE_LUNE.intensity * degage(Some(&meteo));
        for mut disque in &mut lunes {
            if disque.intensity != voulue {
                disque.intensity = voulue;
            }
        }
    }

    /// Crée ou refait le maillage et le matériau quand les réglages changent, équipe les nouvelles entités.
    fn preparer(
        mut commandes: Commands,
        reglages: Res<ReglagesEtoiles>,
        porteur: Option<Res<PorteurEtoiles>>,
        mut maillages: ResMut<Assets<Mesh>>,
        mut materiaux: ResMut<Assets<MateriauEtoiles>>,
        nouvelles: Query<Entity, Added<EtoilesDuCycle>>,
    ) {
        let porteur = match porteur {
            Some(p) => {
                if reglages.is_changed() {
                    // Allocation seulement ici : quand un réglage du ciel change, pas à chaque image.
                    let _ = maillages.insert(&p.maillage, maillage_etoiles(&reglages));
                    let _ = materiaux.insert(&p.materiau, MateriauEtoiles::depuis(&reglages));
                }
                p.clone()
            }
            None => {
                let p = PorteurEtoiles {
                    maillage: maillages.add(maillage_etoiles(&reglages)),
                    materiau: materiaux.add(MateriauEtoiles::depuis(&reglages)),
                };
                commandes.insert_resource(p.clone());
                p
            }
        };
        for e in &nouvelles {
            commandes.entity(e).insert((
                Name::new("Ciel étoilé"),
                Mesh3d(porteur.maillage.clone()),
                MeshMaterial3d(porteur.materiau.clone()),
                MeshTag::new(0),
                // Quads dépliés à l'infini dans le shader : la boîte englobante n'a pas de sens.
                NoFrustumCulling,
                NotShadowCaster,
                NotShadowReceiver,
            ));
        }
    }

    /// Rotation et visibilité du ciel, écrites seulement quand elles changent.
    fn appliquer(
        heure: Option<Res<HeureDuMonde>>,
        cycle: Res<ReglagesCycle>,
        reglages: Res<ReglagesEtoiles>,
        meteo: Option<Res<EtatMeteo>>,
        mut cieux: Query<(&mut Transform, &mut Visibility, Option<&mut MeshTag>), With<EtoilesDuCycle>>,
    ) {
        let (rotation, code) = match heure.as_deref() {
            Some(h) if reglages.nombre > 0 => (
                Some(rotation_ciel(h, &cycle)),
                code_visibilite(
                    visibilite_etoiles(&super::super::calculer(h, &cycle), &reglages)
                        * degage(meteo.as_deref()),
                ),
            ),
            _ => (None, 0),
        };
        for (mut transform, mut visibilite, tag) in &mut cieux {
            if let Some(q) = rotation
                && transform.rotation != q
            {
                transform.rotation = q;
            }
            if let Some(mut tag) = tag
                && tag.value != code
            {
                tag.value = code;
            }
            visibilite.set_if_neq(if code > 0 {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            });
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use bevy::mesh::VertexAttributeValues;

        #[test]
        fn maillage_quatre_sommets_par_etoile() {
            let r = ReglagesEtoiles {
                nombre: 10,
                ..default()
            };
            let m = maillage_etoiles(&r);
            assert_eq!(m.count_vertices(), 40);
            assert_eq!(m.indices().map(Indices::len), Some(60));
            let Some(VertexAttributeValues::Float32x4(couleurs)) = m.attribute(Mesh::ATTRIBUTE_COLOR) else {
                panic!("couleurs attendues");
            };
            assert!(couleurs.iter().all(|c| c[3] > 0.0 && c[3] <= 1.0));
            // Nombre borné : un fichier qui demande trop d'étoiles ne fait pas exploser la mémoire.
            let r = ReglagesEtoiles {
                nombre: u32::MAX,
                ..default()
            };
            assert_eq!(maillage_etoiles(&r).count_vertices(), NOMBRE_MAX as usize * 4);
        }

        #[test]
        fn pluie_sans_etoiles_ni_lune() {
            // Systèmes seuls : `construire` charge le matériau, qui demande le rendu.
            let mut app = App::new();
            app.init_resource::<ReglagesCycle>()
                .init_resource::<ReglagesEtoiles>()
                .insert_resource(HeureDuMonde {
                    jour: 81,
                    heure: 23.0,
                })
                .insert_resource(mcf_meteo::PresetMeteo::Clair.etat())
                .add_systems(Update, (appliquer, voiler_lune));
            let ciel = app.world_mut().spawn((EtoilesDuCycle, MeshTag::new(0))).id();
            let lune = app.world_mut().spawn((LuneDuCycle, DISQUE_LUNE)).id();
            app.update();
            app.update();
            let tag = |app: &App| app.world().get::<MeshTag>(ciel).map(|t| t.value);
            let disque = |app: &App| app.world().get::<SunDisk>(lune).map(|d| d.intensity);
            let clair = tag(&app).expect("MeshTag posé");
            assert!(clair > 0, "nuit claire : étoiles visibles");
            assert_eq!(disque(&app), Some(DISQUE_LUNE.intensity));
            app.insert_resource(mcf_meteo::PresetMeteo::Pluie.etat());
            app.update();
            assert_eq!(tag(&app), Some(0), "pluie : aucune étoile");
            assert_eq!(app.world().get::<Visibility>(ciel), Some(&Visibility::Hidden));
            assert_eq!(disque(&app), Some(0.0), "pluie : lune cachée");
            app.insert_resource(mcf_meteo::PresetMeteo::Nuageux.etat());
            app.update();
            let nuageux = tag(&app).expect("MeshTag posé");
            assert!(nuageux > 0 && nuageux < clair, "nuageux : {nuageux} / {clair}");
        }

        #[test]
        fn materiau_borne() {
            let m = MateriauEtoiles::depuis(&ReglagesEtoiles {
                taille_deg: f32::NAN,
                eclat: 1e9,
                scintillement: -3.0,
                ..default()
            });
            assert!((m.uniformes.demi_taille - 0.04_f32.to_radians()).abs() < 1e-7);
            assert_eq!(m.uniformes.eclat, 100.0);
            assert_eq!(m.uniformes.scintillement, 0.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{PositionAstre, calculer, direction, horizontales, soleil_equatorial};
    use super::*;
    use core::f64::consts::TAU;

    /// Direction locale (repère du ciel) d'un astre d'ascension droite `ad` et de déclinaison `dec` (radians).
    fn locale(ad: f64, dec: f64) -> Vec3 {
        DVec3::new(dec.cos() * ad.cos(), dec.sin(), -dec.cos() * ad.sin()).as_vec3()
    }

    #[test]
    fn la_rotation_suit_les_coordonnees_horizontales() {
        // Pour toute latitude et toute heure : rotation_ciel × direction locale = direction de (hauteur, azimut)
        // calculée par la formule classique avec l'angle horaire = temps sidéral − ascension droite.
        for latitude_deg in [43.6_f32, -33.9, 0.0, 70.0] {
            let reglages = ReglagesCycle {
                latitude_deg,
                ..default()
            };
            for (jour, heure) in [(79, 0.0), (170, 6.5), (300, 13.25), (5000, 22.0)] {
                let h = HeureDuMonde { jour, heure };
                let q = rotation_ciel(&h, &reglages);
                let theta = temps_sideral(&h, &reglages);
                for (ad, dec) in [(0.3_f64, 0.2_f64), (2.0, -0.7), (4.5, 1.2), (5.9, 0.0)] {
                    let PositionAstre {
                        hauteur_deg,
                        azimut_deg,
                    } = horizontales(theta - ad, dec, f64::from(latitude_deg).to_radians());
                    let attendue = direction(hauteur_deg, azimut_deg);
                    let obtenue = q * locale(ad, dec);
                    assert!(
                        (attendue - obtenue).length() < 1e-4,
                        "lat {latitude_deg} jour {jour} h {heure} ad {ad} dec {dec} : {attendue} ≠ {obtenue}"
                    );
                }
            }
        }
    }

    #[test]
    fn les_etoiles_tournent_d_est_en_ouest_autour_du_pole() {
        let reglages = ReglagesCycle::default();
        let h0 = HeureDuMonde {
            jour: 79,
            heure: 22.0,
        };
        let q0 = rotation_ciel(&h0, &reglages);
        // Étoile au sud, 20° au-dessus de l'horizon, à 22 h.
        let au_sud = direction(20.0, 180.0);
        let locale = q0.inverse() * au_sud;
        let h1 = HeureDuMonde {
            jour: 79,
            heure: 22.5,
        };
        let plus_tard = rotation_ciel(&h1, &reglages) * locale;
        assert!(
            plus_tard.x < au_sud.x - 0.05,
            "elle part vers l'ouest : {plus_tard}"
        );
        // Le pôle céleste ne bouge pas : hauteur = latitude, au nord.
        let pole = direction(43.6, 0.0);
        assert!((rotation_ciel(&h1, &reglages) * Vec3::Y - pole).length() < 1e-4);
        assert!((q0 * Vec3::Y - pole).length() < 1e-4);
    }

    #[test]
    fn le_ciel_fait_un_tour_de_plus_par_an() {
        // Même heure solaire, un jour plus tard : le ciel a tourné d'environ 360 / 365 degrés.
        let reglages = ReglagesCycle::default();
        let a = temps_sideral(
            &HeureDuMonde {
                jour: 100,
                heure: 21.0,
            },
            &reglages,
        );
        let b = temps_sideral(
            &HeureDuMonde {
                jour: 101,
                heure: 21.0,
            },
            &reglages,
        );
        let ecart = (b - a).rem_euclid(TAU).to_degrees();
        assert!((ecart - 360.0 / 365.0).abs() < 0.1, "{ecart}");
        // Le soleil est un astre de ce ciel : sa direction locale, tournée, donne la position de `calculer`.
        let h = HeureDuMonde {
            jour: 170,
            heure: 9.0,
        };
        let s = soleil_equatorial(h.jours_continus(), &reglages);
        let obtenue = rotation_ciel(&h, &reglages) * locale(s.ascension_droite, s.declinaison);
        let attendue = calculer(&h, &reglages).soleil.direction();
        assert!((obtenue - attendue).length() < 1e-4, "{obtenue} ≠ {attendue}");
    }

    #[test]
    fn etoiles_deterministes_et_uniformes() {
        assert_eq!(etoile(42, 7), etoile(42, 7));
        assert_ne!(etoile(42, 7), etoile(42, 8));
        let n = 20_000;
        let mut nord = 0;
        let mut brillantes = 0;
        for i in 0..n {
            let e = etoile(i, 3);
            assert!((e.direction.length() - 1.0).abs() < 1e-4);
            assert!((0.06..=1.0).contains(&e.eclat));
            if e.direction.y > 0.0 {
                nord += 1;
            }
            if e.eclat > 0.5 {
                brillantes += 1;
            }
        }
        // Moitié de chaque côté de l'équateur céleste ; peu d'étoiles brillantes (u⁶ > 0,47 : ≈ 12 %).
        assert!((nord as f32 / n as f32 - 0.5).abs() < 0.02, "{nord}");
        let part = brillantes as f32 / n as f32;
        assert!((0.08..0.16).contains(&part), "{part}");
    }

    fn etat(soleil_deg: f32, lune_deg: f32, phase: f32) -> EtatCycle {
        EtatCycle {
            soleil: PositionAstre {
                hauteur_deg: soleil_deg,
                azimut_deg: 0.0,
            },
            lune: PositionAstre {
                hauteur_deg: lune_deg,
                azimut_deg: 180.0,
            },
            phase_lune: phase,
            eclairement_lune: 0.0,
        }
    }

    #[test]
    fn visibles_la_nuit_seulement() {
        let r = ReglagesEtoiles::default();
        assert_eq!(visibilite_etoiles(&etat(10.0, -30.0, 0.0), &r), 0.0);
        assert_eq!(visibilite_etoiles(&etat(-4.0, -30.0, 0.0), &r), 0.0);
        let crepuscule = visibilite_etoiles(&etat(-9.0, -30.0, 0.0), &r);
        assert!(crepuscule > 0.2 && crepuscule < 0.8, "{crepuscule}");
        assert_eq!(visibilite_etoiles(&etat(-30.0, -30.0, 0.0), &r), 1.0);
        // Pleine lune haute : 60 % des étoiles effacées ; nouvelle lune : aucune.
        let pleine = visibilite_etoiles(&etat(-30.0, 40.0, 0.5), &r);
        assert!((pleine - 0.4).abs() < 1e-3, "{pleine}");
        let nouvelle = visibilite_etoiles(&etat(-30.0, 40.0, 0.0), &r);
        assert!(nouvelle > 0.999, "{nouvelle}");
        // Réglages non finis : pas de NaN.
        let folle = ReglagesEtoiles {
            hauteur_soleil_apparition_deg: f32::NAN,
            attenuation_pleine_lune: f32::INFINITY,
            ..default()
        };
        assert!(visibilite_etoiles(&etat(-30.0, 40.0, 0.5), &folle).is_finite());
        assert!(visibilite_etoiles(&etat(f32::NAN, 0.0, 0.5), &r).is_finite());
    }

    #[test]
    fn ciel_degage_selon_la_meteo() {
        assert_eq!(ciel_degage(0.25, 0.0), 1.0);
        let nuageux = ciel_degage(0.6, 0.0);
        assert!((0.7..0.9).contains(&nuageux), "{nuageux}");
        assert_eq!(ciel_degage(0.85, 0.0), 0.0);
        assert_eq!(ciel_degage(0.3, 0.6), 0.0);
        assert!(ciel_degage(f32::NAN, f32::NAN).is_finite());
    }

    #[test]
    fn code_borne() {
        assert_eq!(code_visibilite(0.0), 0);
        assert_eq!(code_visibilite(0.4567), 457);
        assert_eq!(code_visibilite(3.0), 1000);
        assert_eq!(code_visibilite(f32::NAN), 0);
    }
}

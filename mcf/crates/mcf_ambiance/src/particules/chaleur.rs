//! Air qui tremble au-dessus d'une source chaude (capot de moteur, feu) : distorsion de chaleur.
//!
//! Choix (2026-12-05, mesuré dans `mcf/docs/ambiance.md`, A2) : un quad face caméra (tourné autour de l'axe haut de
//! la source) dont le shader relit l'image déjà rendue (texture de transmission d'écran de Bevy, la même que le
//! verre) avec un décalage animé par du bruit qui monte. Pas de passe plein écran : le coût n'existe que là où le
//! quad couvre l'écran, plus une copie de l'image opaque par Bevy quand au moins un quad est visible. Le quad est
//! masqué (`Visibility::Hidden`) quand l'intensité est nulle : ni copie, ni coût.
//!
//! La caméra doit porter `ScreenSpaceTransmission` (Bevy 0.20 ne la met pas par défaut) : sans elle, le quad ne
//! dessine rien.
//!
//! Pas de matériau modifié à chaque image : l'intensité passe par le [`MeshTag`] de l'entité (0 à 1 000) et le temps
//! par les globales de Bevy.

use bevy::asset::{RenderAssetUsages, embedded_asset, embedded_path};
use bevy::camera::visibility::NoFrustumCulling;
use bevy::light::NotShadowCaster;
use bevy::mesh::{Indices, MeshTag, MeshVertexBufferLayoutRef, PrimitiveTopology};
use bevy::pbr::{MaterialPipeline, MaterialPipelineKey};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, RenderPipelineDescriptor, SpecializedMeshPipelineError};
use bevy::shader::ShaderRef;

/// Intensité sous laquelle le quad est masqué.
const SEUIL_VISIBLE: f32 = 0.01;

/// Air chaud au-dessus de l'entité : quad de `largeur_m` × `hauteur_m` centré sur elle, face à la caméra.
/// L'axe haut de l'entité (son `Transform`) donne la verticale de la colonne d'air.
#[derive(Component, Debug, Clone, Copy, PartialEq)]
#[require(Transform, Visibility)]
pub struct ChaleurAir {
    /// Intensité, de 0 (rien) à 1 (air qui tremble fort).
    pub intensite: f32,
    /// Largeur de la colonne d'air (m), bornée à 0,05 à 20 m.
    pub largeur_m: f32,
    /// Hauteur de la colonne d'air (m), bornée à 0,05 à 20 m.
    pub hauteur_m: f32,
}

impl Default for ChaleurAir {
    fn default() -> Self {
        Self {
            intensite: 0.0,
            largeur_m: 1.4,
            hauteur_m: 0.6,
        }
    }
}

/// Code de l'intensité dans le [`MeshTag`] (0 à 1 000).
pub fn code_intensite(intensite: f32) -> u32 {
    if intensite.is_finite() {
        (intensite.clamp(0.0, 1.0) * 1000.0).round() as u32
    } else {
        0
    }
}

/// Réglage global de la distorsion de chaleur (comparaison avec / sans, niveaux de qualité).
#[derive(Resource, Debug, Clone, Copy, PartialEq)]
pub struct ReglagesChaleur {
    /// Distorsion affichée.
    pub active: bool,
}

impl Default for ReglagesChaleur {
    fn default() -> Self {
        Self { active: true }
    }
}

/// Matériau de la distorsion : lit la texture de transmission d'écran (phase `Transmissive3d`).
#[derive(Asset, TypePath, AsBindGroup, Clone, Debug, Default)]
pub struct MateriauChaleur {}

impl Material for MateriauChaleur {
    fn vertex_shader() -> ShaderRef {
        chemin_shader()
    }

    fn fragment_shader() -> ShaderRef {
        chemin_shader()
    }

    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Premultiplied
    }

    fn reads_view_transmission_texture(&self) -> bool {
        true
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
        ])?];
        descriptor.primitive.cull_mode = None;
        Ok(())
    }
}

fn chemin_shader() -> ShaderRef {
    ShaderRef::Path(
        bevy::asset::AssetPath::from_path_buf(embedded_path!("chaleur.wesl")).with_source("embedded"),
    )
}

/// Maillage (quad unité) et matériau partagés par toutes les colonnes d'air chaud.
#[derive(Resource, Debug, Clone)]
struct PorteurChaleur {
    maillage: Handle<Mesh>,
    materiau: Handle<MateriauChaleur>,
}

/// Entité enfant qui porte le quad d'une [`ChaleurAir`].
#[derive(Component, Debug, Clone, Copy)]
struct QuadChaleur;

pub(super) fn construire(app: &mut App) {
    embedded_asset!(app, "chaleur.wesl");
    app.add_plugins(MaterialPlugin::<MateriauChaleur>::default())
        .init_resource::<ReglagesChaleur>()
        .add_systems(Startup, creer_porteur)
        .add_systems(
            PostUpdate,
            (equiper, mettre_a_jour)
                .chain()
                .before(TransformSystems::Propagate),
        );
}

fn creer_porteur(
    mut commandes: Commands,
    mut maillages: ResMut<Assets<Mesh>>,
    mut materiaux: ResMut<Assets<MateriauChaleur>>,
) {
    let maillage = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD)
        .with_inserted_attribute(
            Mesh::ATTRIBUTE_POSITION,
            vec![
                [-0.5_f32, -0.5, 0.0],
                [0.5, -0.5, 0.0],
                [-0.5, 0.5, 0.0],
                [0.5, 0.5, 0.0],
            ],
        )
        .with_inserted_attribute(
            Mesh::ATTRIBUTE_UV_0,
            vec![[-1.0_f32, -1.0], [1.0, -1.0], [-1.0, 1.0], [1.0, 1.0]],
        )
        .with_inserted_indices(Indices::U32(vec![0, 1, 2, 1, 3, 2]));
    commandes.insert_resource(PorteurChaleur {
        maillage: maillages.add(maillage),
        materiau: materiaux.add(MateriauChaleur::default()),
    });
}

/// Ajoute le quad (enfant, à l'échelle de la colonne d'air) aux nouvelles [`ChaleurAir`].
fn equiper(
    mut commandes: Commands,
    porteur: Option<Res<PorteurChaleur>>,
    nouvelles: Query<(Entity, &ChaleurAir), Added<ChaleurAir>>,
) {
    let Some(porteur) = porteur else {
        return;
    };
    for (e, c) in &nouvelles {
        commandes.entity(e).with_child((
            Name::new("Air chaud"),
            QuadChaleur,
            Mesh3d(porteur.maillage.clone()),
            MeshMaterial3d(porteur.materiau.clone()),
            Transform::from_scale(echelle(c)),
            MeshTag::new(code_intensite(c.intensite)),
            Visibility::Hidden,
            // Le quad est déplié face caméra dans le shader : sa boîte englobante n'a pas de sens.
            NoFrustumCulling,
            NotShadowCaster,
        ));
    }
}

fn echelle(c: &ChaleurAir) -> Vec3 {
    let borne = |v: f32| if v.is_finite() { v.clamp(0.05, 20.0) } else { 1.0 };
    Vec3::new(borne(c.largeur_m), borne(c.hauteur_m), 1.0)
}

/// Recopie intensité et taille dans le quad, seulement quand elles changent.
fn mettre_a_jour(
    reglages: Res<ReglagesChaleur>,
    sources: Query<(&ChaleurAir, &Children)>,
    mut quads: Query<(&mut MeshTag, &mut Visibility, &mut Transform), With<QuadChaleur>>,
) {
    for (c, enfants) in &sources {
        for enfant in enfants.iter() {
            let Ok((mut tag, mut visibilite, mut transform)) = quads.get_mut(enfant) else {
                continue;
            };
            let code = code_intensite(c.intensite);
            if tag.value != code {
                tag.value = code;
            }
            let voulue = if reglages.active && c.intensite > SEUIL_VISIBLE {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            };
            visibilite.set_if_neq(voulue);
            let e = echelle(c);
            if transform.scale != e {
                transform.scale = e;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_borne() {
        assert_eq!(code_intensite(0.0), 0);
        assert_eq!(code_intensite(0.5), 500);
        assert_eq!(code_intensite(7.0), 1000);
        assert_eq!(code_intensite(-1.0), 0);
        assert_eq!(code_intensite(f32::NAN), 0);
        let c = ChaleurAir {
            largeur_m: f32::INFINITY,
            hauteur_m: 1e9,
            ..default()
        };
        assert_eq!(echelle(&c), Vec3::new(1.0, 20.0, 1.0));
    }
}

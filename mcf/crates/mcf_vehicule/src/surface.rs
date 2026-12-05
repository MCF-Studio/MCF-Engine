//! E-15 S1 : états de surface des véhicules, saleté et usure (`mcf/docs/etats-surface.md`).
//!
//! L'état ([`EtatSurface`]) est une donnée du véhicule, écrite par le serveur du jeu (ou par l'éditeur pour un essai
//! local). Le rendu (feature `rendu`) ne crée **aucun matériau par véhicule** : chaque matériau d'origine du modèle
//! reçoit une seule version étendue ([`MateriauVehicule`]), partagée par tous les véhicules ; l'état de chaque
//! véhicule passe par le [`MeshTag`] de ses maillages ([`coder_tag`]). Changer l'état ne touche donc aucun matériau.

use bevy::prelude::*;

/// État de surface d'un véhicule, chaque valeur de 0 (neuf, propre) à 1.
#[derive(Component, Debug, Clone, Copy, Default, PartialEq)]
pub struct EtatSurface {
    /// Poussière et boue, plus fortes en bas de caisse.
    pub salete: f32,
    /// Peinture ternie, micro-rayures, rouille en bas de caisse.
    pub usure: f32,
}

impl EtatSurface {
    /// Valeurs bornées à [0, 1] ; une valeur non finie (donnée réseau ou fiche non fiable) devient 0.
    pub fn bornee(self) -> Self {
        let b = |v: f32| if v.is_finite() { v.clamp(0.0, 1.0) } else { 0.0 };
        Self {
            salete: b(self.salete),
            usure: b(self.usure),
        }
    }
}

/// Pas de quantification d'un état (6 bits) : un changement plus petit ne change pas le rendu.
pub const PAS_ETAT: f32 = 1.0 / 63.0;

/// Code du [`MeshTag`] d'un maillage de véhicule : saleté (bits 0 à 5), usure (6 à 11), hauteur de l'origine du
/// maillage au-dessus du sol du véhicule en centimètres décalés de 2 048 (12 à 23, de −20,48 à +20,47 m).
pub fn coder_tag(etat: EtatSurface, hauteur_m: f32) -> u32 {
    let e = etat.bornee();
    let q = |v: f32| (v * 63.0).round() as u32;
    let h = if hauteur_m.is_finite() {
        ((hauteur_m * 100.0).round().clamp(-2048.0, 2047.0) as i32 + 2048) as u32
    } else {
        2048
    };
    q(e.salete) | (q(e.usure) << 6) | (h << 12)
}

/// Inverse de [`coder_tag`] (même calcul que le shader) : (état, hauteur en m).
pub fn decoder_tag(tag: u32) -> (EtatSurface, f32) {
    let etat = EtatSurface {
        salete: (tag & 63) as f32 / 63.0,
        usure: ((tag >> 6) & 63) as f32 / 63.0,
    };
    let h = ((tag >> 12) & 4095) as i32 - 2048;
    (etat, h as f32 / 100.0)
}

#[cfg(feature = "rendu")]
pub use rendu::*;

#[cfg(feature = "rendu")]
mod rendu {
    use std::collections::HashMap;

    use bevy::asset::{AssetPath, embedded_asset, embedded_path};
    use bevy::mesh::MeshTag;
    use bevy::pbr::{ExtendedMaterial, MaterialExtension};
    use bevy::prelude::*;
    use bevy::render::render_resource::AsBindGroup;
    use bevy::shader::ShaderRef;

    use super::{EtatSurface, coder_tag};
    use crate::rendu::{FeuVisuel, VehiculeConstruit};

    /// Matériau d'un véhicule : le `StandardMaterial` du modèle, plus la saleté et l'usure lues dans le [`MeshTag`].
    pub type MateriauVehicule = ExtendedMaterial<StandardMaterial, ExtensionSurface>;

    /// Extension du matériau : aucune donnée propre (l'état vient du [`MeshTag`] de chaque maillage).
    #[derive(Asset, AsBindGroup, Reflect, Debug, Clone, Default)]
    pub struct ExtensionSurface {}

    impl MaterialExtension for ExtensionSurface {
        fn fragment_shader() -> ShaderRef {
            chemin_shader()
        }

        fn deferred_fragment_shader() -> ShaderRef {
            chemin_shader()
        }
    }

    fn chemin_shader() -> ShaderRef {
        ShaderRef::Path(AssetPath::from_path_buf(embedded_path!("surface.wesl")).with_source("embedded"))
    }

    /// Maillage d'un véhicule converti : véhicule et hauteur de son origine au-dessus du sol du véhicule (m).
    #[derive(Component, Debug, Clone, Copy)]
    pub struct SurfaceVehicule {
        /// Véhicule dont l'[`EtatSurface`] commande ce maillage.
        pub vehicule: Entity,
        /// Hauteur de l'origine du maillage dans le repère du véhicule (m), mesurée à la conversion.
        pub hauteur: f32,
    }

    /// Véhicule dont les matériaux sont convertis.
    #[derive(Component, Debug, Clone, Copy)]
    pub struct SurfaceConvertie;

    /// Version étendue de chaque matériau d'origine, tous véhicules confondus.
    #[derive(Resource, Default)]
    struct MateriauxVehicule(HashMap<AssetId<StandardMaterial>, Handle<MateriauVehicule>>);

    /// États de surface des véhicules (rendu).
    pub struct McfSurfaceVehiculePlugin;

    impl Plugin for McfSurfaceVehiculePlugin {
        fn build(&self, app: &mut App) {
            embedded_asset!(app, "surface.wesl");
            app.add_plugins(MaterialPlugin::<MateriauVehicule>::default())
                .init_resource::<MateriauxVehicule>()
                .add_systems(Update, (convertir, propager).chain());
        }
    }

    /// Véhicule construit qui porte un [`EtatSurface`] : ses maillages (hors feux, qui changent de matériau en
    /// s'allumant) passent au matériau étendu, une fois.
    #[allow(clippy::type_complexity)]
    fn convertir(
        mut commandes: Commands,
        vehicules: Query<
            (Entity, &EtatSurface, &GlobalTransform),
            (With<VehiculeConstruit>, Without<SurfaceConvertie>),
        >,
        enfants: Query<&Children>,
        maillages: Query<(&MeshMaterial3d<StandardMaterial>, &GlobalTransform), Without<FeuVisuel>>,
        standards: Res<Assets<StandardMaterial>>,
        mut etendus: ResMut<Assets<MateriauVehicule>>,
        mut table: ResMut<MateriauxVehicule>,
    ) {
        for (racine, etat, gt_racine) in &vehicules {
            let inverse = gt_racine.affine().inverse();
            let mut convertis = 0usize;
            for e in enfants.iter_descendants(racine) {
                let Ok((origine, gt)) = maillages.get(e) else {
                    continue;
                };
                let Some(base) = standards.get(&origine.0) else {
                    continue;
                };
                let etendu = table
                    .0
                    .entry(origine.0.id())
                    .or_insert_with(|| {
                        etendus.add(MateriauVehicule {
                            base: base.clone(),
                            extension: ExtensionSurface {},
                        })
                    })
                    .clone();
                let hauteur = (inverse * gt.affine()).translation.y;
                commandes
                    .entity(e)
                    .remove::<MeshMaterial3d<StandardMaterial>>()
                    .insert((
                        MeshMaterial3d(etendu),
                        SurfaceVehicule {
                            vehicule: racine,
                            hauteur,
                        },
                        MeshTag::new(coder_tag(*etat, hauteur)),
                    ));
                convertis += 1;
            }
            debug!("Véhicule : {convertis} maillage(s) au matériau d'état de surface");
            commandes.entity(racine).insert(SurfaceConvertie);
        }
    }

    /// Un état changé : le [`MeshTag`] de chaque maillage du véhicule suit (aucun matériau modifié).
    fn propager(
        vehicules: Query<(&EtatSurface, &Children), (Changed<EtatSurface>, With<SurfaceConvertie>)>,
        enfants: Query<&Children>,
        mut maillages: Query<(&SurfaceVehicule, &mut MeshTag)>,
    ) {
        for (etat, fils) in &vehicules {
            for e in fils
                .iter()
                .flat_map(|f| std::iter::once(f).chain(enfants.iter_descendants(f)))
            {
                if let Ok((s, mut tag)) = maillages.get_mut(e) {
                    let code = coder_tag(*etat, s.hauteur);
                    if tag.value != code {
                        tag.value = code;
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tag_aller_retour_et_bornes() {
        let e = EtatSurface {
            salete: 0.5,
            usure: 1.0,
        };
        let (d, h) = decoder_tag(coder_tag(e, 0.42));
        assert!((d.salete - 0.5).abs() <= PAS_ETAT * 0.5 + 1e-6);
        assert_eq!(d.usure, 1.0);
        assert!((h - 0.42).abs() < 0.006);
        let (d, h) = decoder_tag(coder_tag(
            EtatSurface {
                salete: f32::NAN,
                usure: 7.0,
            },
            f32::INFINITY,
        ));
        assert_eq!((d.salete, d.usure, h), (0.0, 1.0, 0.0));
        let (_, h) = decoder_tag(coder_tag(EtatSurface::default(), -100.0));
        assert!((h + 20.48).abs() < 1e-4, "hauteur bornée : {h}");
        assert_eq!(
            coder_tag(EtatSurface::default(), 0.0) >> 24,
            0,
            "bits 24 à 31 libres"
        );
    }
}

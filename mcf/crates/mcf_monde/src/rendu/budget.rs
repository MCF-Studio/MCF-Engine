//! Budget de triangles compté sur le CPU, sans GPU (E-41, T1).
//!
//! Les diagnostics de rendu de Bevy comptent les triangles sur le GPU (somme de toutes les passes, ombres
//! comprises) : il faut un GPU ou lavapipe. Ici, le compte vient des données des maillages (`Assets<Mesh>`) et de la
//! liste des entités visibles **de la caméra** (`VisibleEntities`, classe `Mesh3d`) : passe principale seulement,
//! sans les ombres. Les deux nombres ne se comparent donc pas entre eux : comparer un compte CPU à un compte CPU, au
//! même commit du moteur.
//!
//! Un maillage dont les données sont déjà parties dans le monde de rendu (`RenderAssetUsages::RENDER_WORLD` seul,
//! avec un GPU) n'est pas compté : il est noté dans [`BilanVue::sans_donnees`]. Sans application de rendu
//! (`voir_monde --sans-gpu`), aucune donnée ne part et ce nombre vaut 0.

use std::any::TypeId;
use std::collections::HashSet;

use bevy::camera::visibility::VisibleEntities;
use bevy::mesh::{Indices, PrimitiveTopology, VertexAttributeValues};
use bevy::prelude::*;

/// Ce que la caméra voit : triangles de la passe principale, maillages visibles et distincts.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BilanVue {
    /// Triangles des maillages visibles (une instance = ses triangles, comme le GPU les dessine).
    pub triangles: u64,
    /// Entités `Mesh3d` visibles.
    pub maillages: usize,
    /// Maillages distincts parmi elles (borne basse des appels de rendu regroupés).
    pub distincts: usize,
    /// Maillages visibles dont les données ne sont pas lisibles (déjà dans le monde de rendu, ou pas chargés).
    pub sans_donnees: usize,
}

/// Triangles d'un maillage, selon sa topologie. `None` : données absentes du monde principal (extraites vers le
/// monde de rendu), ou maillage sans positions. Points et lignes : 0 triangle.
pub fn triangles_maillage(maillage: &Mesh) -> Option<u64> {
    let elements = match maillage.try_indices() {
        Ok(Indices::U16(i)) => i.len(),
        Ok(Indices::U32(i)) => i.len(),
        Err(_) => match maillage.try_attribute(Mesh::ATTRIBUTE_POSITION) {
            Ok(VertexAttributeValues::Float32x3(p)) => p.len(),
            Ok(autre) => autre.len(),
            Err(_) => return None,
        },
    } as u64;
    Some(match maillage.primitive_topology() {
        PrimitiveTopology::TriangleList => elements / 3,
        PrimitiveTopology::TriangleStrip => elements.saturating_sub(2),
        PrimitiveTopology::PointList | PrimitiveTopology::LineList | PrimitiveTopology::LineStrip => 0,
    })
}

/// Bilan d'une liste de maillages visibles (un `Handle<Mesh>` par entité visible).
pub fn bilan<'a>(visibles: impl IntoIterator<Item = &'a Handle<Mesh>>, maillages: &Assets<Mesh>) -> BilanVue {
    let mut b = BilanVue::default();
    let mut distincts = HashSet::new();
    for h in visibles {
        b.maillages += 1;
        distincts.insert(h.id());
        match maillages.get(h).and_then(triangles_maillage) {
            Some(t) => b.triangles += t,
            None => b.sans_donnees += 1,
        }
    }
    b.distincts = distincts.len();
    b
}

/// Bilan de la passe principale d'une caméra : ses `VisibleEntities` de classe `Mesh3d` (après le calcul de
/// visibilité de Bevy : cône de vue, `VisibilityRange`, `Visibility`).
pub fn bilan_camera(
    visibles: &VisibleEntities,
    entites: &Query<&Mesh3d>,
    maillages: &Assets<Mesh>,
) -> BilanVue {
    bilan(
        visibles
            .iter(TypeId::of::<Mesh3d>())
            .filter_map(|&e| entites.get(e).ok())
            .map(|m| &m.0),
        maillages,
    )
}

#[cfg(test)]
mod tests {
    use bevy::asset::RenderAssetUsages;

    use super::*;

    fn triangle_liste(n: usize, indices: bool, usage: RenderAssetUsages) -> Mesh {
        let positions: Vec<[f32; 3]> = (0..n * 3).map(|i| [i as f32, 0.0, 0.0]).collect();
        let mut m = Mesh::new(PrimitiveTopology::TriangleList, usage)
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions);
        if indices {
            m.insert_indices(Indices::U32((0..(n * 3) as u32).collect()));
        }
        m
    }

    #[test]
    fn triangles_avec_et_sans_indices() {
        let tout = RenderAssetUsages::all();
        assert_eq!(triangles_maillage(&triangle_liste(4, true, tout)), Some(4));
        assert_eq!(triangles_maillage(&triangle_liste(5, false, tout)), Some(5));
        let bande = Mesh::new(PrimitiveTopology::TriangleStrip, tout)
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, vec![[0.0f32; 3]; 6]);
        assert_eq!(triangles_maillage(&bande), Some(4));
        let lignes = Mesh::new(PrimitiveTopology::LineList, tout)
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, vec![[0.0f32; 3]; 6]);
        assert_eq!(triangles_maillage(&lignes), Some(0));
        let vide = Mesh::new(PrimitiveTopology::TriangleList, tout);
        assert_eq!(triangles_maillage(&vide), None);
    }

    #[test]
    fn bilan_compte_chaque_instance_et_les_distincts() {
        let mut assets = Assets::<Mesh>::default();
        let a = assets.add(triangle_liste(10, true, RenderAssetUsages::all()));
        let b = assets.add(triangle_liste(3, false, RenderAssetUsages::all()));
        let absent = Handle::<Mesh>::default();
        let vus = [a.clone(), a.clone(), a, b, absent];
        assert_eq!(
            bilan(vus.iter(), &assets),
            BilanVue {
                triangles: 23,
                maillages: 5,
                distincts: 3,
                sans_donnees: 1,
            }
        );
    }

    /// Le calcul de visibilité de Bevy, sans application de rendu : seuls les maillages dans le cône de la caméra et
    /// dans leur `VisibilityRange` comptent.
    #[test]
    fn bilan_camera_suit_la_visibilite_de_bevy() {
        use bevy::camera::visibility::VisibilityRange;

        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            TransformPlugin,
            AssetPlugin::default(),
            bevy::mesh::MeshPlugin,
            bevy::camera::CameraPlugin,
        ));
        let devant = app.world_mut().resource_mut::<Assets<Mesh>>().add(triangle_liste(
            7,
            true,
            RenderAssetUsages::all(),
        ));
        let monde = app.world_mut();
        // Caméra à l'origine, regard vers −Z.
        let camera = monde
            .spawn((Camera3d::default(), Transform::from_xyz(0.0, 0.0, 0.0)))
            .id();
        // Devant, dans la portée.
        monde.spawn((Mesh3d(devant.clone()), Transform::from_xyz(0.0, 0.0, -10.0)));
        // Derrière la caméra : hors du cône.
        monde.spawn((Mesh3d(devant.clone()), Transform::from_xyz(0.0, 0.0, 10.0)));
        // Devant mais au-delà de sa fin de visibilité (fin à 50 m, objet à 100 m).
        monde.spawn((
            Mesh3d(devant),
            Transform::from_xyz(0.0, 0.0, -100.0),
            VisibilityRange::abrupt(0.0, 50.0),
        ));
        for _ in 0..3 {
            app.update();
        }
        let monde = app.world_mut();
        let mut q = monde.query::<&Mesh3d>();
        let q = q.query(monde);
        let visibles = monde.get::<VisibleEntities>(camera).expect("VisibleEntities");
        let b = bilan_camera(visibles, &q, monde.resource::<Assets<Mesh>>());
        assert_eq!(
            b,
            BilanVue {
                triangles: 7,
                maillages: 1,
                distincts: 1,
                sans_donnees: 0,
            }
        );
    }
}

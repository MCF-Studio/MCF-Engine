//! Fusion des sous-maillages par matériau au chargement des modèles du bâti et du décor (consigne C-2026-12-15-E3,
//! piste a : `mcf/docs/mesures/2026-12-15-e3-apres.md`).
//!
//! Constat : 73 bâtiments et 483 objets donnent 10 809 entités maillées (une par primitive glTF). Le coût restant du
//! rendu (`write_binned_instance_buffers`, `prepare_preprocess_bind_groups`, encodage des passes) croît avec ce
//! nombre.
//!
//! Méthode : **une fois par fichier** `.glb` (pas par instance), la scène 0 est copiée et ses primitives de même
//! matériau sont fusionnées en un seul maillage. Toutes les poses du fichier partagent cette scène dérivée : leurs
//! maillages restent communs (instanciation du GPU conservée). Une primitive est fusionnée avec les autres
//! primitives du même **groupe** : le nœud frontière le plus proche au-dessus d'elle ([`est_frontiere`]) ; le
//! maillage fusionné devient un enfant de ce nœud, dans son repère. Les nœuds eux-mêmes restent tous : le jeu les
//! retrouve par leur nom et leur indice ([`super::NoeudModele`]).
//!
//! Hors fusion (gardé tel quel) :
//! - toute primitive sous un nœud `-col` (collision lue par le jeu et l'éditeur, maillage caché) ;
//! - nœud frontière : nœud avec des extras glTF (portes animables, contrat `blender-asset-modeling`), nom d'ouvrant
//!   (`door`, `shutter`, `porte`, `volet`), niveau de détail fait main (`…_LOD<n>`), `PHARE_*`, racine de scène. Le
//!   contenu d'une porte est fusionné dans la porte : elle bouge toujours d'un bloc ;
//! - modèle avec une peau (`skins`), primitive avec cibles de morphose, extras de primitive ou de maillage, pose
//!   miroir (déterminant < 0 : Bevy y met une copie du matériau à culling inversé), topologie autre que des
//!   triangles, attributs compressés ou absents de la mémoire principale.
//!
//! Coût : les maillages fusionnés s'ajoutent aux maillages d'origine (gardés par l'asset `Gltf`) en mémoire, par
//! fichier. Non mesuré.
//!
//! Réglage : [`ReglagesFusion::actif`] (faux : la scène d'origine, comme avant ; sert à la mesure avant / après).

use std::collections::HashMap;

use bevy::{
    asset::AssetPath,
    camera::primitives::MeshAabb,
    ecs::reflect::AppTypeRegistry,
    gltf::{Gltf, GltfExtras, GltfMaterialName, GltfMeshExtras},
    math::Affine3A,
    mesh::{
        Indices, MeshVertexAttributeId, PrimitiveTopology, VertexAttributeValues, VertexFormat,
        morph::MeshMorphWeights, skinning::SkinnedMesh,
    },
    prelude::*,
    world_serialization::{WorldAsset, WorldAssetRoot},
};

use super::bati::niveau_lod;

/// Mots d'un nom de nœud qui désignent un ouvrant (mêmes mots que le jeu, `rtl_noyau::collision::MOTS_OUVRANT`).
const MOTS_OUVRANT: [&str; 4] = ["door", "shutter", "porte", "volet"];

/// Réglage de la fusion.
#[derive(Resource, Debug, Clone, Copy)]
pub struct ReglagesFusion {
    /// Faux : chaque modèle garde sa scène d'origine (une entité par primitive glTF).
    pub actif: bool,
}

impl Default for ReglagesFusion {
    fn default() -> Self {
        Self { actif: true }
    }
}

/// Bilan cumulé des fusions faites depuis le lancement (une ligne par fichier dans le journal aussi).
#[derive(Resource, Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct BilanFusion {
    /// Fichiers `.glb` traités (fusion faite, même sans gain).
    pub fichiers: usize,
    /// Primitives remplacées par un maillage fusionné.
    pub primitives_fusionnees: usize,
    /// Maillages fusionnés créés.
    pub maillages_crees: usize,
}

impl BilanFusion {
    fn ajouter(&mut self, autre: BilanFusion) {
        self.fichiers += autre.fichiers;
        self.primitives_fusionnees += autre.primitives_fusionnees;
        self.maillages_crees += autre.maillages_crees;
    }
}

/// Scènes dérivées déjà faites : scène d'origine → scène fusionnée. Identifiants seulement : la scène fusionnée vit
/// tant qu'une pose la tient ([`WorldAssetRoot`]) ; ensuite elle est refaite à la pose suivante.
#[derive(Resource, Default)]
struct ScenesFusionnees(HashMap<AssetId<WorldAsset>, AssetId<WorldAsset>>);

/// Racine d'un modèle à poser : à la place de [`WorldAssetRoot`]. Quand le `.glb` est chargé, [`McfFusionPlugin`]
/// pose sur la racine la scène fusionnée (ou la scène d'origine, voir le module). Le composant reste sur la racine :
/// il tient les assets d'origine tant que le modèle vit.
#[derive(Component, Debug, Clone)]
pub struct ModeleAFusionner {
    gltf: Handle<Gltf>,
    scene: Handle<WorldAsset>,
}

impl ModeleAFusionner {
    /// Charge le `.glb` `chemin` (son asset `Gltf` et sa scène 0).
    pub fn charger(assets: &AssetServer, chemin: impl Into<AssetPath<'static>>) -> Self {
        let chemin: AssetPath<'static> = chemin.into();
        Self {
            scene: assets.load(GltfAssetLabel::Scene(0).from_asset(chemin.clone())),
            gltf: assets.load(chemin),
        }
    }

    /// Asset `Gltf` du modèle.
    pub fn gltf(&self) -> &Handle<Gltf> {
        &self.gltf
    }
}

/// Fusion des sous-maillages des modèles posés avec [`ModeleAFusionner`].
pub struct McfFusionPlugin;

impl Plugin for McfFusionPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<ReglagesFusion>()
            .init_resource::<BilanFusion>()
            .init_resource::<ScenesFusionnees>()
            .add_systems(Update, poser_scenes);
    }
}

/// Pose la scène (fusionnée si possible) sur chaque racine en attente dont le `.glb` est chargé.
#[allow(clippy::too_many_arguments)]
fn poser_scenes(
    mut commands: Commands,
    attente: Query<(Entity, &ModeleAFusionner), Without<WorldAssetRoot>>,
    serveur: Res<AssetServer>,
    reglages: Res<ReglagesFusion>,
    registre: Res<AppTypeRegistry>,
    gltfs: Res<Assets<Gltf>>,
    mut scenes: ResMut<Assets<WorldAsset>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut faites: ResMut<ScenesFusionnees>,
    mut bilan: ResMut<BilanFusion>,
) {
    for (e, m) in &attente {
        let origine = m.scene.clone();
        if !reglages.actif {
            commands.entity(e).insert(WorldAssetRoot(origine));
            continue;
        }
        if let Some(h) = faites
            .0
            .get(&origine.id())
            .and_then(|id| scenes.get_strong_handle(*id))
        {
            commands.entity(e).insert(WorldAssetRoot(h));
            continue;
        }
        if serveur.recursive_dependency_load_state(&m.gltf).is_failed() {
            // Même échec et mêmes messages que sans fusion.
            commands.entity(e).insert(WorldAssetRoot(origine));
            continue;
        }
        if !serveur.is_loaded_with_dependencies(&m.gltf) {
            continue;
        }
        let Some(gltf) = gltfs.get(&m.gltf) else {
            continue;
        };
        let derivee = if gltf.skins.is_empty() {
            deriver(&origine, &registre, &mut scenes, &mut meshes)
        } else {
            None
        };
        let Some((derivee, b)) = derivee else {
            // Pas de fusion (peau, scène absente ou copie refusée) : scène d'origine, mémorisée comme « faite ».
            faites.0.insert(origine.id(), origine.id());
            commands.entity(e).insert(WorldAssetRoot(origine));
            continue;
        };
        debug!(
            "fusion : {:?}, {} primitives en {} maillages",
            serveur.get_path(&m.gltf),
            b.primitives_fusionnees,
            b.maillages_crees
        );
        bilan.ajouter(b);
        faites.0.insert(origine.id(), derivee.id());
        commands.entity(e).insert(WorldAssetRoot(derivee));
    }
}

/// Copie de la scène `origine`, primitives fusionnées. `None` : scène absente ou copie refusée par la réflexion.
fn deriver(
    origine: &Handle<WorldAsset>,
    registre: &AppTypeRegistry,
    scenes: &mut Assets<WorldAsset>,
    meshes: &mut Assets<Mesh>,
) -> Option<(Handle<WorldAsset>, BilanFusion)> {
    let copie = match scenes.get(origine)?.clone_with(registre) {
        Ok(c) => c,
        Err(err) => {
            warn!("fusion : copie de scène refusée ({err}), modèle gardé sans fusion");
            return None;
        }
    };
    let mut monde = copie.world;
    let mut b = fusionner_monde(&mut monde, meshes);
    b.fichiers = 1;
    Some((scenes.add(WorldAsset::new(monde)), b))
}

/// Le nœud `e` (nom `nom`) borne-t-il un groupe de fusion ? Voir le module.
fn est_frontiere(nom: &str, extras: bool, racine: bool) -> bool {
    if extras || racine || niveau_lod(nom).is_some() || nom.starts_with("PHARE_") {
        return true;
    }
    let n = nom.to_ascii_lowercase();
    MOTS_OUVRANT.iter().any(|m| n.contains(m))
}

/// Clé d'un groupe : nœud frontière, matériau, nom du matériau, attributs (identifiant et format, triés).
type Cle = (
    Entity,
    AssetId<StandardMaterial>,
    Option<String>,
    Vec<(MeshVertexAttributeId, VertexFormat)>,
);

/// Primitive candidate : entité, maillage, matériau, pose dans le repère de son nœud frontière.
struct Candidate {
    entite: Entity,
    mesh: Handle<Mesh>,
    materiau: Handle<StandardMaterial>,
    pose: Affine3A,
}

/// Fusionne les primitives du monde d'une scène glTF (voir le module). Les maillages fusionnés sont ajoutés à
/// `meshes` ; les primitives remplacées sont retirées du monde. Rend le bilan (sans `fichiers`).
pub fn fusionner_monde(monde: &mut World, meshes: &mut Assets<Mesh>) -> BilanFusion {
    let primitives: Vec<(Entity, Handle<Mesh>, Handle<StandardMaterial>)> = monde
        .query_filtered::<(Entity, &Mesh3d, &MeshMaterial3d<StandardMaterial>), (
            Without<SkinnedMesh>,
            Without<MeshMorphWeights>,
            Without<GltfExtras>,
            Without<GltfMeshExtras>,
        )>()
        .iter(monde)
        .map(|(e, m, mat)| (e, m.0.clone(), mat.0.clone()))
        .collect();
    let mut groupes: HashMap<Cle, Vec<Candidate>> = HashMap::new();
    for (entite, mesh, materiau) in primitives {
        let Some((frontiere, pose)) = groupe_de(monde, entite) else {
            continue;
        };
        if pose.matrix3.determinant() <= 0.0 {
            continue;
        }
        let Some(signature) = meshes.get(&mesh).and_then(signature) else {
            continue;
        };
        let nom_materiau = monde.get::<GltfMaterialName>(entite).map(|n| n.0.clone());
        groupes
            .entry((frontiere, materiau.id(), nom_materiau, signature))
            .or_default()
            .push(Candidate {
                entite,
                mesh,
                materiau,
                pose,
            });
    }
    let mut bilan = BilanFusion::default();
    for ((frontiere, _, nom_materiau, _), membres) in groupes {
        if membres.len() < 2 {
            continue;
        }
        let morceaux: Vec<(&Mesh, Affine3A)> = membres
            .iter()
            .filter_map(|c| meshes.get(&c.mesh).map(|m| (m, c.pose)))
            .collect();
        if morceaux.len() != membres.len() {
            continue;
        }
        let Some(fusion) = fusionner_maillages(&morceaux) else {
            continue;
        };
        let aabb = fusion.get_aabb();
        let materiau = membres[0].materiau.clone();
        let nom = format!("fusion:{}", nom_materiau.as_deref().unwrap_or("?"));
        let mut e = monde.spawn((
            Mesh3d(meshes.add(fusion)),
            MeshMaterial3d(materiau),
            Transform::IDENTITY,
            Visibility::default(),
            Name::new(nom),
            ChildOf(frontiere),
        ));
        if let Some(n) = nom_materiau {
            e.insert(GltfMaterialName(n));
        }
        if let Some(a) = aabb {
            e.insert(a);
        }
        for c in &membres {
            monde.despawn(c.entite);
        }
        bilan.primitives_fusionnees += membres.len();
        bilan.maillages_crees += 1;
    }
    bilan
}

/// Nœud frontière de la primitive `e` et pose de `e` dans son repère. `None` : la primitive est sous un nœud `-col`,
/// ou la chaîne des parents est coupée.
fn groupe_de(monde: &World, e: Entity) -> Option<(Entity, Affine3A)> {
    // Primitive elle-même (nom « maillage.matériau » donné par Bevy) : `-col` dans le nom du maillage = collision.
    if monde.get::<Name>(e).is_some_and(|n| n.as_str().contains("-col")) {
        return None;
    }
    // Chaîne des ancêtres, du parent de la primitive à la racine de la scène.
    let mut chaine = Vec::new();
    let mut n = monde.get::<ChildOf>(e)?.parent();
    loop {
        let nom = monde.get::<Name>(n).map_or("", Name::as_str);
        if nom.contains("-col") {
            return None;
        }
        chaine.push(n);
        match monde.get::<ChildOf>(n) {
            Some(p) => n = p.parent(),
            None => break,
        }
    }
    let frontiere = *chaine.iter().find(|&&a| {
        let nom = monde.get::<Name>(a).map_or("", Name::as_str);
        est_frontiere(
            nom,
            monde.get::<GltfExtras>(a).is_some(),
            monde.get::<ChildOf>(a).is_none(),
        )
    })?;
    let mut pose = monde.get::<Transform>(e)?.compute_affine();
    for &a in chaine.iter().take_while(|&&a| a != frontiere) {
        pose = monde.get::<Transform>(a)?.compute_affine() * pose;
    }
    Some((frontiere, pose))
}

/// Attributs d'un maillage fusionnable (identifiant et format, triés). `None` : pas des triangles, données absentes
/// de la mémoire principale, cibles de morphose, ou position / normale / tangente dans un format que
/// [`transformer`] ne lit pas.
fn signature(m: &Mesh) -> Option<Vec<(MeshVertexAttributeId, VertexFormat)>> {
    if m.primitive_topology() != PrimitiveTopology::TriangleList || m.get_morph_targets().is_some() {
        return None;
    }
    let mut s: Vec<(MeshVertexAttributeId, VertexFormat)> =
        m.try_attributes().ok()?.map(|(a, _)| (a.id, a.format)).collect();
    s.sort_unstable_by_key(|(id, _)| *id);
    let format = |id: MeshVertexAttributeId| s.iter().find(|(i, _)| *i == id).map(|(_, f)| *f);
    if format(Mesh::ATTRIBUTE_POSITION.id) != Some(VertexFormat::Float32x3) {
        return None;
    }
    if format(Mesh::ATTRIBUTE_NORMAL.id).is_some_and(|f| f != VertexFormat::Float32x3)
        || format(Mesh::ATTRIBUTE_TANGENT.id).is_some_and(|f| f != VertexFormat::Float32x4)
    {
        return None;
    }
    Some(s)
}

/// Maillage `m` posé par `pose` (déterminant > 0) : positions, normales (inverse transposée, normalisées),
/// tangentes (signe gardé). Indices en `u32` (créés s'il n'y en a pas). `None` : données inaccessibles.
fn transformer(m: &Mesh, pose: Affine3A) -> Option<Mesh> {
    let mut m = m.clone();
    let normale = pose.matrix3.inverse().transpose();
    if let Some(VertexAttributeValues::Float32x3(p)) =
        m.try_attribute_mut_option(Mesh::ATTRIBUTE_POSITION).ok()?
    {
        for v in p.iter_mut() {
            *v = pose.transform_point3(Vec3::from_array(*v)).to_array();
        }
    }
    if let Some(VertexAttributeValues::Float32x3(n)) =
        m.try_attribute_mut_option(Mesh::ATTRIBUTE_NORMAL).ok()?
    {
        for v in n.iter_mut() {
            *v = (normale * Vec3::from_array(*v)).normalize_or_zero().to_array();
        }
    }
    if let Some(VertexAttributeValues::Float32x4(t)) =
        m.try_attribute_mut_option(Mesh::ATTRIBUTE_TANGENT).ok()?
    {
        for v in t.iter_mut() {
            let x = (pose.matrix3 * Vec3::new(v[0], v[1], v[2])).normalize_or_zero();
            *v = [x.x, x.y, x.z, v[3]];
        }
    }
    let indices: Vec<u32> = match m.try_indices_option().ok()? {
        Some(Indices::U16(i)) => i.iter().map(|&x| u32::from(x)).collect(),
        Some(Indices::U32(i)) => i.clone(),
        None => (0..u32::try_from(m.count_vertices()).ok()?).collect(),
    };
    m.try_insert_indices(Indices::U32(indices)).ok()?;
    Some(m)
}

/// Un seul maillage pour tous les `morceaux` (même signature, voir [`signature`]), chacun posé par sa pose. `None` :
/// liste vide, données inaccessibles ou fusion refusée par Bevy.
fn fusionner_maillages(morceaux: &[(&Mesh, Affine3A)]) -> Option<Mesh> {
    let mut it = morceaux.iter();
    let (m0, p0) = it.next()?;
    let mut fusion = transformer(m0, *p0)?;
    for (m, p) in it {
        let suivant = transformer(m, *p)?;
        fusion.merge(&suivant).ok()?;
    }
    Some(fusion)
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::asset::RenderAssetUsages;

    fn triangle() -> Mesh {
        Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
            .with_inserted_attribute(
                Mesh::ATTRIBUTE_POSITION,
                vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
            )
            .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, 0.0, 1.0]; 3])
            .with_inserted_indices(Indices::U16(vec![0, 1, 2]))
    }

    fn positions(m: &Mesh) -> Vec<[f32; 3]> {
        match m.attribute(Mesh::ATTRIBUTE_POSITION) {
            Some(VertexAttributeValues::Float32x3(p)) => p.clone(),
            _ => Vec::new(),
        }
    }

    #[test]
    fn frontieres_lues_dans_les_noms_et_les_extras() {
        assert!(est_frontiere("Superette_Door_01_R", false, false));
        assert!(est_frontiere("volet_cuisine", false, false));
        assert!(est_frontiere("Maison_LOD1", false, false));
        assert!(est_frontiere("PHARE_AV_G", false, false));
        assert!(est_frontiere("quelconque", true, false));
        assert!(est_frontiere("Scene", false, true));
        assert!(!est_frontiere("Mur_Est", false, false));
    }

    #[test]
    fn maillages_poses_puis_fusionnes() {
        let a = triangle();
        let b = triangle();
        let pose_b = Affine3A::from_scale_rotation_translation(
            Vec3::splat(2.0),
            Quat::from_rotation_y(std::f32::consts::FRAC_PI_2),
            Vec3::new(10.0, 0.0, 0.0),
        );
        let f = fusionner_maillages(&[(&a, Affine3A::IDENTITY), (&b, pose_b)]).expect("fusion");
        assert_eq!(f.count_vertices(), 6);
        let p = positions(&f);
        // Sommet (1, 0, 0) de b : ×2, quart de tour autour de +Y (+X → −Z), puis +10 en X.
        let attendu = Vec3::new(10.0, 0.0, -2.0);
        assert!((Vec3::from_array(p[4]) - attendu).length() < 1e-5, "{:?}", p[4]);
        match f.indices() {
            Some(Indices::U32(i)) => assert_eq!(i, &vec![0, 1, 2, 3, 4, 5]),
            autre => panic!("indices {autre:?}"),
        }
        // Normale (0, 0, 1) de b tournée d'un quart de tour : (1, 0, 0), unitaire malgré l'échelle.
        match f.attribute(Mesh::ATTRIBUTE_NORMAL) {
            Some(VertexAttributeValues::Float32x3(n)) => {
                assert!((Vec3::from_array(n[3]) - Vec3::X).length() < 1e-5, "{:?}", n[3]);
            }
            autre => panic!("normales {autre:?}"),
        }
    }

    #[test]
    fn signatures_differentes_refusees() {
        let sans_normale = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, vec![[0.0, 0.0, 0.0]; 3]);
        assert_ne!(signature(&triangle()), signature(&sans_normale));
        let lignes = Mesh::new(PrimitiveTopology::LineList, RenderAssetUsages::default())
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, vec![[0.0, 0.0, 0.0]; 2]);
        assert!(signature(&lignes).is_none());
    }

    /// Scène : racine → bâtiment (2 murs de même matériau, 1 vitre) + porte (2 morceaux) + `Mur-col`. Après fusion :
    /// un maillage pour les murs, la vitre seule, un maillage dans la porte, la collision intacte, tous les nœuds
    /// gardés.
    #[test]
    fn scene_fusionnee_par_groupe() {
        let mut meshes = Assets::<Mesh>::default();
        let mut materiaux = Assets::<StandardMaterial>::default();
        let beton = materiaux.add(StandardMaterial::default());
        let verre = materiaux.add(StandardMaterial::default());
        let mut w = World::new();
        let racine = w.spawn((Name::new("Scene"), Transform::IDENTITY)).id();
        let bat = w
            .spawn((
                Name::new("Batiment"),
                Transform::from_xyz(5.0, 0.0, 0.0),
                ChildOf(racine),
            ))
            .id();
        let porte = w
            .spawn((
                Name::new("Door_01"),
                Transform::from_xyz(1.0, 0.0, 0.0),
                GltfExtras {
                    value: r#"{"hinge_axis":"Y","open_angle_deg":90}"#.into(),
                },
                ChildOf(bat),
            ))
            .id();
        let col = w
            .spawn((Name::new("Mur-col"), Transform::IDENTITY, ChildOf(bat)))
            .id();
        let mut prim = |w: &mut World, parent: Entity, mat: &Handle<StandardMaterial>, x: f32| {
            w.spawn((
                Mesh3d(meshes.add(triangle())),
                MeshMaterial3d(mat.clone()),
                Transform::from_xyz(x, 0.0, 0.0),
                ChildOf(parent),
            ))
            .id()
        };
        prim(&mut w, bat, &beton, 0.0);
        prim(&mut w, bat, &beton, 3.0);
        prim(&mut w, bat, &verre, 0.0);
        prim(&mut w, porte, &beton, 0.0);
        prim(&mut w, porte, &beton, 0.5);
        let c1 = prim(&mut w, col, &beton, 0.0);
        let c2 = prim(&mut w, col, &beton, 1.0);

        let b = fusionner_monde(&mut w, &mut meshes);
        assert_eq!(b.primitives_fusionnees, 4);
        assert_eq!(b.maillages_crees, 2);
        let mut q = w.query::<(&Mesh3d, &ChildOf)>();
        let par_parent = |p: Entity, w: &World, q: &mut QueryState<(&Mesh3d, &ChildOf)>| {
            q.iter(w).filter(|(_, c)| c.parent() == p).count()
        };
        assert_eq!(par_parent(bat, &w, &mut q), 1 + 1, "murs fusionnés + vitre");
        assert_eq!(
            par_parent(porte, &w, &mut q),
            1,
            "porte : un maillage, dans la porte"
        );
        assert_eq!(par_parent(col, &w, &mut q), 2, "collision intacte");
        assert!(w.get_entity(c1).is_ok() && w.get_entity(c2).is_ok());
        // Les murs fusionnés sont dans le repère du bâtiment : 2e mur décalé de 3 m.
        let murs = q
            .iter(&w)
            .filter(|(_, c)| c.parent() == bat)
            .filter_map(|(m, _)| meshes.get(&m.0))
            .find(|m| m.count_vertices() == 6)
            .expect("murs fusionnés");
        let p = positions(murs);
        assert!((Vec3::from_array(p[4]) - Vec3::new(4.0, 0.0, 0.0)).length() < 1e-5);
    }
}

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
//! - nœud frontière aussi : pièce d'un objet cassable ([`est_piece_cassable`] : `MORCEAU_<n>`, `SOCLE`, `SOCK_*`,
//!   contrat de `mcf_destruction`). Chaque pièce garde ses maillages : après la rupture, son nœud bouge seul. Coût :
//!   un objet cassable a un maillage par pièce et par matériau, au lieu d'un par matériau ;
//! - modèle avec une peau (`skins`), primitive avec cibles de morphose, extras de primitive ou de maillage, pose
//!   miroir (déterminant < 0 : Bevy y met une copie du matériau à culling inversé), topologie autre que des
//!   triangles, attributs compressés ou absents de la mémoire principale.
//!
//! Coût : les maillages fusionnés s'ajoutent aux maillages d'origine (gardés par l'asset `Gltf`) en mémoire, par
//! fichier. Non mesuré.
//!
//! Dédoublonnage des matériaux (décision de Boss, 2026-12-15, avant la fusion) : un `StandardMaterial` identique à
//! un matériau déjà vu (mêmes valeurs, mêmes textures) est remplacé par lui dans la scène dérivée. Raison : chaque
//! matériau devient un `MateriauMeteo` (non « bindless »), donc un groupe de liaison et un lot de dessin par vue
//! (`prepare_preprocess_bind_groups`) ; 287 matériaux pour 73 bâtiments, surtout des doublons entre fichiers.
//! Texture identique : même asset (fichier d'image externe, cas des bâtiments : `_textures/*.jpg`), ou texture
//! incluse dans le `.glb` de même taille, même format et même contenu du niveau 0 (empreinte 64 bits). Un matériau
//! dont une texture n'a pas ses données en mémoire principale garde son asset.
//!
//! Réglages : [`ReglagesFusion`] (`fusion` et `dedoublonnage` ; les deux faux : la scène d'origine, comme avant ;
//! sert à la mesure avant / après de chaque piste).

use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::hash::BuildHasher;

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
    platform::hash::FixedState,
    prelude::*,
    reflect::{PartialReflect, ReflectRef},
    render::render_resource::TextureFormat,
    world_serialization::{WorldAsset, WorldAssetRoot},
};

use super::bati::niveau_lod;

/// Mots d'un nom de nœud qui désignent un ouvrant (mêmes mots que le jeu, `rtl_noyau::collision::MOTS_OUVRANT`).
const MOTS_OUVRANT: [&str; 4] = ["door", "shutter", "porte", "volet"];

/// Réglages de la scène dérivée. Les deux faux : chaque modèle garde sa scène d'origine.
#[derive(Resource, Debug, Clone, Copy)]
pub struct ReglagesFusion {
    /// Fusion des sous-maillages par matériau.
    pub fusion: bool,
    /// Matériaux identiques remplacés par un seul asset.
    pub dedoublonnage: bool,
}

impl Default for ReglagesFusion {
    fn default() -> Self {
        Self {
            fusion: true,
            dedoublonnage: true,
        }
    }
}

impl ReglagesFusion {
    /// Une scène dérivée est-elle à faire ?
    fn derivee(&self) -> bool {
        self.fusion || self.dedoublonnage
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
    /// Primitives dont le matériau a été remplacé par un matériau identique déjà vu.
    pub materiaux_remplaces: usize,
    /// Matériaux distincts vus par le dédoublonnage.
    pub materiaux_vus: usize,
    /// Matériaux gardés tels quels faute de clé (texture sans données côté CPU ou de format non lu).
    pub materiaux_sans_cle: usize,
}

impl BilanFusion {
    fn ajouter(&mut self, autre: BilanFusion) {
        self.fichiers += autre.fichiers;
        self.primitives_fusionnees += autre.primitives_fusionnees;
        self.maillages_crees += autre.maillages_crees;
        self.materiaux_remplaces += autre.materiaux_remplaces;
        self.materiaux_vus += autre.materiaux_vus;
        self.materiaux_sans_cle += autre.materiaux_sans_cle;
    }
}

/// Scènes dérivées déjà faites : scène d'origine → scène fusionnée. Identifiants seulement : la scène fusionnée vit
/// tant qu'une pose la tient ([`WorldAssetRoot`]) ; ensuite elle est refaite à la pose suivante.
#[derive(Resource, Default)]
struct ScenesFusionnees(HashMap<AssetId<WorldAsset>, AssetId<WorldAsset>>);

/// Mémoire du dédoublonnage : clé de chaque image et de chaque matériau déjà lus (`None` : pas de clé, asset
/// gardé), matériau de référence par clé. Identifiants seulement : un matériau de référence disparu est remplacé
/// par le suivant de même clé.
#[derive(Resource, Default)]
struct MateriauxUniques {
    images: HashMap<AssetId<Image>, Option<String>>,
    materiaux: HashMap<AssetId<StandardMaterial>, Option<String>>,
    reference: HashMap<String, AssetId<StandardMaterial>>,
}

/// Racine d'un modèle à poser : à la place de [`WorldAssetRoot`]. Quand le `.glb` est chargé, [`McfFusionPlugin`]
/// pose sur la racine la scène fusionnée (ou la scène d'origine, voir le module). Le composant reste sur la racine :
/// il tient les assets d'origine tant que le modèle vit.
#[derive(Component, Debug, Clone)]
pub struct ModeleAFusionner {
    gltf: Handle<Gltf>,
}

impl ModeleAFusionner {
    /// Charge le `.glb` `chemin` (son asset `Gltf` seulement ; la scène 0 est prise dans `Gltf::scenes` quand il est
    /// chargé).
    ///
    /// Un seul `load` par fichier (C-2026-12-16-E6) : charger aussi `chemin#Scene0` lançait une 2e tâche de
    /// chargement du même `.glb` (Bevy #10549 : la 2e ne voit pas encore l'entrée de la 1re). Le fichier était lu et
    /// décodé deux fois, et le 2e chargement remplaçait les textures incluses déjà munies de mipmaps (moiré des
    /// maisons Panics).
    pub fn charger(assets: &AssetServer, chemin: impl Into<AssetPath<'static>>) -> Self {
        Self {
            gltf: assets.load(chemin.into()),
        }
    }

    /// Asset `Gltf` du modèle.
    pub fn gltf(&self) -> &Handle<Gltf> {
        &self.gltf
    }
}

/// Fusion des sous-maillages des modèles posés avec [`ModeleAFusionner`].
///
/// Hôte sans glTF ni scènes (tests, serveur sans rendu : `MinimalPlugins` + `AssetPlugin`) : la fusion ne tourne
/// pas, aucun modèle n'est posé, et rien ne panique (Bevy panique sur un `Res` absent ; CI prod du jeu,
/// 2026-12-15).
pub struct McfFusionPlugin;

impl Plugin for McfFusionPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<ReglagesFusion>()
            .init_resource::<BilanFusion>()
            .init_resource::<ScenesFusionnees>()
            .init_resource::<MateriauxUniques>()
            .add_systems(
                Update,
                poser_scenes
                    .run_if(resource_exists::<Assets<Gltf>>)
                    .run_if(resource_exists::<Assets<WorldAsset>>),
            );
    }
}

/// Modèle dont le `.glb` n'a pas pu être chargé ou n'a pas de scène : plus rien n'est tenté (l'erreur est dans le
/// journal de Bevy, ou écrite ici une fois).
#[derive(Component, Debug, Clone, Copy)]
pub struct ModeleSansScene;

/// Pose la scène (fusionnée si possible) sur chaque racine en attente dont le `.glb` est chargé.
#[allow(clippy::too_many_arguments)]
fn poser_scenes(
    mut commands: Commands,
    attente: Query<(Entity, &ModeleAFusionner), (Without<WorldAssetRoot>, Without<ModeleSansScene>)>,
    serveur: Res<AssetServer>,
    reglages: Res<ReglagesFusion>,
    registre: Res<AppTypeRegistry>,
    gltfs: Res<Assets<Gltf>>,
    mut scenes: ResMut<Assets<WorldAsset>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materiaux: ResMut<Assets<StandardMaterial>>,
    images: Res<Assets<Image>>,
    mut uniques: ResMut<MateriauxUniques>,
    mut faites: ResMut<ScenesFusionnees>,
    mut bilan: ResMut<BilanFusion>,
) {
    for (e, m) in &attente {
        if serveur.recursive_dependency_load_state(&m.gltf).is_failed() {
            // Erreur déjà écrite par Bevy (fichier absent ou invalide) : le modèle reste vide.
            commands.entity(e).insert(ModeleSansScene);
            continue;
        }
        if !serveur.is_loaded_with_dependencies(&m.gltf) {
            continue;
        }
        let Some(gltf) = gltfs.get(&m.gltf) else {
            continue;
        };
        let Some(origine) = gltf.scenes.first().cloned() else {
            warn!(
                "fusion : {:?} n'a pas de scène, modèle laissé vide",
                serveur.get_path(&m.gltf)
            );
            commands.entity(e).insert(ModeleSansScene);
            continue;
        };
        if !reglages.derivee() {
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
        let derivee = if gltf.skins.is_empty() {
            let mut ctx = Derivation {
                reglages: *reglages,
                meshes: &mut meshes,
                materiaux: &mut materiaux,
                images: &images,
                serveur: &serveur,
                uniques: &mut uniques,
            };
            deriver(&origine, &registre, &mut scenes, &mut ctx)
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
            "fusion : {:?}, {} matériaux remplacés, {} primitives en {} maillages",
            serveur.get_path(&m.gltf),
            b.materiaux_remplaces,
            b.primitives_fusionnees,
            b.maillages_crees
        );
        bilan.ajouter(b);
        if bilan.fichiers.is_power_of_two() || bilan.fichiers.is_multiple_of(50) {
            info!("fusion, bilan cumulé : {:?}", *bilan);
        }
        faites.0.insert(origine.id(), derivee.id());
        commands.entity(e).insert(WorldAssetRoot(derivee));
    }
}

/// Ressources d'une dérivation de scène.
struct Derivation<'a> {
    reglages: ReglagesFusion,
    meshes: &'a mut Assets<Mesh>,
    materiaux: &'a mut Assets<StandardMaterial>,
    images: &'a Assets<Image>,
    serveur: &'a AssetServer,
    uniques: &'a mut MateriauxUniques,
}

/// Copie de la scène `origine`, matériaux dédoublonnés puis primitives fusionnées (selon les réglages). `None` :
/// scène absente ou copie refusée par la réflexion.
fn deriver(
    origine: &Handle<WorldAsset>,
    registre: &AppTypeRegistry,
    scenes: &mut Assets<WorldAsset>,
    ctx: &mut Derivation,
) -> Option<(Handle<WorldAsset>, BilanFusion)> {
    let copie = match scenes.get(origine)?.clone_with(registre) {
        Ok(c) => c,
        Err(err) => {
            warn!("fusion : copie de scène refusée ({err}), modèle gardé sans fusion");
            return None;
        }
    };
    let mut monde = copie.world;
    let dedoublonnage = if ctx.reglages.dedoublonnage {
        dedoublonner_monde(&mut monde, ctx)
    } else {
        Dedoublonnage::default()
    };
    let mut b = if ctx.reglages.fusion {
        fusionner_monde(&mut monde, ctx.meshes)
    } else {
        BilanFusion::default()
    };
    b.fichiers = 1;
    b.materiaux_remplaces = dedoublonnage.remplaces;
    b.materiaux_vus = dedoublonnage.vus;
    b.materiaux_sans_cle = dedoublonnage.sans_cle;
    Some((scenes.add(WorldAsset::new(monde)), b))
}

/// Compte d'un dédoublonnage : primitives modifiées, matériaux distincts vus, matériaux sans clé.
#[derive(Default)]
struct Dedoublonnage {
    remplaces: usize,
    vus: usize,
    sans_cle: usize,
}

/// Remplace dans le monde d'une scène chaque `StandardMaterial` par le matériau de référence de même clé
/// ([`cle_materiau`]) ; le premier vu d'une clé devient la référence.
fn dedoublonner_monde(monde: &mut World, ctx: &mut Derivation) -> Dedoublonnage {
    let mut compte = Dedoublonnage::default();
    let mut q = monde.query::<&mut MeshMaterial3d<StandardMaterial>>();
    let ids: Vec<AssetId<StandardMaterial>> = q.iter(monde).map(|m| m.0.id()).collect();
    // Matériau à poser par matériau d'origine (calculé une fois par matériau de la scène).
    let mut remplacement: HashMap<AssetId<StandardMaterial>, Handle<StandardMaterial>> = HashMap::new();
    let mut vus = HashSet::new();
    for id in ids {
        if !vus.insert(id) {
            continue;
        }
        let cle = match ctx.uniques.materiaux.get(&id) {
            Some(c) => c.clone(),
            None => {
                let Some(m) = ctx.materiaux.get(id) else {
                    continue;
                };
                let (images, serveur, cache) = (ctx.images, ctx.serveur, &mut ctx.uniques.images);
                let mut cle_img = |i: AssetId<Image>| -> Option<String> {
                    cache
                        .entry(i)
                        .or_insert_with(|| {
                            let fichier = serveur.get_path(i).is_some_and(|p| p.label().is_none());
                            cle_image(i, images, fichier)
                        })
                        .clone()
                };
                let c = cle_materiau(m, &mut cle_img);
                ctx.uniques.materiaux.insert(id, c.clone());
                c
            }
        };
        let Some(cle) = cle else {
            compte.sans_cle += 1;
            continue;
        };
        let reference = ctx
            .uniques
            .reference
            .get(&cle)
            .and_then(|r| ctx.materiaux.get_strong_handle(*r));
        match reference {
            Some(r) if r.id() != id => {
                remplacement.insert(id, r);
            }
            Some(_) => {}
            None => {
                ctx.uniques.reference.insert(cle, id);
            }
        }
    }
    compte.vus = vus.len();
    for mut m in q.iter_mut(monde) {
        if let Some(r) = remplacement.get(&m.0.id()) {
            m.0 = r.clone();
            compte.remplaces += 1;
        }
    }
    compte
}

/// Clé d'une image pour le dédoublonnage. `fichier` : asset d'un fichier d'image (chemin sans étiquette) : même
/// fichier = même asset, la clé est son identifiant. Sinon (texture incluse dans un `.glb`) : taille, format et
/// empreinte du niveau 0 (le calcul des mipmaps de `mipmaps_modeles` ajoute des niveaux après le niveau 0 sans le
/// changer : même clé avant et après). `None` : données absentes, ou format dont la taille du niveau 0 n'est pas
/// connue ici.
fn cle_image(id: AssetId<Image>, images: &Assets<Image>, fichier: bool) -> Option<String> {
    if fichier {
        return Some(format!("a:{id:?}"));
    }
    let image = images.get(id)?;
    let data = image.data.as_ref()?;
    let d = &image.texture_descriptor;
    let (l, h) = (d.size.width as usize, d.size.height as usize);
    let n = if d.mip_level_count == 1 && d.size.depth_or_array_layers == 1 {
        data.len()
    } else if matches!(
        d.format,
        TextureFormat::Rgba8UnormSrgb | TextureFormat::Rgba8Unorm
    ) && d.size.depth_or_array_layers == 1
    {
        l * h * 4
    } else {
        return None;
    };
    let niveau0 = data.get(..n)?;
    let empreinte = FixedState::with_seed(0x6d63_665f_7465_7874).hash_one(niveau0);
    Some(format!("c:{l}x{h}:{:?}:{n}:{empreinte:016x}", d.format))
}

/// Clé d'un matériau : toutes ses valeurs lues par réflexion (dans l'ordre des champs), `cull_mode` (ignoré par la
/// réflexion de Bevy) et la clé de chaque texture (`cle_img`). Deux matériaux de même clé se dessinent pareil.
/// `None` : une texture sans clé (asset gardé tel quel).
fn cle_materiau(
    m: &StandardMaterial,
    cle_img: &mut impl FnMut(AssetId<Image>) -> Option<String>,
) -> Option<String> {
    let ReflectRef::Struct(s) = m.reflect_ref() else {
        return None;
    };
    let mut cle = format!("cull_mode:{:?};", m.cull_mode);
    for i in 0..s.field_len() {
        let (Some(nom), Some(champ)) = (s.name_at(i), s.field_at(i)) else {
            return None;
        };
        if let Some(texture) = champ.try_downcast_ref::<Option<Handle<Image>>>() {
            match texture {
                Some(h) => {
                    let c = cle_img(h.id())?;
                    let _ = write!(cle, "{nom}:{c};");
                }
                None => {
                    let _ = write!(cle, "{nom}:-;");
                }
            }
        } else {
            let _ = write!(cle, "{nom}:{champ:?};");
        }
    }
    Some(cle)
}

/// Le nœud `e` (nom `nom`) borne-t-il un groupe de fusion ? Voir le module.
fn est_frontiere(nom: &str, extras: bool, racine: bool) -> bool {
    if extras || racine || niveau_lod(nom).is_some() || nom.starts_with("PHARE_") || est_piece_cassable(nom) {
        return true;
    }
    let n = nom.to_ascii_lowercase();
    MOTS_OUVRANT.iter().any(|m| n.contains(m))
}

/// Le nom est-il celui d'une pièce d'un objet cassable (contrat de `mcf_destruction`, `objets-dynamiques.md` § 2) ?
/// `MORCEAU_<n>` (des chiffres seulement), `SOCLE`, ou un socket `SOCK_*`. Noms exacts, en majuscules.
fn est_piece_cassable(nom: &str) -> bool {
    nom == "SOCLE"
        || nom.starts_with("SOCK_")
        || nom
            .strip_prefix("MORCEAU_")
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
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

    fn image(octets: u8) -> Image {
        Image::new_fill(
            bevy::render::render_resource::Extent3d {
                width: 2,
                height: 2,
                depth_or_array_layers: 1,
            },
            bevy::render::render_resource::TextureDimension::D2,
            &[octets, 0, 0, 255],
            TextureFormat::Rgba8UnormSrgb,
            RenderAssetUsages::default(),
        )
    }

    /// C-2026-12-16-E6 : un seul chargement par `.glb` (le `Gltf`), pas de 2e tâche pour `#Scene0`.
    #[test]
    fn un_seul_chargement_par_fichier() {
        use bevy::asset::io::memory::{Dir, MemoryAssetReader};
        use bevy::asset::io::{AssetSourceBuilder, AssetSourceId};

        let dossier = Dir::default();
        let mut app = App::new();
        app.register_asset_source(
            AssetSourceId::Default,
            AssetSourceBuilder::new(move || {
                Box::new(MemoryAssetReader {
                    root: dossier.clone(),
                })
            }),
        )
        .add_plugins((
            bevy::app::TaskPoolPlugin::default(),
            AssetPlugin {
                watch_for_changes_override: Some(false),
                use_asset_processor_override: Some(false),
                ..default()
            },
        ))
        .init_asset::<Gltf>()
        .init_asset::<WorldAsset>();
        let serveur = app.world().resource::<AssetServer>().clone();
        let m = ModeleAFusionner::charger(&serveur, "batiments/maison.glb");
        assert_eq!(
            serveur.get_path(m.gltf()).map(|p| p.to_string()),
            Some("batiments/maison.glb".into())
        );
        assert!(
            serveur
                .get_handle::<WorldAsset>(GltfAssetLabel::Scene(0).from_asset("batiments/maison.glb"))
                .is_none(),
            "la scène 0 ne doit pas être chargée à part"
        );
    }

    #[test]
    fn materiaux_identiques_meme_cle() {
        let mut images = Assets::<Image>::default();
        let (a, b, c) = (
            images.add(image(10)),
            images.add(image(10)),
            images.add(image(200)),
        );
        let mut cle_img = |i: AssetId<Image>| cle_image(i, &images, false);
        let mat = |t: &Handle<Image>| StandardMaterial {
            base_color_texture: Some(t.clone()),
            perceptual_roughness: 0.7,
            ..default()
        };
        let ka = cle_materiau(&mat(&a), &mut cle_img).expect("clé");
        // Autre asset, même contenu : même clé.
        assert_eq!(Some(&ka), cle_materiau(&mat(&b), &mut cle_img).as_ref());
        // Contenu différent, valeur différente, culling différent : clés différentes.
        assert_ne!(Some(&ka), cle_materiau(&mat(&c), &mut cle_img).as_ref());
        let mut rugueux = mat(&a);
        rugueux.perceptual_roughness = 0.8;
        assert_ne!(Some(&ka), cle_materiau(&rugueux, &mut cle_img).as_ref());
        let mut sans_culling = mat(&a);
        sans_culling.cull_mode = None;
        assert_ne!(Some(&ka), cle_materiau(&sans_culling, &mut cle_img).as_ref());
        // Texture sans données : pas de clé.
        let vide = Handle::<Image>::default();
        assert!(cle_materiau(&mat(&vide), &mut cle_img).is_none());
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
        // Pièces d'un objet cassable (étape 9a de la destruction) : noms exacts du contrat.
        for nom in [
            "MORCEAU_1",
            "MORCEAU_32",
            "SOCLE",
            "SOCK_LUMIERE",
            "SOCK_LUMIERE_2",
        ] {
            assert!(est_frontiere(nom, false, false), "{nom}");
        }
        for nom in [
            "MORCEAU_",
            "MORCEAU_A",
            "MORCEAU_1b",
            "Morceau_1",
            "GROS_MORCEAU_1",
            "SOCLE_2",
            "Socle",
            "SOCK",
            "tete",
            "lampadaire_fixture",
        ] {
            assert!(!est_frontiere(nom, false, false), "{nom}");
        }
    }

    /// Étape 9a de la destruction (C-2026-12-19-F1) : arbre du lampadaire d'essai de `mcf_destruction`
    /// (`fixture::lampadaire`), un seul matériau. Avec les noms du contrat, le socle et le mât gardent chacun leur
    /// maillage : le nœud `MORCEAU_1` bouge seul après la rupture, avec sa tête. Avec d'autres noms : la fusion
    /// d'avant, un seul maillage pour l'objet. Les `-col` ne changent pas.
    #[test]
    fn pieces_cassables_gardees_hors_de_la_fusion_de_l_objet() {
        // Rend, pour chaque entité maillée après la fusion : nom du parent et positions ; triées par nom. Et le bilan.
        let fusionner = |socle: &str, mat: &str, socket: &str| {
            let mut meshes = Assets::<Mesh>::default();
            let mut materiaux = Assets::<StandardMaterial>::default();
            let metal = materiaux.add(StandardMaterial::default());
            let mut w = World::new();
            let noeud = |w: &mut World, nom: &str, parent: Option<Entity>, y: f32| {
                let e = w
                    .spawn((Name::new(nom.to_owned()), Transform::from_xyz(0.0, y, 0.0)))
                    .id();
                if let Some(p) = parent {
                    w.entity_mut(e).insert(ChildOf(p));
                }
                e
            };
            let scene = noeud(&mut w, "Scene", None, 0.0);
            let objet = noeud(&mut w, "lampadaire_fixture", Some(scene), 0.0);
            let col_objet = noeud(&mut w, "lampadaire_fixture-col", Some(objet), 0.0);
            let n_socle = noeud(&mut w, socle, Some(objet), 0.0);
            let col_socle = noeud(&mut w, &format!("{socle}-col"), Some(n_socle), 0.0);
            let n_mat = noeud(&mut w, mat, Some(objet), 0.3);
            let tete = noeud(&mut w, "tete", Some(n_mat), 7.6);
            let col_mat = noeud(&mut w, &format!("{mat}-col"), Some(n_mat), 0.0);
            noeud(&mut w, socket, Some(tete), 0.0);
            // Une primitive par nœud qui a un maillage dans la fixture.
            for parent in [col_objet, n_socle, col_socle, n_mat, tete, col_mat] {
                w.spawn((
                    Mesh3d(meshes.add(triangle())),
                    MeshMaterial3d(metal.clone()),
                    Transform::IDENTITY,
                    ChildOf(parent),
                ));
            }
            let bilan = fusionner_monde(&mut w, &mut meshes);
            let mut q = w.query::<(&Mesh3d, &ChildOf)>();
            let mut maillages: Vec<(String, Vec<[f32; 3]>)> = q
                .iter(&w)
                .map(|(m, c)| {
                    let nom = w.get::<Name>(c.parent()).map_or("", Name::as_str).to_owned();
                    (nom, meshes.get(&m.0).map(positions).unwrap_or_default())
                })
                .collect();
            maillages.sort_by_key(|(nom, _)| nom.clone());
            (maillages, bilan)
        };
        let resume = |m: &[(String, Vec<[f32; 3]>)]| -> Vec<(String, usize)> {
            m.iter().map(|(nom, p)| (nom.clone(), p.len())).collect()
        };
        let attendu = |t: &[(&str, usize)]| -> Vec<(String, usize)> {
            t.iter().map(|(nom, n)| ((*nom).to_owned(), *n)).collect()
        };
        let visibles =
            |m: &[(String, Vec<[f32; 3]>)]| m.iter().filter(|(nom, _)| !nom.contains("-col")).count();

        // Noms du contrat : le socle garde son maillage, le mât et sa tête font un maillage sous `MORCEAU_1`.
        let (apres, bilan) = fusionner("SOCLE", "MORCEAU_1", "SOCK_LUMIERE");
        assert_eq!(
            resume(&apres),
            attendu(&[
                ("MORCEAU_1", 6),
                ("MORCEAU_1-col", 3),
                ("SOCLE", 3),
                ("SOCLE-col", 3),
                ("lampadaire_fixture-col", 3),
            ])
        );
        assert_eq!((bilan.primitives_fusionnees, bilan.maillages_crees), (2, 1));
        // Le maillage du mât est dans le repère de `MORCEAU_1` : la tête y est à 7,6 m, sans les 0,3 m du nœud.
        let p = &apres[0].1;
        let contient = |v: Vec3| p.iter().any(|x| (Vec3::from_array(*x) - v).length() < 1e-5);
        assert!(
            contient(Vec3::new(1.0, 0.0, 0.0)) && contient(Vec3::new(1.0, 7.6, 0.0)),
            "{p:?}"
        );

        // Mêmes nœuds sous d'autres noms : la fusion d'avant l'étape 9a, un seul maillage sous la racine de la scène.
        let (avant, bilan) = fusionner("Pied", "Mat", "Attache");
        assert_eq!(
            resume(&avant),
            attendu(&[
                ("Mat-col", 3),
                ("Pied-col", 3),
                ("Scene", 9),
                ("lampadaire_fixture-col", 3),
            ])
        );
        assert_eq!((bilan.primitives_fusionnees, bilan.maillages_crees), (3, 1));
        // Mesure brute de l'étape 9a.
        eprintln!(
            "lampadaire d'essai, entités maillées hors -col : {} avant, {} après",
            visibles(&avant),
            visibles(&apres)
        );
        assert_eq!((visibles(&avant), visibles(&apres)), (1, 2));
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
    /// un maillage pour les murs, sous la racine (« Batiment » n'est pas une frontière), la vitre seule à sa place,
    /// un maillage dans la porte, la collision intacte, tous les nœuds gardés.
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
        assert_eq!(par_parent(bat, &w, &mut q), 1, "vitre seule, à sa place");
        assert_eq!(
            par_parent(racine, &w, &mut q),
            1,
            "murs fusionnés, sous la frontière"
        );
        assert_eq!(
            par_parent(porte, &w, &mut q),
            1,
            "porte : un maillage, dans la porte"
        );
        assert_eq!(par_parent(col, &w, &mut q), 2, "collision intacte");
        assert!(w.get_entity(c1).is_ok() && w.get_entity(c2).is_ok());
        // Les murs fusionnés sont dans le repère de la racine : bâtiment à 5 m, 2e mur décalé de 3 m.
        let murs = q
            .iter(&w)
            .filter(|(_, c)| c.parent() == racine)
            .filter_map(|(m, _)| meshes.get(&m.0))
            .find(|m| m.count_vertices() == 6)
            .expect("murs fusionnés");
        let p = positions(murs);
        assert!((Vec3::from_array(p[4]) - Vec3::new(9.0, 0.0, 0.0)).length() < 1e-5);
    }
}

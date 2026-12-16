//! Mipmaps des textures des modèles `.glb` (E-41 c).
//!
//! Le chargeur glTF de Bevy ne crée pas de mipmaps : une façade en brique vue de loin scintille (moiré, défaut vu
//! dans E-39). Ce plugin calcule la chaîne de mipmaps des textures des modèles posés, dans des tâches de fond (pas
//! d'à-coup de l'image). Textures visées, sous les dossiers donnés : celles incluses dans un `.glb`
//! (`…glb#Texture<n>`) et les fichiers d'image auxquels un `.glb` renvoie (cas des bâtiments :
//! `batiments/_textures/*.jpg`). Puis :
//! - remplace les données de l'image (niveaux concaténés, [`super::mipmaps`] : moyenne 2 × 2 en lumière linéaire pour
//!   une texture sRGB) ;
//! - passe l'échantillonneur en trilinéaire (le `minFilter` d'un glTF sans mipmaps les ignorerait), filtrage
//!   anisotrope × 8 si le grossissement est linéaire ;
//! - marque modifiés les matériaux qui utilisent l'image (`StandardMaterial` et matériau météo), pour que leur
//!   groupe de liaison prenne la nouvelle texture.
//!
//! Texture de couleur d'un matériau à découpe alpha (`AlphaMode::Mask` : feuillage, grillage) : chaîne
//! [`super::mipmaps_decoupe`] (couverture alpha conservée, couleur moyennée avec l'alpha pour poids ; N3-1, forêt
//! sombre et creuse de loin). Le matériau peut arriver après l'image (fichier d'image externe chargé avant le `.glb`) :
//! une image faite sans seuil puis prise par un matériau à découpe est refaite depuis son niveau 0.
//!
//! Formats traités : RGBA 8 bits (sRGB ou linéaire), ce que donnent les PNG et JPEG des `.glb`. Un autre format est
//! compté dans [`MipmapsModeles::nb_ignorees`] et laissé tel quel.

use std::collections::{HashMap, HashSet};

use bevy::{
    image::{ImageFilterMode, ImageSampler, ImageSamplerDescriptor},
    prelude::*,
    render::render_resource::TextureFormat,
    tasks::{AsyncComputeTaskPool, Task, futures::check_ready},
};
use mcf_meteo::MateriauMeteo;

use super::{mipmaps, mipmaps_decoupe};

/// Mipmaps des textures des modèles chargés depuis les dossiers de [`DossiersModeles`]. [`super::McfBatiPlugin`]
/// l'ajoute et tient les dossiers à jour d'après [`super::ReglagesBati`] ; un autre hôte (éditeur) pose lui-même
/// [`DossiersModeles`].
pub struct McfMipmapsModelesPlugin;

impl Plugin for McfMipmapsModelesPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<DossiersModeles>()
            .init_resource::<MipmapsModeles>()
            .add_systems(Update, (lancer, appliquer).chain());
    }
}

/// Dossiers d'assets des modèles (chemins de l'hôte, ex. `batiments`, `bibliotheque`) : seules les textures de leurs
/// `.glb` reçoivent des mipmaps. Vide : rien n'est traité.
#[derive(Resource, Debug, Clone, Default, PartialEq)]
pub struct DossiersModeles(pub Vec<String>);

/// Image en cours de traitement.
struct Tache {
    id: AssetId<Image>,
    /// Taille au lancement.
    taille: (u32, u32),
    /// Nombre de niveaux de l'image au lancement (1 pour une image neuve, plus pour une chaîne refaite).
    niveaux: u32,
    /// Seuil de découpe alpha, si la chaîne le conserve.
    decoupe: Option<f32>,
    /// Chaîne de mipmaps calculée en tâche de fond.
    calcul: Task<Option<(Vec<u8>, u32)>>,
}

/// État des mipmaps des modèles (diagnostic : voir_monde, essais).
#[derive(Resource, Default)]
pub struct MipmapsModeles {
    taches: Vec<Tache>,
    /// Images dont la chaîne est faite (ou en cours) sans seuil de découpe : refaites si un matériau à découpe les
    /// prend ensuite.
    sans_decoupe: HashSet<AssetId<Image>>,
    nb_faites: usize,
    nb_decoupe: usize,
    nb_ignorees: usize,
    nb_sans_donnees: usize,
    /// Images dont une chaîne a été posée (pour reconnaître un remplacement).
    deja_faites: HashSet<AssetId<Image>>,
    nb_refaites: usize,
}

impl MipmapsModeles {
    /// Images dont la chaîne est en cours de calcul.
    pub fn en_cours(&self) -> usize {
        self.taches.len()
    }

    /// Chaînes posées dans les images (une image refaite avec son seuil de découpe compte deux fois).
    pub fn nb_faites(&self) -> usize {
        self.nb_faites
    }

    /// Chaînes faites avec la couverture alpha conservée (textures de matériaux à découpe), comprises dans
    /// [`Self::nb_faites`].
    pub fn nb_decoupe(&self) -> usize {
        self.nb_decoupe
    }

    /// Images laissées sans mipmaps (format autre que RGBA 8 bits).
    pub fn nb_ignorees(&self) -> usize {
        self.nb_ignorees
    }

    /// Images laissées sans mipmaps parce que leurs données ne sont plus en mémoire principale (image chargée pour
    /// le GPU seulement). Avertissement au chargement (C-2026-12-16-E3 : ce cas était silencieux).
    pub fn nb_sans_donnees(&self) -> usize {
        self.nb_sans_donnees
    }

    /// Images déjà faites, remplacées ensuite par un nouveau chargement sans mipmaps, puis refaites
    /// (C-2026-12-16-E6 : 2e chargement d'un même `.glb`). Preuve en jeu que le cas arrive.
    pub fn nb_refaites(&self) -> usize {
        self.nb_refaites
    }

    /// Lance le calcul de la chaîne de `image` depuis son niveau 0 ; une tâche déjà en cours pour elle est abandonnée.
    fn lancer(&mut self, id: AssetId<Image>, image: &Image, decoupe: Option<f32>) {
        self.taches.retain(|t| t.id != id);
        let srgb = match image.texture_descriptor.format {
            TextureFormat::Rgba8UnormSrgb => true,
            TextureFormat::Rgba8Unorm => false,
            _ => {
                self.nb_ignorees += 1;
                self.sans_decoupe.remove(&id);
                return;
            }
        };
        let (l, h) = (image.width(), image.height());
        // Niveau 0 = début des données, chaîne déjà faite ou non.
        let Some(niveau_0) = image
            .data
            .as_ref()
            .and_then(|d| d.get(..l as usize * h as usize * 4))
            .map(<[u8]>::to_vec)
        else {
            self.nb_sans_donnees += 1;
            warn!(
                "mipmaps des modèles : image {id:?} sans données en mémoire principale, laissée sans mipmaps"
            );
            return;
        };
        let diagnostic = diagnostic_niveaux();
        let calcul = AsyncComputeTaskPool::get().spawn(async move {
            let chaine = match decoupe {
                Some(seuil) => mipmaps_decoupe(&niveau_0, l, h, srgb, seuil),
                None => mipmaps(&niveau_0, l, h, srgb),
            };
            match (chaine, diagnostic) {
                (Some((mut c, n)), true) => {
                    colorier_niveaux(&mut c, l, h);
                    Some((c, n))
                }
                (c, _) => c,
            }
        });
        if decoupe.is_some() {
            self.sans_decoupe.remove(&id);
        } else {
            self.sans_decoupe.insert(id);
        }
        self.taches.push(Tache {
            id,
            taille: (l, h),
            niveaux: image.texture_descriptor.mip_level_count,
            decoupe,
            calcul,
        });
    }
}

/// Variable d'environnement du diagnostic des niveaux ([`colorier_niveaux`]).
pub const VARIABLE_DIAGNOSTIC: &str = "MCF_DIAG_MIP";

/// Diagnostic demandé : `MCF_DIAG_MIP=1` (lu à chaque image traitée ; essai seulement).
fn diagnostic_niveaux() -> bool {
    std::env::var(VARIABLE_DIAGNOSTIC).is_ok_and(|v| v == "1")
}

/// Couleur unie du niveau `k` en diagnostic (RGBA) : 0 rouge, 1 orange, 2 jaune, 3 vert, 4 cyan, 5 bleu, 6 violet,
/// 7 et plus blanc. Une capture montre le niveau que le GPU lit vraiment (C-2026-12-16-E3, moiré de la brique).
pub const COULEURS_NIVEAUX: [[u8; 4]; 8] = [
    [255, 0, 0, 255],
    [255, 128, 0, 255],
    [255, 255, 0, 255],
    [0, 255, 0, 255],
    [0, 255, 255, 255],
    [0, 0, 255, 255],
    [160, 0, 255, 255],
    [255, 255, 255, 255],
];

/// Remplace chaque niveau de la chaîne (`l × h` au niveau 0, niveaux concaténés) par sa couleur de
/// [`COULEURS_NIVEAUX`] ; l'alpha d'origine est gardé (découpe).
pub fn colorier_niveaux(chaine: &mut [u8], l: u32, h: u32) {
    let (mut l, mut h) = (l as usize, h as usize);
    let mut debut = 0;
    let mut k = 0;
    loop {
        let fin = (debut + l * h * 4).min(chaine.len());
        let c = COULEURS_NIVEAUX[k.min(COULEURS_NIVEAUX.len() - 1)];
        for p in chaine[debut..fin].as_chunks_mut::<4>().0 {
            p[..3].copy_from_slice(&c[..3]);
        }
        if fin >= chaine.len() || (l == 1 && h == 1) {
            break;
        }
        debut = fin;
        (l, h) = ((l / 2).max(1), (h / 2).max(1));
        k += 1;
    }
}

/// L'image `chemin` est-elle une texture de modèle de l'un des `dossiers` : texture incluse dans un `.glb` /
/// `.gltf`, ou fichier d'image (PNG, JPEG, WebP) ?
fn texture_de_modele(chemin: &bevy::asset::AssetPath, dossiers: &[String]) -> bool {
    let ext = |noms: &[&str]| {
        chemin
            .path()
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| noms.iter().any(|n| e.eq_ignore_ascii_case(n)))
    };
    let texture = match chemin.label() {
        Some(l) => l.starts_with("Texture") && ext(&["glb", "gltf"]),
        None => ext(&["png", "jpg", "jpeg", "webp"]),
    };
    texture && dossiers.iter().any(|d| chemin.path().starts_with(d))
}

/// Échantillonneur trilinéaire, mêmes modes d'adressage ; anisotrope × 8 si le grossissement est linéaire (wgpu
/// exige alors les trois filtres linéaires).
pub fn trilineaire(s: &ImageSampler) -> ImageSampler {
    let mut d = match s {
        ImageSampler::Descriptor(d) => d.clone(),
        ImageSampler::Default => ImageSamplerDescriptor::default(),
    };
    d.min_filter = ImageFilterMode::Linear;
    d.mipmap_filter = ImageFilterMode::Linear;
    if d.mag_filter == ImageFilterMode::Linear {
        d.anisotropy_clamp = d.anisotropy_clamp.max(8);
    }
    ImageSampler::Descriptor(d)
}

/// Texture de couleur et seuil d'un matériau à découpe alpha.
fn decoupe(m: &StandardMaterial) -> Option<(AssetId<Image>, f32)> {
    match (m.alpha_mode, &m.base_color_texture) {
        (AlphaMode::Mask(seuil), Some(t)) => Some((t.id(), seuil)),
        _ => None,
    }
}

/// Seuil de découpe de chaque texture de couleur des matériaux à découpe (`StandardMaterial` et matériau météo).
fn seuils_decoupe<'a>(materiaux: impl Iterator<Item = &'a StandardMaterial>) -> HashMap<AssetId<Image>, f32> {
    materiaux.filter_map(decoupe).collect()
}

/// Lance le calcul des mipmaps des textures de modèles nouvellement chargées, et refait celles qu'un matériau à
/// découpe vient de prendre.
fn lancer(
    mut ev_images: MessageReader<AssetEvent<Image>>,
    mut ev_materiaux: MessageReader<AssetEvent<StandardMaterial>>,
    assets: Res<AssetServer>,
    dossiers: Res<DossiersModeles>,
    images: Res<Assets<Image>>,
    standards: Res<Assets<StandardMaterial>>,
    meteo: Option<Res<Assets<MateriauMeteo>>>,
    mut etat: ResMut<MipmapsModeles>,
) {
    // `Modified` aussi : un 2e chargement du même `.glb` (ou un rechargement par le streaming) remplace l'image sous le
    // même identifiant, sans mipmaps (Bevy #10549 ; C-2026-12-16-E6, moiré des maisons Panics). Filtrée ici avant tout
    // calcul : une image déjà faite a plus d'un niveau (la pose de la chaîne par `appliquer` ne relance donc rien), et
    // les `Modified` des autres images (carte des abris…) ne coûtent qu'une lecture.
    let mut nouvelles: Vec<(AssetId<Image>, bool)> = Vec::new();
    for ev in ev_images.read() {
        let (id, remplacee) = match ev {
            AssetEvent::Added { id } => (*id, false),
            AssetEvent::Modified { id } => (*id, true),
            _ => continue,
        };
        if images
            .get(id)
            .is_some_and(|i| i.texture_descriptor.mip_level_count == 1)
            && assets
                .get_path(id)
                .is_some_and(|c| texture_de_modele(&c, &dossiers.0))
            && !nouvelles.iter().any(|(n, _)| *n == id)
        {
            nouvelles.push((id, remplacee));
        }
    }
    let materiaux_changes = ev_materiaux
        .read()
        .any(|ev| matches!(ev, AssetEvent::Added { .. } | AssetEvent::Modified { .. }));
    if nouvelles.is_empty() && !(materiaux_changes && !etat.sans_decoupe.is_empty()) {
        return;
    }
    let seuils = seuils_decoupe(
        standards
            .iter()
            .map(|(_, m)| m)
            .chain(meteo.iter().flat_map(|a| a.iter().map(|(_, m)| &m.base))),
    );
    let mut remplacees = 0;
    for (id, modifiee) in nouvelles {
        let Some(image) = images.get(id) else {
            continue;
        };
        // Image déjà faite puis remplacée à 1 niveau : chaîne refaite.
        if modifiee && etat.deja_faites.contains(&id) {
            remplacees += 1;
        }
        etat.lancer(id, image, seuils.get(&id).copied());
    }
    if remplacees > 0 {
        etat.nb_refaites += remplacees;
        info!(
            "mipmaps : {remplacees} texture(s) de modèles remplacée(s) sans mipmaps (2e chargement), refaite(s) \
             ({} en tout)",
            etat.nb_refaites
        );
    }
    // Image faite sans seuil, prise ensuite par un matériau à découpe : chaîne refaite depuis le niveau 0.
    let a_refaire: Vec<(AssetId<Image>, f32)> = etat
        .sans_decoupe
        .iter()
        .filter_map(|id| seuils.get(id).map(|s| (*id, *s)))
        .collect();
    for (id, seuil) in a_refaire {
        if let Some(image) = images.get(id) {
            etat.lancer(id, image, Some(seuil));
        }
    }
}

/// Le matériau utilise-t-il l'une des images ?
fn utilise(m: &StandardMaterial, ids: &HashSet<AssetId<Image>>) -> bool {
    [
        &m.base_color_texture,
        &m.normal_map_texture,
        &m.metallic_roughness_texture,
        &m.occlusion_texture,
        &m.emissive_texture,
    ]
    .into_iter()
    .any(|t| t.as_ref().is_some_and(|h| ids.contains(&h.id())))
}

/// Pose les chaînes calculées dans les images, puis marque leurs matériaux modifiés.
fn appliquer(
    mut etat: ResMut<MipmapsModeles>,
    mut images: ResMut<Assets<Image>>,
    mut standards: ResMut<Assets<StandardMaterial>>,
    meteo: Option<ResMut<Assets<MateriauMeteo>>>,
) {
    if etat.taches.is_empty() {
        return;
    }
    let mut faites = HashSet::new();
    let mut deja = Vec::new();
    let mut decoupees = 0;
    etat.taches.retain_mut(|t| {
        let Some(resultat) = check_ready(&mut t.calcul) else {
            return true;
        };
        if let Some((chaine, niveaux)) = resultat
            && let Some(mut image) = images.get_mut(t.id)
            // Image remplacée pendant le calcul (rechargement) : la chaîne ne correspond plus.
            && image.texture_descriptor.mip_level_count == t.niveaux
            && (image.width(), image.height()) == t.taille
        {
            image.data = Some(chaine);
            image.texture_descriptor.mip_level_count = niveaux;
            image.sampler = trilineaire(&image.sampler);
            faites.insert(t.id);
            deja.push(t.id);
            decoupees += usize::from(t.decoupe.is_some());
        }
        false
    });
    etat.deja_faites.extend(deja);
    if faites.is_empty() {
        return;
    }
    etat.nb_faites += faites.len();
    etat.nb_decoupe += decoupees;
    info!(
        "mipmaps : {} texture(s) de modèles de plus ({} en tout dont {} à découpe alpha, {} en cours, {} ignorée(s))",
        faites.len(),
        etat.nb_faites,
        etat.nb_decoupe,
        etat.taches.len(),
        etat.nb_ignorees
    );
    // Accès mutable = événement « modifié » : le groupe de liaison du matériau est refait avec la nouvelle texture.
    let ids: Vec<_> = standards
        .iter()
        .filter(|(_, m)| utilise(m, &faites))
        .map(|(id, _)| id)
        .collect();
    for id in ids {
        if let Some(m) = standards.get_mut(id) {
            // `AssetMut` n'émet `Modified` qu'à l'accès mutable : `let _ = get_mut(..)` ne marquait rien (C-2026-12-16-E6).
            m.into_inner();
        }
    }
    if let Some(mut meteo) = meteo {
        let ids: Vec<_> = meteo
            .iter()
            .filter(|(_, m)| utilise(&m.base, &faites))
            .map(|(id, _)| id)
            .collect();
        for id in ids {
            if let Some(m) = meteo.get_mut(id) {
                m.into_inner();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::asset::AssetPath;
    use bevy::image::ImageAddressMode;

    /// Chargeur d'essai : tout fichier `.png` donne une image RGBA 8 bits 4 × 4 à un niveau (pas de décodeur PNG
    /// requis).
    #[derive(bevy::reflect::TypePath)]
    struct ChargeurEssai;

    impl bevy::asset::AssetLoader for ChargeurEssai {
        type Asset = Image;
        type Settings = ();
        type Error = std::io::Error;

        async fn load(
            &self,
            _reader: &mut dyn bevy::asset::io::Reader,
            _settings: &(),
            _contexte: &mut bevy::asset::LoadContext<'_>,
        ) -> Result<Image, std::io::Error> {
            Ok(Image::new_fill(
                bevy::render::render_resource::Extent3d {
                    width: 4,
                    height: 4,
                    depth_or_array_layers: 1,
                },
                bevy::render::render_resource::TextureDimension::D2,
                &[120, 60, 30, 255],
                TextureFormat::Rgba8UnormSrgb,
                bevy::asset::RenderAssetUsages::default(),
            ))
        }

        fn extensions(&self) -> &[&str] {
            &["png"]
        }
    }

    /// C-2026-12-16-E6 : un 2e chargement remplace l'image (même identifiant, `Modified`) à un seul niveau ; la chaîne
    /// doit être refaite.
    #[test]
    fn image_remplacee_par_un_second_chargement_retrouve_ses_mipmaps() {
        use bevy::asset::io::memory::{Dir, MemoryAssetReader};
        use bevy::asset::io::{AssetSourceBuilder, AssetSourceId};

        let dossier = Dir::default();
        dossier.insert_asset(std::path::Path::new("batiments/_textures/x.png"), vec![0u8; 4]);
        let racine = dossier.clone();
        let mut app = App::new();
        app.register_asset_source(
            AssetSourceId::Default,
            AssetSourceBuilder::new(move || Box::new(MemoryAssetReader { root: racine.clone() })),
        )
        .add_plugins((
            bevy::app::TaskPoolPlugin::default(),
            AssetPlugin {
                watch_for_changes_override: Some(false),
                use_asset_processor_override: Some(false),
                ..default()
            },
        ))
        .init_asset::<Image>()
        .init_asset::<StandardMaterial>()
        .register_asset_loader(ChargeurEssai)
        .insert_resource(DossiersModeles(vec!["batiments".to_owned()]))
        .add_plugins(McfMipmapsModelesPlugin);
        let image: Handle<Image> = app
            .world()
            .resource::<AssetServer>()
            .load("batiments/_textures/x.png");
        // Matériau qui utilise l'image : il doit être marqué modifié quand la chaîne est posée (sinon son groupe de
        // liaison garde la texture à un niveau : moiré, et MCF_DIAG_MIP sans effet, constaté le 2026-12-16).
        let materiau = app
            .world_mut()
            .resource_mut::<Assets<StandardMaterial>>()
            .add(StandardMaterial {
                base_color_texture: Some(image.clone()),
                ..default()
            });
        #[derive(Resource, Default)]
        struct Modifies(usize);
        let id_materiau = materiau.id();
        app.init_resource::<Modifies>().add_systems(
            Last,
            move |mut ev: MessageReader<AssetEvent<StandardMaterial>>, mut n: ResMut<Modifies>| {
                n.0 += ev
                    .read()
                    .filter(|e| matches!(e, AssetEvent::Modified { id } if *id == id_materiau))
                    .count();
            },
        );
        let niveaux = |app: &App| {
            app.world()
                .resource::<Assets<Image>>()
                .get(&image)
                .map_or(0, |i| i.texture_descriptor.mip_level_count)
        };
        let attendre = |app: &mut App, quoi: &str| {
            for _ in 0..2_000 {
                app.update();
                if niveaux(app) > 1 {
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            panic!("{quoi} : pas de mipmaps ({} niveau)", niveaux(app));
        };
        attendre(&mut app, "1er chargement");
        assert_eq!(niveaux(&app), 3, "4×4, 2×2, 1×1");
        app.update();
        assert!(
            app.world().resource::<Modifies>().0 >= 1,
            "le matériau qui utilise l'image doit être marqué modifié"
        );
        app.world()
            .resource::<AssetServer>()
            .reload("batiments/_textures/x.png");
        // Le rechargement remet l'image à un niveau (`Modified`), puis la chaîne est refaite (avant le correctif :
        // l'image restait à un niveau, `nb_refaites` à 0).
        let refaites = |app: &App| app.world().resource::<MipmapsModeles>().nb_refaites();
        for _ in 0..2_000 {
            app.update();
            if refaites(&app) == 1 && niveaux(&app) > 1 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        assert_eq!(refaites(&app), 1, "remplacement reconnu et chaîne refaite");
        assert_eq!(niveaux(&app), 3, "chaîne refaite après le remplacement");
    }

    #[test]
    fn diagnostic_une_couleur_par_niveau() {
        // 4 × 2, 2 × 1, 1 × 1.
        let (mut chaine, n) = mipmaps(&[10u8; 4 * 2 * 4], 4, 2, false).expect("4×2");
        assert_eq!(n, 3);
        colorier_niveaux(&mut chaine, 4, 2);
        assert_eq!(&chaine[..4], &[255, 0, 0, 10]);
        assert_eq!(&chaine[8 * 4..8 * 4 + 4], &[255, 128, 0, 10]);
        assert_eq!(&chaine[10 * 4..], &[255, 255, 0, 10]);
    }

    #[test]
    fn seules_les_textures_des_modeles_des_dossiers() {
        let d = vec!["batiments".to_owned(), "bibliotheque".to_owned()];
        let oui = |s: &str| texture_de_modele(&AssetPath::parse(s), &d);
        assert!(oui("batiments/panics/maison.glb#Texture0"));
        assert!(oui("bibliotheque/props/banc.GLB#Texture12"));
        assert!(
            !oui("batiments/panics/maison.glb#Mesh0/Primitive0"),
            "pas une texture"
        );
        assert!(
            oui("batiments/_textures/brique_diff_1k.jpg"),
            "texture externe d'un .glb"
        );
        assert!(oui("bibliotheque/props/bois.PNG"));
        assert!(!oui("batiments/catalogue.json"), "pas une image");
        assert!(!oui("batiments/panics/maison.glb"), "le modèle lui-même");
        assert!(
            !oui("textures/facade/diff.png"),
            "textures des blocs : traitées ailleurs"
        );
        assert!(!oui("personnages/homme.glb#Texture0"), "hors des dossiers");
    }

    #[test]
    fn echantillonneur_trilineaire_garde_l_adressage() {
        let s = ImageSampler::Descriptor(ImageSamplerDescriptor {
            address_mode_u: ImageAddressMode::Repeat,
            address_mode_v: ImageAddressMode::MirrorRepeat,
            mag_filter: ImageFilterMode::Linear,
            min_filter: ImageFilterMode::Nearest,
            mipmap_filter: ImageFilterMode::Nearest,
            ..default()
        });
        let ImageSampler::Descriptor(d) = trilineaire(&s) else {
            panic!("descripteur attendu");
        };
        assert_eq!(d.address_mode_u, ImageAddressMode::Repeat);
        assert_eq!(d.address_mode_v, ImageAddressMode::MirrorRepeat);
        assert_eq!(d.min_filter, ImageFilterMode::Linear);
        assert_eq!(d.mipmap_filter, ImageFilterMode::Linear);
        assert_eq!(d.anisotropy_clamp, 8);
        // Grossissement au plus proche (pixel art) : gardé, sans anisotropie (wgpu la refuserait).
        let s = ImageSampler::Descriptor(ImageSamplerDescriptor {
            mag_filter: ImageFilterMode::Nearest,
            ..default()
        });
        let ImageSampler::Descriptor(d) = trilineaire(&s) else {
            panic!("descripteur attendu");
        };
        assert_eq!(d.mag_filter, ImageFilterMode::Nearest);
        assert_eq!(d.anisotropy_clamp, 1);
    }

    #[test]
    fn materiau_qui_utilise_l_image() {
        let mut images = Assets::<Image>::default();
        let a = images.add(Image::default());
        let b = images.add(Image::default());
        let m = StandardMaterial {
            normal_map_texture: Some(a.clone()),
            ..default()
        };
        assert!(utilise(&m, &HashSet::from([a.id()])));
        assert!(!utilise(&m, &HashSet::from([b.id()])));
        assert!(!utilise(&StandardMaterial::default(), &HashSet::from([a.id()])));
    }

    #[test]
    fn seule_la_couleur_d_un_materiau_a_decoupe_a_un_seuil() {
        let mut images = Assets::<Image>::default();
        let feuille = images.add(Image::default());
        let normale = images.add(Image::default());
        let ecorce = images.add(Image::default());
        let feuillage = StandardMaterial {
            base_color_texture: Some(feuille.clone()),
            normal_map_texture: Some(normale.clone()),
            alpha_mode: AlphaMode::Mask(0.4),
            double_sided: true,
            ..default()
        };
        let tronc = StandardMaterial {
            base_color_texture: Some(ecorce.clone()),
            ..default()
        };
        let seuils = seuils_decoupe([&feuillage, &tronc].into_iter());
        assert_eq!(seuils.get(&feuille.id()), Some(&0.4));
        assert!(!seuils.contains_key(&normale.id()), "normale : moyenne simple");
        assert!(!seuils.contains_key(&ecorce.id()), "matériau opaque");
        assert_eq!(seuils.len(), 1);
    }
}

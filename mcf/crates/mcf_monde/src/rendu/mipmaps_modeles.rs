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
//! Formats traités : RGBA 8 bits (sRGB ou linéaire), ce que donnent les PNG et JPEG des `.glb`. Un autre format est
//! compté dans [`MipmapsModeles::nb_ignorees`] et laissé tel quel.

use std::collections::HashSet;

use bevy::{
    image::{ImageFilterMode, ImageSampler, ImageSamplerDescriptor},
    prelude::*,
    render::render_resource::TextureFormat,
    tasks::{AsyncComputeTaskPool, Task, futures::check_ready},
};
use mcf_meteo::MateriauMeteo;

use super::mipmaps;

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

/// Image en cours de traitement : identifiant, taille au lancement, chaîne de mipmaps calculée en tâche de fond.
type Tache = (AssetId<Image>, (u32, u32), Task<Option<(Vec<u8>, u32)>>);

/// État des mipmaps des modèles (diagnostic : voir_monde, essais).
#[derive(Resource, Default)]
pub struct MipmapsModeles {
    taches: Vec<Tache>,
    nb_faites: usize,
    nb_ignorees: usize,
}

impl MipmapsModeles {
    /// Images dont la chaîne est en cours de calcul.
    pub fn en_cours(&self) -> usize {
        self.taches.len()
    }

    /// Images qui ont reçu leurs mipmaps.
    pub fn nb_faites(&self) -> usize {
        self.nb_faites
    }

    /// Images laissées sans mipmaps (format autre que RGBA 8 bits).
    pub fn nb_ignorees(&self) -> usize {
        self.nb_ignorees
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

/// Lance le calcul des mipmaps des textures de modèles nouvellement chargées.
fn lancer(
    mut evenements: MessageReader<AssetEvent<Image>>,
    assets: Res<AssetServer>,
    dossiers: Res<DossiersModeles>,
    images: Res<Assets<Image>>,
    mut etat: ResMut<MipmapsModeles>,
) {
    for ev in evenements.read() {
        let AssetEvent::Added { id } = ev else {
            continue;
        };
        let Some(chemin) = assets.get_path(*id) else {
            continue;
        };
        if !texture_de_modele(&chemin, &dossiers.0) {
            continue;
        }
        let Some(image) = images.get(*id) else {
            continue;
        };
        if image.texture_descriptor.mip_level_count != 1 {
            continue;
        }
        let srgb = match image.texture_descriptor.format {
            TextureFormat::Rgba8UnormSrgb => true,
            TextureFormat::Rgba8Unorm => false,
            _ => {
                etat.nb_ignorees += 1;
                continue;
            }
        };
        let Some(data) = image.data.clone() else {
            continue;
        };
        let (l, h) = (image.width(), image.height());
        let tache = AsyncComputeTaskPool::get().spawn(async move { mipmaps(&data, l, h, srgb) });
        etat.taches.push((*id, (l, h), tache));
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
    etat.taches.retain_mut(|(id, taille, tache)| {
        let Some(resultat) = check_ready(tache) else {
            return true;
        };
        if let Some((chaine, niveaux)) = resultat
            && let Some(mut image) = images.get_mut(*id)
            // Image remplacée pendant le calcul (rechargement) : la chaîne ne correspond plus.
            && image.texture_descriptor.mip_level_count == 1
            && (image.width(), image.height()) == *taille
        {
            image.data = Some(chaine);
            image.texture_descriptor.mip_level_count = niveaux;
            image.sampler = trilineaire(&image.sampler);
            faites.insert(*id);
        }
        false
    });
    if faites.is_empty() {
        return;
    }
    etat.nb_faites += faites.len();
    info!(
        "mipmaps : {} texture(s) de modèles de plus ({} en tout, {} en cours, {} ignorée(s))",
        faites.len(),
        etat.nb_faites,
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
        let _ = standards.get_mut(id);
    }
    if let Some(mut meteo) = meteo {
        let ids: Vec<_> = meteo
            .iter()
            .filter(|(_, m)| utilise(&m.base, &faites))
            .map(|(id, _)| id)
            .collect();
        for id in ids {
            let _ = meteo.get_mut(id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::asset::AssetPath;
    use bevy::image::ImageAddressMode;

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
}

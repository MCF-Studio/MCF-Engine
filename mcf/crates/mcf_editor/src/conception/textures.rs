//! Matériaux texturés de la vue 3D (Poly Haven, CC0 ; voir `assets/textures/SOURCES.md`).
//!
//! Les textures sont plaquées en coordonnées **monde** (mètres) : `uv` des maillages = position en mètres, la taille
//! d'une répétition est portée par le matériau (`uv_transform`). Les couleurs de sommet multiplient la texture : elles
//! servent de teinte (famille de bâtiment, altitude, pente).
//!
//! Les PNG n'ont pas de mipmaps : sans elles, une texture répétée scintille et moire au loin. Elles sont calculées
//! une fois au chargement (`mipmaps`), sur le processeur.

use bevy::{
    image::{ImageAddressMode, ImageFilterMode, ImageLoaderSettings, ImageSampler, ImageSamplerDescriptor},
    math::Affine2,
    prelude::*,
    render::render_resource::TextureFormat,
};

/// Matériaux 3D partagés, par surface.
#[derive(Resource, Clone)]
pub struct Surfaces {
    /// Terrain et îlots plantés.
    pub herbe: Handle<StandardMaterial>,
    /// Chemins et accotements en terre.
    pub terre: Handle<StandardMaterial>,
    /// Chaussées revêtues.
    pub asphalte: Handle<StandardMaterial>,
    /// Trottoirs, places.
    pub trottoir: Handle<StandardMaterial>,
    /// Murs.
    pub facade: Handle<StandardMaterial>,
    /// Toits plats.
    pub toit: Handle<StandardMaterial>,
    /// Roche (parois des grottes).
    pub roche: Handle<StandardMaterial>,
    /// Béton (jupe des fondations, F2 c).
    pub beton: Handle<StandardMaterial>,
}

/// Images en attente de mipmaps, avec le matériau à rafraîchir ensuite.
#[derive(Resource, Default)]
struct EnAttente(Vec<(Handle<Image>, Handle<StandardMaterial>)>);

pub struct TexturesPlugin;

impl Plugin for TexturesPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<EnAttente>()
            .add_systems(
                OnEnter(crate::moteur::Module::Carte),
                charger.in_set(crate::moteur::Preparation::Avant),
            )
            .add_systems(Update, completer_mipmaps.in_set(crate::moteur::CARTE));
    }
}

/// `(rôle = dossier, taille d'une répétition en m)`.
const ROLES: [(&str, f32); 8] = [
    ("herbe", 3.0),
    ("terre", 3.0),
    ("asphalte", 4.0),
    ("trottoir", 2.5),
    ("facade", 3.0),
    ("toit", 4.0),
    ("roche", 4.0),
    ("sol/beton", 2.0),
];

fn charger(
    mut commands: Commands,
    assets: Res<AssetServer>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut attente: ResMut<EnAttente>,
) {
    let mut faire = |role: &str, repetition_m: f32| {
        let image = |carte: &str, srgb: bool| -> Handle<Image> {
            assets
                .load_builder()
                .with_settings(move |s: &mut ImageLoaderSettings| {
                    s.is_srgb = srgb;
                    s.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
                        address_mode_u: ImageAddressMode::Repeat,
                        address_mode_v: ImageAddressMode::Repeat,
                        mag_filter: ImageFilterMode::Linear,
                        min_filter: ImageFilterMode::Linear,
                        mipmap_filter: ImageFilterMode::Linear,
                        anisotropy_clamp: 8,
                        ..default()
                    });
                })
                .load(format!("textures/{role}/{carte}.png"))
        };
        let (diff, nor, arm) = (image("diff", true), image("nor_gl", false), image("arm", false));
        let mat = materials.add(StandardMaterial {
            base_color: Color::WHITE,
            base_color_texture: Some(diff.clone()),
            normal_map_texture: Some(nor.clone()),
            // ARM = occlusion (R), rugosité (G), métal (B) : la convention glTF que suit Bevy.
            metallic_roughness_texture: Some(arm.clone()),
            occlusion_texture: Some(arm.clone()),
            perceptual_roughness: 1.0,
            metallic: 0.0,
            uv_transform: Affine2::from_scale(Vec2::splat(1.0 / repetition_m)),
            ..default()
        });
        for i in [diff, nor, arm] {
            attente.0.push((i, mat.clone()));
        }
        mat
    };
    let [herbe, terre, asphalte, trottoir, facade, toit, roche, beton] = ROLES.map(|(r, t)| faire(r, t));
    commands.insert_resource(Surfaces {
        herbe,
        terre,
        asphalte,
        trottoir,
        facade,
        toit,
        roche,
        beton,
    });
}

/// Ajoute les mipmaps aux images chargées, puis marque leur matériau modifié pour qu'il soit relié à la nouvelle image.
fn completer_mipmaps(
    mut attente: ResMut<EnAttente>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    if attente.0.is_empty() {
        return;
    }
    let mut a_rafraichir = Vec::new();
    attente.0.retain(|(h, mat)| {
        let Some(mut image) = images.get_mut(h) else {
            return true;
        };
        let srgb = match image.texture_descriptor.format {
            TextureFormat::Rgba8UnormSrgb => true,
            TextureFormat::Rgba8Unorm => false,
            autre => {
                warn!(
                    "texture {:?} : format {autre:?} inattendu, pas de mipmaps",
                    h.path()
                );
                return false;
            }
        };
        let (l, h_px) = (image.width(), image.height());
        if image.texture_descriptor.mip_level_count == 1
            && let Some(data) = image.data.as_ref()
            && let Some((chaine, niveaux)) = mipmaps(data, l, h_px, srgb)
        {
            image.data = Some(chaine);
            image.texture_descriptor.mip_level_count = niveaux;
            a_rafraichir.push(mat.clone());
        }
        false
    });
    for mat in a_rafraichir {
        // Accès mutable = événement « modifié » : le groupe de liaison du matériau est refait.
        let _ = materials.get_mut(&mat);
    }
}

/// Chaîne de mipmaps (code partagé avec le jeu, dans `mcf_monde::rendu::revetement`, avec ses tests).
pub use mcf_monde::rendu::mipmaps;

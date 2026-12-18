//! Matériaux texturés de la vue 3D (Poly Haven, CC0 ; voir `assets/textures/SOURCES.md`).
//!
//! Les textures sont plaquées en coordonnées **monde** (mètres) : `uv` des maillages = position en mètres, la taille
//! d'une répétition est portée par le matériau (`uv_transform`). Les couleurs de sommet multiplient la texture : elles
//! servent de teinte (famille de bâtiment, altitude, pente).
//!
//! Les PNG n'ont pas de mipmaps : sans elles, une texture répétée scintille et moire au loin. Elles sont calculées
//! une fois au chargement (`mipmaps`), sur le processeur.

use bevy::{image::ImageLoaderSettings, math::Affine2, prelude::*};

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
    /// Béton coulé des fondations : jupe, talus, escaliers, rampes (rôle `fondation`).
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
    // Béton coulé des fondations (Concrete Wall 009), 3 m comme la façade : même densité de texels. Dossier propre :
    // `sol/beton` (dalles de la peinture du sol) donnait des carreaux sombres sous les maisons.
    ("fondation", 3.0),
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
                    s.sampler = mcf_monde::rendu::bati::echantillonneur_repete();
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

/// Donne à chaque matériau sa copie des images chargées, avec mipmaps et envoyée au GPU
/// (`mcf_monde::rendu::bati::relier_images_materiaux`) : la peinture du sol charge les mêmes fichiers
/// (`textures/sol/beton`) en mémoire principale seulement, et Bevy partage une image par chemin. Sans copie, le béton
/// des fondations n'était jamais dessiné (défaut vu à l'écran le 2026-12-13).
fn completer_mipmaps(
    mut attente: ResMut<EnAttente>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    if attente.0.is_empty() {
        return;
    }
    mcf_monde::rendu::bati::relier_images_materiaux(&mut attente.0, &mut images, &mut materials, "texture");
}

/// Chaîne de mipmaps (code partagé avec le jeu, dans `mcf_monde::rendu::revetement`, avec ses tests).
pub use mcf_monde::rendu::mipmaps;

#[cfg(test)]
mod tests {
    use super::*;

    /// Règle des maillages locaux (`docs/origine-rendu.md`) : chaque répétition divise 60 m, sinon la texture montre
    /// un raccord au bord de chaque morceau du terrain ou de chaque case du bâti.
    #[test]
    fn repetitions_des_roles_divisent_60_m() {
        for (role, repetition_m) in ROLES {
            assert!(
                mcf_monde::rendu::repetition_valide(repetition_m),
                "{role} : {repetition_m} m"
            );
        }
    }
}

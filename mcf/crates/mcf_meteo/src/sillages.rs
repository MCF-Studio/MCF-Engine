//! Écume des navires peinte sur l'océan lui-même, sans surface superposée.
//! Une grille locale bornée est envoyée au GPU sans recréer sa texture.
//! Les texels sont partagés (`Arc`) : l'extraction vers le rendu ne copie rien quand la carte ne change pas.

use std::sync::Arc;

use bevy::{
    asset::RenderAssetUsages,
    image::{ImageSampler, ImageSamplerDescriptor},
    prelude::*,
    render::{
        Render, RenderApp, RenderSystems,
        extract_resource::{ExtractResource, ExtractResourcePlugin},
        render_asset::RenderAssets,
        render_resource::{
            Extent3d, Origin3d, TexelCopyBufferLayout, TexelCopyTextureInfo, TextureAspect, TextureDimension,
            TextureFormat,
        },
        renderer::RenderQueue,
        texture::GpuImage,
    },
};

/// Résolution de la carte locale (512 texels de côté).
pub const COTE: usize = 512;
/// Pas de la grille locale (m) : assez fin pour les bras de Kelvin proches.
pub const PAS_M: f32 = 0.5;
/// Budget maximal de cellules évaluées dans une image (un voilier à 4 m/s en prend environ 70 000).
const CELLULES_MAX: usize = 300_000;

/// Préparation puis émission des sillages, avant les uniformes de l'océan.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SystemeSillages {
    /// Efface la carte et la cale sur la caméra.
    Preparer,
    /// Les navires y dessinent leurs traces.
    Emettre,
}

/// Carte d'écume monde partagée par les navires et l'océan.
#[derive(Resource, Clone, ExtractResource)]
#[extract_app(RenderApp)]
pub struct SillagesEau {
    pub(crate) image: Handle<Image>,
    pub(crate) zone: Vec4,
    pixels: Arc<Vec<u8>>,
    non_vide: bool,
    modifie: bool,
    cellules: usize,
}

impl Default for SillagesEau {
    fn default() -> Self {
        Self {
            image: Handle::default(),
            zone: Vec4::ZERO,
            pixels: Arc::new(vec![0; COTE * COTE]),
            non_vide: false,
            modifie: false,
            cellules: 0,
        }
    }
}

impl SillagesEau {
    fn commencer(&mut self, centre: Option<Vec2>) {
        self.modifie = self.non_vide;
        if self.non_vide {
            // Le rendu garde peut-être la carte de l'image précédente : en prendre une neuve plutôt que la copier.
            match Arc::get_mut(&mut self.pixels) {
                Some(pixels) => pixels.fill(0),
                None => self.pixels = Arc::new(vec![0; COTE * COTE]),
            }
        }
        self.non_vide = false;
        self.cellules = 0;
        self.zone = centre.filter(|p| p.is_finite()).map_or(Vec4::ZERO, |p| {
            let origine = ((p - Vec2::splat(COTE as f32 * PAS_M * 0.5)) / PAS_M).floor() * PAS_M;
            Vec4::new(origine.x, origine.y, 1.0 / (COTE as f32 * PAS_M), 1.0)
        });
    }

    /// Dessine un segment de sillage : centre, demi-largeur et opacité aux deux bouts.
    /// Les coordonnées restent dans le monde, même lorsque la grille suit la caméra.
    pub fn bande(&mut self, a: (Vec2, f32, f32), b: (Vec2, f32, f32)) {
        if self.zone.w == 0.0
            || !a.0.is_finite()
            || !b.0.is_finite()
            || !a.1.is_finite()
            || !b.1.is_finite()
            || !a.2.is_finite()
            || !b.2.is_finite()
        {
            return;
        }
        let largeur = a.1.max(b.1).clamp(0.05, 30.0);
        let origine = self.zone.xy();
        let min = ((a.0.min(b.0) - Vec2::splat(largeur) - origine) / PAS_M)
            .floor()
            .max(Vec2::ZERO);
        let max = ((a.0.max(b.0) + Vec2::splat(largeur) - origine) / PAS_M)
            .ceil()
            .min(Vec2::splat(COTE as f32 - 1.0));
        if min.x > max.x || min.y > max.y {
            return;
        }
        let d = b.0 - a.0;
        let denom = d.length_squared().max(1e-6);
        let pixels = Arc::make_mut(&mut self.pixels);
        for z in min.y as usize..=max.y as usize {
            for x in min.x as usize..=max.x as usize {
                if self.cellules >= CELLULES_MAX {
                    return;
                }
                self.cellules += 1;
                let p = origine + Vec2::new(x as f32 + 0.5, z as f32 + 0.5) * PAS_M;
                let t = ((p - a.0).dot(d) / denom).clamp(0.0, 1.0);
                let rayon = (a.1 + (b.1 - a.1) * t).clamp(0.05, 30.0);
                let force = (a.2 + (b.2 - a.2) * t).clamp(0.0, 1.0);
                let u = ((1.0 - p.distance(a.0 + d * t) / rayon) / 0.35).clamp(0.0, 1.0);
                let alpha = (255.0 * force * u * u * (3.0 - 2.0 * u)) as u8;
                if alpha > 0 {
                    let k = z * COTE + x;
                    pixels[k] = pixels[k].max(alpha);
                    self.non_vide = true;
                    self.modifie = true;
                }
            }
        }
    }
}

pub(crate) fn construire(app: &mut App) {
    app.init_resource::<SillagesEau>()
        .add_plugins(ExtractResourcePlugin::<SillagesEau>::default())
        .configure_sets(
            Update,
            (SystemeSillages::Preparer, SystemeSillages::Emettre)
                .chain()
                .after(crate::MiseAJourMeteo),
        )
        .add_systems(Update, preparer.in_set(SystemeSillages::Preparer));
    if let Some(rendu) = app.get_sub_app_mut(RenderApp) {
        rendu.add_systems(Render, envoyer.in_set(RenderSystems::PrepareResources));
    }
}

pub(crate) fn creer_image(sillages: &mut SillagesEau, images: &mut Assets<Image>) {
    let mut image = Image::new(
        Extent3d {
            width: COTE as u32,
            height: COTE as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        vec![0; COTE * COTE],
        TextureFormat::R8Unorm,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor::linear());
    sillages.image = images.add(image);
}

fn preparer(
    mut sillages: ResMut<SillagesEau>,
    cameras: Query<(&GlobalTransform, &Camera, Has<crate::CameraMeteo>), With<Camera3d>>,
) {
    let centre = cameras
        .iter()
        .filter(|(_, c, _)| c.is_active)
        .max_by_key(|(_, _, m)| *m)
        .map(|(t, _, _)| t.translation().xz());
    sillages.commencer(centre);
}

fn envoyer(sillages: Option<Res<SillagesEau>>, images: Res<RenderAssets<GpuImage>>, queue: Res<RenderQueue>) {
    let Some(s) = sillages else { return };
    if !s.modifie {
        return;
    }
    let Some(image) = images.get(&s.image) else { return };
    queue.write_texture(
        TexelCopyTextureInfo {
            texture: &image.texture,
            mip_level: 0,
            origin: Origin3d::ZERO,
            aspect: TextureAspect::All,
        },
        &s.pixels,
        TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(COTE as u32),
            rows_per_image: Some(COTE as u32),
        },
        Extent3d {
            width: COTE as u32,
            height: COTE as u32,
            depth_or_array_layers: 1,
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn traces_monde_effacees_et_entrees_invalides_refusees() {
        let mut s = SillagesEau::default();
        s.commencer(Some(Vec2::ZERO));
        s.bande((Vec2::new(-8.0, 0.0), 2.0, 1.0), (Vec2::new(8.0, 0.0), 2.0, 1.0));
        assert!(s.pixels.iter().any(|a| *a > 200));
        assert!(s.cellules < CELLULES_MAX);
        s.commencer(Some(Vec2::new(1000.0, 1000.0)));
        assert!(s.modifie && s.pixels.iter().all(|a| *a == 0));
        s.bande((Vec2::ZERO, 2.0, 1.0), (Vec2::ONE, 2.0, 1.0));
        s.bande((Vec2::splat(f32::NAN), 2.0, 1.0), (Vec2::ONE, 2.0, 1.0));
        assert!(s.pixels.iter().all(|a| *a == 0));
        s.commencer(Some(Vec2::ZERO));
        assert!(!s.modifie);
    }
}

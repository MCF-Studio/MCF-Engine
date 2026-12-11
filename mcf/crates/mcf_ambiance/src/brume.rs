//! Soleil bas, rayons et brume (C-2026-12-11-LUMIERE, étape 2 ; `mcf/docs/ambiance.md` § Soleil, rayons, brume).
//!
//! Bevy 0.20 donne les briques : `Atmosphere` (ciel, perspective aérienne, couleur du soleil filtrée),
//! `VolumetricFog` (caméra : marche de rayon), `VolumetricLight` (soleil : rayons, ombres obligatoires) et
//! `FogVolume` (boîte de brume, texture de densité 3D facultative). Ce module ajoute ce qui manque :
//! - [`milieu_terre`] : l'air de la Terre avec la bonne répartition de Mie et une quantité d'aérosols réglable
//!   (air pur de montagne → brume de chaleur d'une ville) ;
//! - [`texture_densite`] : densité 3D en nappes (bruit fractal périodique en X et Z) et profil vertical (dense en
//!   bas, nulle au plafond de la boîte). Une boîte de densité uniforme se voit comme une boîte ;
//! - [`BrumeDerivante`] : la nappe glisse avec le vent (décalage de la texture, aucune allocation) ;
//! - [`compensation_lumiere`] : corrige l'assombrissement des grandes boîtes (piège 1) ;
//! - [`orientation_soleil`] : soleil donné par sa hauteur et son azimut.
//!
//! Pièges de Bevy 0.20 (lus dans `bevy_pbr/src/volumetric_fog/volumetric_fog.wesl` et `bevy_light/src/atmosphere.rs`) :
//! 1. La lumière qui entre dans la brume est multipliée par `exp(−densité × R × (absorption + diffusion))`, avec R la
//!    demi-diagonale de la boîte : une grande boîte assombrit toute sa brume. Densité basse sur les grandes boîtes,
//!    puis `FogVolume::light_intensity` = [`compensation_lumiere`].
//! 2. La lumière ambiante de la brume (`VolumetricFog::ambient_intensity`) n'est pas multipliée par l'exposition et
//!    décroît avec la longueur du rayon sans tenir compte de la densité : inutilisable dans une grande boîte. Une
//!    brume à l'ombre est donc sombre (elle ne fait qu'absorber) : poser les nappes au soleil.
//! 3. La brume n'est éclairée que dans les cascades d'ombre du soleil : au-delà de `maximum_distance`, elle devient
//!    noire. Les cascades doivent couvrir les boîtes.
//! 4. `step_count` pas répartis sur la traversée de la boîte : boîte longue = pas longs = rayons en marches.
//! 5. `ScatteringMedium::earth` met 3,996e-6 /m en absorption et 0,444e-6 /m en diffusion pour la Mie : c'est
//!    l'inverse de Hillaire 2020 (et du ciel d'Unreal). La brume lointaine y absorbe au lieu de briller.

use bevy::light::FogVolume;
use bevy::light::atmosphere::{Falloff, PhaseFunction, ScatteringMedium, ScatteringTerm};
use bevy::math::ops;
use bevy::prelude::*;

/// Ajoute la dérive des nappes ([`BrumeDerivante`]).
pub(crate) fn construire(app: &mut App) {
    app.add_systems(Update, faire_deriver);
}

/// Aérosols (Mie) de l'air pur au niveau de la mer, Hillaire 2020 : diffusion et absorption en m⁻¹.
const MIE_DIFFUSION: f32 = 3.996e-6;
const MIE_ABSORPTION: f32 = 0.444e-6;
/// Quantité d'aérosols bornée : au-delà de 200 fois l'air pur (visibilité ≈ 4 km), c'est du brouillard, pas de la
/// brume : il se fait avec des `FogVolume`.
pub const AEROSOLS_MAX: f32 = 200.0;

/// Air de la Terre (Rayleigh, Mie, ozone) avec `aerosols` fois les aérosols de l'air pur. 1 = air pur (visibilité
/// ≈ 880 km, ciel très bleu) ; 10 = beau temps ordinaire (≈ 90 km) ; 30 à 60 = brume de chaleur, ville, matin humide
/// (≈ 30 à 15 km) : le soleil bas jaunit puis rougit, l'horizon se voile. Valeur non finie ou négative → 1.
///
/// Même forme que `ScatteringMedium::earth` de Bevy, mais Mie corrigée (piège 5 du module) et hauteur d'échelle
/// des aérosols ramenée de 1,2 km à 0,9 km quand ils sont nombreux (brume basse, ciel plus clair au zénith).
pub fn milieu_terre(aerosols: f32) -> ScatteringMedium {
    let k = if aerosols.is_finite() && aerosols > 0.0 {
        aerosols.min(AEROSOLS_MAX)
    } else {
        1.0
    };
    // 1,2 km pour l'air pur, 0,9 km dès 10 fois plus d'aérosols (mêmes unités que Bevy : part de 60 km).
    let hauteur_km = 1.2 - 0.3 * ops::log10(k).clamp(0.0, 1.0);
    ScatteringMedium::new(
        256,
        256,
        [
            ScatteringTerm {
                absorption: Vec3::ZERO,
                scattering: Vec3::new(5.802e-6, 13.558e-6, 33.100e-6),
                falloff: Falloff::Exponential { scale: 8.0 / 60.0 },
                phase: PhaseFunction::Rayleigh,
            },
            ScatteringTerm {
                absorption: Vec3::splat(MIE_ABSORPTION * k),
                scattering: Vec3::splat(MIE_DIFFUSION * k),
                falloff: Falloff::Exponential {
                    scale: hauteur_km / 60.0,
                },
                phase: PhaseFunction::Mie { asymmetry: 0.8 },
            },
            ScatteringTerm {
                absorption: Vec3::new(0.650e-6, 1.881e-6, 0.085e-6),
                scattering: Vec3::ZERO,
                falloff: Falloff::Tent {
                    center: 0.75,
                    width: 0.3,
                },
                phase: PhaseFunction::Isotropic,
            },
        ],
    )
    .with_label("mcf_air_terre")
}

/// Visibilité météorologique (m) au sol pour `aerosols` (seuil de contraste de 2 %, 3,912 / extinction).
pub fn visibilite(aerosols: f32) -> f32 {
    let k = if aerosols.is_finite() && aerosols > 0.0 {
        aerosols.min(AEROSOLS_MAX)
    } else {
        1.0
    };
    // Rayleigh au vert (13,558e-6) + Mie (diffusion + absorption).
    3.912 / (13.558e-6 + (MIE_DIFFUSION + MIE_ABSORPTION) * k)
}

/// Forme d'une nappe de brume, pour [`texture_densite`].
#[derive(Debug, Clone, PartialEq)]
pub struct ProfilBrume {
    /// Texels de la texture (x, y, z), y vers le haut. Bornés : x et z à [4, 256], y à [2, 64].
    pub texels: UVec3,
    /// Cellules du bruit sur la largeur (X) et la profondeur (Z) de la boîte : taille d'une nappe ≈ côté / cellules.
    pub cellules: u32,
    /// Octaves du bruit fractal (1 à 5) : plus d'octaves = bords plus déchirés.
    pub octaves: u32,
    /// Part de la surface couverte (0 = rien, 1 = partout).
    pub couverture: f32,
    /// Largeur de la transition brume / air clair (0,02 = bord net, 0,5 = très doux).
    pub douceur: f32,
    /// Hauteur d'échelle de la densité, en part de la hauteur de la boîte : la densité est divisée par e tous les
    /// `hauteur_echelle`. La densité s'annule toujours en haut de la boîte (pas de plafond visible).
    pub hauteur_echelle: f32,
    /// Graine : deux nappes de graines différentes n'ont pas la même forme.
    pub graine: u32,
}

impl ProfilBrume {
    /// Nappe de vallée au lever du soleil : bancs épais posés au fond, trouées, sommet effiloché.
    pub fn vallee() -> Self {
        Self {
            texels: UVec3::new(128, 24, 128),
            cellules: 6,
            octaves: 4,
            couverture: 0.7,
            douceur: 0.22,
            hauteur_echelle: 0.28,
            graine: 1,
        }
    }

    /// Air humide d'un sous-bois ou d'une ville : presque partout, variations douces, densité qui décroît
    /// lentement avec la hauteur (les rayons se voient jusque dans les cimes).
    pub fn air_humide() -> Self {
        Self {
            texels: UVec3::new(64, 16, 64),
            cellules: 4,
            octaves: 3,
            couverture: 1.0,
            douceur: 0.5,
            hauteur_echelle: 0.6,
            graine: 2,
        }
    }

    fn texels_bornes(&self) -> UVec3 {
        UVec3::new(
            self.texels.x.clamp(4, 256),
            self.texels.y.clamp(2, 64),
            self.texels.z.clamp(4, 256),
        )
    }

    /// Densité relative dans [0, 1] au point `(u, v, w)` de la boîte (chaque coordonnée dans [0, 1], v vers le
    /// haut). Périodique en u et en w (la nappe peut glisser sans couture). Entrée non finie → 0.
    pub fn densite(&self, u: f32, v: f32, w: f32) -> f32 {
        if !(u.is_finite() && v.is_finite() && w.is_finite()) {
            return 0.0;
        }
        let v = v.clamp(0.0, 1.0);
        let cellules = self.cellules.clamp(1, 64);
        let octaves = self.octaves.clamp(1, 5);
        // Bruit fractal : chaque octave double la fréquence et garde la périodicité sur la boîte.
        let (mut somme, mut poids_total, mut poids) = (0.0_f32, 0.0_f32, 1.0_f32);
        for o in 0..octaves {
            let periode = cellules << o;
            // Deux cellules sur la hauteur : la nappe varie aussi en épaisseur.
            let periode_y = 2 << o;
            somme += poids
                * bruit_periodique(
                    u.rem_euclid(1.0) * periode as f32,
                    v * periode_y as f32,
                    w.rem_euclid(1.0) * periode as f32,
                    UVec3::new(periode, periode_y + 1, periode),
                    self.graine.wrapping_mul(31).wrapping_add(o),
                );
            poids_total += poids;
            poids *= 0.5;
        }
        // Le bruit fractal reste serré autour de 0,5 : contraste étiré pour que `couverture` soit proche de la part
        // réelle de la surface couverte.
        let bruit = ((somme / poids_total - 0.5) * 2.4 + 0.5).clamp(0.0, 1.0);
        let couverture = finie_ou(self.couverture, 0.0).clamp(0.0, 1.0);
        let douceur = finie_ou(self.douceur, 0.2).clamp(0.01, 1.0);
        let seuil = 1.0 - couverture;
        let nappe = if couverture <= 0.0 {
            0.0
        } else {
            transition(seuil - douceur, seuil + douceur, bruit)
        };
        let echelle = finie_ou(self.hauteur_echelle, 0.3).clamp(0.02, 10.0);
        // Décroissance exponentielle, puis fondu à zéro sur le dernier quart (aucun plafond net).
        let profil = ops::exp(-v / echelle) * (1.0 - transition(0.75, 1.0, v));
        (nappe * profil).clamp(0.0, 1.0)
    }
}

fn finie_ou(x: f32, defaut: f32) -> f32 {
    if x.is_finite() { x } else { defaut }
}

/// Transition douce de 0 (`x <= bas`) à 1 (`x >= haut`).
fn transition(bas: f32, haut: f32, x: f32) -> f32 {
    let t = ((x - bas) / (haut - bas)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Valeur stable dans [0, 1) d'un nœud du réseau (coordonnées déjà ramenées dans la période).
fn noeud(x: u32, y: u32, z: u32, graine: u32) -> f32 {
    let cle = u64::from(x) | u64::from(y) << 21 | u64::from(z) << 42;
    let h = crate::melange(cle ^ u64::from(graine).wrapping_mul(0x9E37_79B9));
    (h >> 40) as f32 / (1u64 << 24) as f32
}

/// Bruit de valeur 3D lissé, périodique de `periode` nœuds sur chaque axe. Résultat dans [0, 1).
fn bruit_periodique(x: f32, y: f32, z: f32, periode: UVec3, graine: u32) -> f32 {
    let (fx, fy, fz) = (x.floor(), y.floor(), z.floor());
    let (tx, ty, tz) = (
        transition(0.0, 1.0, x - fx),
        transition(0.0, 1.0, y - fy),
        transition(0.0, 1.0, z - fz),
    );
    let (px, py, pz) = (
        periode.x.max(1) as i64,
        periode.y.max(1) as i64,
        periode.z.max(1) as i64,
    );
    let n = |dx: i64, dy: i64, dz: i64| {
        noeud(
            (fx as i64 + dx).rem_euclid(px) as u32,
            (fy as i64 + dy).rem_euclid(py) as u32,
            (fz as i64 + dz).rem_euclid(pz) as u32,
            graine,
        )
    };
    let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;
    let plan = |dy: i64| {
        let avant = lerp(n(0, dy, 0), n(1, dy, 0), tx);
        let arriere = lerp(n(0, dy, 1), n(1, dy, 1), tx);
        lerp(avant, arriere, tz)
    };
    lerp(plan(0), plan(1), ty)
}

/// Texture de densité 3D (`R8Unorm`, linéaire) d'une nappe : à mettre dans `FogVolume::density_texture`.
/// Répétée en X et Z (la nappe glisse sans couture avec [`BrumeDerivante`]), bornée en Y.
#[cfg(feature = "rendu")]
pub fn texture_densite(images: &mut Assets<Image>, profil: &ProfilBrume) -> Handle<Image> {
    images.add(image_densite(profil))
}

/// Image de [`texture_densite`] (séparée pour les tests).
#[cfg(feature = "rendu")]
pub fn image_densite(profil: &ProfilBrume) -> Image {
    use bevy::asset::RenderAssetUsages;
    use bevy::image::{ImageAddressMode, ImageSampler, ImageSamplerDescriptor};
    use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
    let t = profil.texels_bornes();
    let (nx, ny, nz) = (t.x as usize, t.y as usize, t.z as usize);
    let mut donnees = vec![0u8; nx * ny * nz];
    for k in 0..nz {
        let w = k as f32 / nz as f32;
        for j in 0..ny {
            // Centre du texel en hauteur : le texel du haut reste presque vide, celui du bas presque plein.
            let v = (j as f32 + 0.5) / ny as f32;
            for i in 0..nx {
                let u = i as f32 / nx as f32;
                donnees[(k * ny + j) * nx + i] = (profil.densite(u, v, w) * 255.0).round() as u8;
            }
        }
    }
    let mut image = Image::new(
        Extent3d {
            width: t.x,
            height: t.y,
            depth_or_array_layers: t.z,
        },
        TextureDimension::D3,
        donnees,
        TextureFormat::R8Unorm,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::ClampToEdge,
        address_mode_w: ImageAddressMode::Repeat,
        ..ImageSamplerDescriptor::linear()
    });
    image
}

/// Nappe de brume qui glisse : décalage de la texture de densité de `vitesse` (en part de la boîte par seconde, X et
/// Z seulement) à chaque image. À poser à côté d'un `FogVolume` qui a une texture de densité.
#[derive(Component, Debug, Clone, Copy, PartialEq, Default)]
pub struct BrumeDerivante {
    /// Vitesse en part de la boîte par seconde (x, z). Ex. : boîte de 600 m, vent de 1,2 m/s → 0,002.
    pub vitesse: Vec2,
}

fn faire_deriver(temps: Res<Time>, mut nappes: Query<(&mut FogVolume, &BrumeDerivante)>) {
    let dt = temps.delta_secs();
    for (mut volume, derive) in &mut nappes {
        if !derive.vitesse.is_finite() {
            continue;
        }
        let o = volume.density_texture_offset;
        // Ramené dans [0, 1) : pas de perte de précision après des heures (la texture se répète en X et Z).
        volume.density_texture_offset = Vec3::new(
            (o.x + derive.vitesse.x * dt).rem_euclid(1.0),
            o.y,
            (o.z + derive.vitesse.y * dt).rem_euclid(1.0),
        );
    }
}

/// Facteur à mettre dans `FogVolume::light_intensity` pour annuler l'assombrissement de Bevy (piège 1) à la
/// densité relative `densite_relative` de la texture (0,5 : nappe moyenne). Les zones plus denses restent un peu
/// plus sombres (ombre propre approchée), les plus claires un peu plus vives. Borné à [1, 50].
pub fn compensation_lumiere(volume: &FogVolume, echelle: Vec3, densite_relative: f32) -> f32 {
    let rayon = 0.5 * echelle.abs().length();
    let densite = volume.density_factor * finie_ou(densite_relative, 0.5).clamp(0.0, 1.0);
    let attenuation = ops::exp(-densite * rayon * (volume.absorption + volume.scattering));
    if attenuation.is_finite() && attenuation > 0.0 {
        (1.0 / attenuation).clamp(1.0, 50.0)
    } else {
        50.0
    }
}

/// Orientation d'une lumière directionnelle (elle éclaire vers son −Z local) pour un soleil à `hauteur_deg`
/// au-dessus de l'horizon et à l'`azimut_deg` donné (depuis le nord, sens horaire vu du dessus : 90 = est).
/// Repère MCF : Y en haut, nord = −Z, est = +X.
pub fn orientation_soleil(hauteur_deg: f32, azimut_deg: f32) -> Quat {
    Transform::IDENTITY
        .looking_to(-direction_soleil(hauteur_deg, azimut_deg), Vec3::Y)
        .rotation
}

/// Direction unitaire vers le soleil (même convention que [`orientation_soleil`]).
pub fn direction_soleil(hauteur_deg: f32, azimut_deg: f32) -> Vec3 {
    let h = finie_ou(hauteur_deg, 30.0).clamp(-89.0, 89.0).to_radians();
    let az = finie_ou(azimut_deg, 180.0).to_radians();
    Vec3::new(
        ops::sin(az) * ops::cos(h),
        ops::sin(h),
        -ops::cos(az) * ops::cos(h),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn densite_bornee_et_finie() {
        let p = ProfilBrume::vallee();
        for i in 0..2000 {
            let (u, v, w) = (
                noeud(i, 0, 0, 9) * 3.0 - 1.0,
                noeud(i, 1, 0, 9) * 1.4 - 0.2,
                noeud(i, 2, 0, 9) * 3.0 - 1.0,
            );
            let d = p.densite(u, v, w);
            assert!(d.is_finite() && (0.0..=1.0).contains(&d), "({u}, {v}, {w}) → {d}");
        }
        assert_eq!(p.densite(f32::NAN, 0.1, 0.1), 0.0);
        assert_eq!(p.densite(0.1, f32::INFINITY, 0.1), 0.0);
    }

    #[test]
    fn nappe_periodique_en_x_et_z() {
        // Les bords opposés de la texture se raccordent : la nappe glisse sans couture.
        let p = ProfilBrume::vallee();
        for j in 0..20 {
            let v = j as f32 / 20.0;
            for k in 0..20 {
                let a = k as f32 / 20.0;
                assert!((p.densite(0.0, v, a) - p.densite(1.0, v, a)).abs() < 1e-5);
                assert!((p.densite(a, v, 0.0) - p.densite(a, v, 1.0)).abs() < 1e-5);
                assert!((p.densite(a, v, 0.3) - p.densite(a + 2.0, v, 0.3)).abs() < 1e-5);
            }
        }
    }

    #[test]
    fn dense_en_bas_nulle_en_haut() {
        let p = ProfilBrume::vallee();
        let moyenne = |v: f32| {
            let mut s = 0.0;
            for i in 0..32 {
                for k in 0..32 {
                    s += p.densite(i as f32 / 32.0, v, k as f32 / 32.0);
                }
            }
            s / 1024.0
        };
        let (bas, milieu, haut) = (moyenne(0.02), moyenne(0.4), moyenne(1.0));
        assert!(bas > 0.3, "fond de vallée trop clair : {bas}");
        assert!(milieu < bas * 0.5, "pas de décroissance : {bas} → {milieu}");
        assert_eq!(haut, 0.0, "plafond visible");
    }

    #[test]
    fn la_couverture_regle_la_part_de_brume() {
        let part = |couverture: f32| {
            let p = ProfilBrume {
                couverture,
                douceur: 0.05,
                ..ProfilBrume::vallee()
            };
            let mut n = 0;
            for i in 0..64 {
                for k in 0..64 {
                    if p.densite(i as f32 / 64.0, 0.0, k as f32 / 64.0) > 0.05 {
                        n += 1;
                    }
                }
            }
            n as f32 / 4096.0
        };
        assert_eq!(part(0.0), 0.0);
        let (faible, forte) = (part(0.3), part(0.9));
        assert!(faible < forte, "{faible} ≥ {forte}");
        assert!(forte > 0.8, "couverture 0,9 → {forte}");
        assert!(faible > 0.05 && faible < 0.6, "couverture 0,3 → {faible}");
    }

    #[test]
    fn nappe_stable_et_dependante_de_la_graine() {
        let a = ProfilBrume::vallee();
        let b = ProfilBrume {
            graine: 7,
            ..a.clone()
        };
        let echantillons = |p: &ProfilBrume| -> Vec<f32> {
            (0..200)
                .map(|i| p.densite(i as f32 * 0.037, 0.1, i as f32 * 0.053))
                .collect()
        };
        assert_eq!(echantillons(&a), echantillons(&a));
        assert_ne!(echantillons(&a), echantillons(&b));
    }

    #[cfg(feature = "rendu")]
    #[test]
    fn image_3d_au_bon_format() {
        use bevy::render::render_resource::{TextureDimension, TextureFormat};
        let p = ProfilBrume {
            texels: UVec3::new(8, 4, 6),
            ..ProfilBrume::vallee()
        };
        let image = image_densite(&p);
        assert_eq!(image.texture_descriptor.dimension, TextureDimension::D3);
        assert_eq!(image.texture_descriptor.format, TextureFormat::R8Unorm);
        assert_eq!(image.data.as_ref().map(Vec::len), Some(8 * 4 * 6));
        // Bornes : texels hors limites ramenés.
        let grand = ProfilBrume {
            texels: UVec3::new(10_000, 0, 1),
            ..ProfilBrume::vallee()
        };
        assert_eq!(grand.texels_bornes(), UVec3::new(256, 2, 4));
    }

    #[test]
    fn milieu_avec_mie_corrigee() {
        let m = milieu_terre(20.0);
        assert_eq!(m.terms.len(), 3);
        let mie = &m.terms[1];
        assert!(matches!(mie.phase, PhaseFunction::Mie { .. }));
        // La Mie diffuse 9 fois plus qu'elle n'absorbe (Hillaire 2020).
        assert!((mie.scattering.x / mie.absorption.x - 9.0).abs() < 0.01);
        assert!((mie.scattering.x - 20.0 * MIE_DIFFUSION).abs() < 1e-9);
        // Entrées absurdes : air pur, ou plafond.
        assert_eq!(milieu_terre(f32::NAN).terms[1].scattering.x, MIE_DIFFUSION);
        assert_eq!(milieu_terre(-3.0).terms[1].scattering.x, MIE_DIFFUSION);
        assert_eq!(
            milieu_terre(1e9).terms[1].scattering.x,
            MIE_DIFFUSION * AEROSOLS_MAX
        );
    }

    #[test]
    fn visibilite_plausible() {
        // Air pur : plusieurs centaines de km ; brume de ville (×40) : une vingtaine de km.
        assert!(visibilite(1.0) > 150_000.0);
        let ville = visibilite(40.0);
        assert!((15_000.0..30_000.0).contains(&ville), "{ville}");
        assert!(visibilite(AEROSOLS_MAX) > 3_000.0);
    }

    #[test]
    fn compensation_annule_l_assombrissement() {
        let volume = FogVolume {
            density_factor: 0.02,
            absorption: 0.02,
            scattering: 0.3,
            ..default()
        };
        let echelle = Vec3::new(200.0, 20.0, 200.0);
        let c = compensation_lumiere(&volume, echelle, 0.5);
        let rayon = 0.5 * echelle.length();
        let attenuation = ops::exp(-0.01 * rayon * 0.32);
        assert!((c * attenuation - 1.0).abs() < 1e-4);
        // Petite boîte peu dense : presque rien à compenser ; boîte géante : plafond.
        assert!(compensation_lumiere(&volume, Vec3::splat(1.0), 0.5) < 1.01);
        assert_eq!(compensation_lumiere(&volume, Vec3::splat(1e6), 1.0), 50.0);
    }

    #[test]
    fn soleil_au_sud_ouest_eclaire_vers_le_nord_est_et_le_bas() {
        let eclaire = orientation_soleil(38.0, 220.0) * Vec3::NEG_Z;
        // Sud-ouest = −X (ouest) et +Z (sud) : la lumière part vers +X et −Z, et descend.
        assert!(
            eclaire.x > 0.3 && eclaire.z < -0.3 && eclaire.y < -0.5,
            "{eclaire}"
        );
        // Lever à l'est, 5° : lumière presque horizontale vers l'ouest.
        let lever = orientation_soleil(5.0, 90.0) * Vec3::NEG_Z;
        assert!(lever.x < -0.99 && lever.y < 0.0 && lever.y > -0.1, "{lever}");
        assert!((direction_soleil(5.0, 90.0) + lever).length() < 1e-5);
    }
}
